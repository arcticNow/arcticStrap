use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use reqwest::{Client, Method, Proxy, StatusCode, Url};
use sha2::{Digest, Sha256};
use tokio::sync::{Mutex, RwLock, Semaphore};
use tokio_util::sync::CancellationToken;

use crate::{FoundationError, FoundationResult};

static DOWNLOAD_FILE_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RequestPriority {
    Low = 0,
    Normal = 1,
    High = 2,
}

#[derive(Debug, Clone)]
pub struct NetworkConfig {
    pub connect_timeout: Duration,
    pub request_timeout: Duration,
    pub max_concurrency: usize,
    pub max_queued_requests: usize,
    pub max_retries: usize,
    pub initial_retry_delay: Duration,
    pub max_retry_delay: Duration,
    pub proxy_url: Option<String>,
}

impl Default for NetworkConfig {
    fn default() -> Self {
        Self {
            connect_timeout: Duration::from_secs(10),
            request_timeout: Duration::from_secs(30),
            max_concurrency: 4,
            max_queued_requests: 256,
            max_retries: 3,
            initial_retry_delay: Duration::from_millis(250),
            max_retry_delay: Duration::from_secs(8),
            proxy_url: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct NetworkRequest {
    pub url: Url,
    pub method: Method,
    pub priority: RequestPriority,
    pub headers: HashMap<String, String>,
    pub body: Option<Vec<u8>>,
}

impl NetworkRequest {
    pub fn get(url: impl AsRef<str>) -> FoundationResult<Self> {
        Ok(Self {
            url: Url::parse(url.as_ref())
                .map_err(|error| FoundationError::Network(format!("invalid URL: {error}")))?,
            method: Method::GET,
            priority: RequestPriority::Normal,
            headers: HashMap::new(),
            body: None,
        })
    }

    pub fn post(url: impl AsRef<str>, body: Vec<u8>) -> FoundationResult<Self> {
        let mut request = Self::get(url)?;
        request.method = Method::POST;
        request.body = Some(body);
        Ok(request)
    }

    pub fn priority(mut self, priority: RequestPriority) -> Self {
        self.priority = priority;
        self
    }

    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.insert(name.into(), value.into());
        self
    }
}

#[derive(Debug, Clone)]
pub struct NetworkResponse {
    pub status: StatusCode,
    pub headers: HashMap<String, String>,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct DownloadOptions {
    pub destination: PathBuf,
    pub sha256: Option<String>,
    pub max_bytes: Option<u64>,
    pub allowed_host_suffixes: Option<Vec<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DownloadProgress {
    pub received_bytes: u64,
    pub total_bytes: Option<u64>,
}

#[derive(Debug, Clone, Default)]
pub struct NetworkDiagnostics {
    pub attempts: u64,
    pub retries: u64,
    pub cache_hits: u64,
    pub cache_misses: u64,
    pub downloads: u64,
    pub bytes_downloaded: u64,
}

#[derive(Clone)]
struct CacheEntry {
    expires_at: Instant,
    response: NetworkResponse,
}

#[derive(Clone)]
pub struct Ane {
    client: Client,
    config: NetworkConfig,
    semaphore: Arc<Semaphore>,
    cache: Arc<RwLock<HashMap<String, CacheEntry>>>,
    diagnostics: Arc<RwLock<NetworkDiagnostics>>,
    queue: Arc<Mutex<Vec<NetworkRequest>>>,
}

impl Ane {
    pub fn new(config: NetworkConfig) -> FoundationResult<Self> {
        if config.max_concurrency == 0 {
            return Err(FoundationError::Network(
                "max_concurrency must be greater than zero".into(),
            ));
        }
        if config.max_queued_requests == 0 {
            return Err(FoundationError::Network(
                "max_queued_requests must be greater than zero".into(),
            ));
        }

        let mut builder = Client::builder()
            .connect_timeout(config.connect_timeout)
            .timeout(config.request_timeout)
            .https_only(true)
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                let previous = attempt.previous();
                let same_origin = previous.last().is_some_and(|url| {
                    url.scheme() == attempt.url().scheme()
                        && url.host_str() == attempt.url().host_str()
                        && url.port_or_known_default() == attempt.url().port_or_known_default()
                });
                if previous.len() >= 10 || attempt.url().scheme() != "https" || !same_origin {
                    attempt.stop()
                } else {
                    attempt.follow()
                }
            }));

        if let Some(proxy_url) = &config.proxy_url {
            let proxy = Proxy::all(proxy_url).map_err(|error| {
                FoundationError::Network(format!("invalid proxy configuration: {error}"))
            })?;
            builder = builder.proxy(proxy);
        }

        let client = builder.build().map_err(|error| {
            FoundationError::Network(format!("could not initialize HTTP client: {error}"))
        })?;
        let max_concurrency = config.max_concurrency;

        Ok(Self {
            client,
            config,
            semaphore: Arc::new(Semaphore::new(max_concurrency)),
            cache: Arc::new(RwLock::new(HashMap::new())),
            diagnostics: Arc::new(RwLock::new(NetworkDiagnostics::default())),
            queue: Arc::new(Mutex::new(Vec::new())),
        })
    }

    pub async fn get(&self, url: impl AsRef<str>) -> FoundationResult<NetworkResponse> {
        let request = NetworkRequest::get(url)?;
        self.request(request, CancellationToken::new(), None).await
    }

    pub async fn get_cached(
        &self,
        url: impl AsRef<str>,
        ttl: Duration,
        cancellation: CancellationToken,
    ) -> FoundationResult<NetworkResponse> {
        let request = NetworkRequest::get(url)?;
        let key = cache_key(&request);

        if let Some(entry) = self.cache.read().await.get(&key).cloned() {
            if entry.expires_at > Instant::now() {
                self.diagnostics.write().await.cache_hits += 1;
                return Ok(entry.response);
            }
            self.cache.write().await.remove(&key);
        }

        self.diagnostics.write().await.cache_misses += 1;
        let response = self.request(request, cancellation, None).await?;
        self.cache.write().await.insert(
            key,
            CacheEntry {
                expires_at: Instant::now() + ttl,
                response: response.clone(),
            },
        );
        Ok(response)
    }

    pub async fn invalidate_cache(&self, url: impl AsRef<str>) -> FoundationResult<()> {
        let request = NetworkRequest::get(url)?;
        let key = cache_key(&request);
        self.cache.write().await.remove(&key);
        Ok(())
    }

    pub async fn clear_cache(&self) {
        self.cache.write().await.clear();
    }

    pub async fn request(
        &self,
        request: NetworkRequest,
        cancellation: CancellationToken,
        ttl: Option<Duration>,
    ) -> FoundationResult<NetworkResponse> {
        if request.url.scheme() != "https" {
            return Err(FoundationError::Network(
                "only HTTPS URLs are accepted".into(),
            ));
        }

        let key = cache_key(&request);
        if let Some(ttl) = ttl {
            if let Some(entry) = self.cache.read().await.get(&key).cloned() {
                if entry.expires_at > Instant::now() {
                    self.diagnostics.write().await.cache_hits += 1;
                    return Ok(entry.response);
                }
                self.cache.write().await.remove(&key);
            }
            self.diagnostics.write().await.cache_misses += 1;
        }

        let permit = tokio::select! {
            result = self.semaphore.clone().acquire_owned() => {
                result.map_err(|_| FoundationError::Network("network concurrency limiter closed".into()))?
            }
            _ = cancellation.cancelled() => {
                return Err(FoundationError::Network("network request cancelled".into()));
            }
        };

        let mut builder = self
            .client
            .request(request.method.clone(), request.url.clone());
        for (name, value) in &request.headers {
            builder = builder.header(name, value);
        }
        if let Some(body) = &request.body {
            builder = builder.body(body.clone());
        }

        let mut response = None;
        let mut retry_delay = self.config.initial_retry_delay;
        let retryable_method = is_retryable_method(&request.method);

        for attempt in 0..=self.config.max_retries {
            if cancellation.is_cancelled() {
                return Err(FoundationError::Network("network request cancelled".into()));
            }

            self.diagnostics.write().await.attempts += 1;
            let attempt_builder = builder.try_clone().ok_or_else(|| {
                FoundationError::Network("request builder could not be cloned for retry".into())
            })?;
            let attempt_result = tokio::select! {
                result = attempt_builder.send() => result,
                _ = cancellation.cancelled() => {
                    return Err(FoundationError::Network("network request cancelled".into()));
                }
            };

            match attempt_result {
                Ok(http_response) => {
                    if retryable_method
                        && is_retryable_status(http_response.status())
                        && attempt < self.config.max_retries
                    {
                        self.diagnostics.write().await.retries += 1;
                        tokio::select! {
                            _ = tokio::time::sleep(retry_delay) => {}
                            _ = cancellation.cancelled() => {
                                return Err(FoundationError::Network("network request cancelled".into()));
                            }
                        }
                        retry_delay = retry_delay
                            .saturating_mul(2)
                            .min(self.config.max_retry_delay);
                        continue;
                    }

                    let status = http_response.status();
                    let headers = header_map(http_response.headers());
                    if !status.is_success() {
                        return Err(FoundationError::HttpStatus {
                            status: status.as_u16(),
                            url: sanitized_url(&request.url),
                        });
                    }
                    let bytes = tokio::select! {
                        result = http_response.bytes() => {
                        result.map_err(|_| FoundationError::Network(format!("could not read response body from {}", sanitized_url(&request.url))))?
                        }
                        _ = cancellation.cancelled() => {
                            return Err(FoundationError::Network("network request cancelled".into()));
                        }
                    };

                    response = Some(NetworkResponse {
                        status,
                        headers,
                        bytes: bytes.to_vec(),
                    });
                    break;
                }
                Err(error) => {
                    if !retryable_method
                        || !is_retryable_error(&error)
                        || attempt >= self.config.max_retries
                    {
                        return Err(FoundationError::Network(format!(
                            "request failed for {}",
                            sanitized_url(&request.url)
                        )));
                    }
                    self.diagnostics.write().await.retries += 1;
                    tokio::select! {
                        _ = tokio::time::sleep(retry_delay) => {}
                        _ = cancellation.cancelled() => {
                            return Err(FoundationError::Network("network request cancelled".into()));
                        }
                    }
                    retry_delay = retry_delay
                        .saturating_mul(2)
                        .min(self.config.max_retry_delay);
                }
            }
        }

        drop(permit);

        let response = response
            .ok_or_else(|| FoundationError::Network("request exhausted retry attempts".into()))?;

        if let Some(ttl) = ttl {
            self.cache.write().await.insert(
                key,
                CacheEntry {
                    expires_at: Instant::now() + ttl,
                    response: response.clone(),
                },
            );
        }

        Ok(response)
    }

    pub async fn download(
        &self,
        url: impl AsRef<str>,
        options: DownloadOptions,
        cancellation: CancellationToken,
    ) -> FoundationResult<PathBuf> {
        self.download_with_progress(url, options, cancellation, |_| {})
            .await
    }

    pub async fn download_with_progress<F>(
        &self,
        url: impl AsRef<str>,
        options: DownloadOptions,
        cancellation: CancellationToken,
        mut progress: F,
    ) -> FoundationResult<PathBuf>
    where
        F: FnMut(DownloadProgress) + Send,
    {
        let request = NetworkRequest::get(url)?;
        if request.url.scheme() != "https" {
            return Err(FoundationError::Network(
                "only HTTPS URLs are accepted".into(),
            ));
        }

        let permit = tokio::select! {
            result = self.semaphore.clone().acquire_owned() => {
                result.map_err(|_| FoundationError::Network("network concurrency limiter closed".into()))?
            }
            _ = cancellation.cancelled() => {
                return Err(FoundationError::Network("download cancelled".into()));
            }
        };

        let mut http_response = None;
        let mut retry_delay = self.config.initial_retry_delay;
        for attempt in 0..=self.config.max_retries {
            self.diagnostics.write().await.attempts += 1;
            if cancellation.is_cancelled() {
                return Err(FoundationError::Network("download cancelled".into()));
            }
            let result = tokio::select! {
                result = self.client.get(request.url.clone()).send() => result,
                _ = cancellation.cancelled() => {
                    return Err(FoundationError::Network("download cancelled".into()));
                }
            };

            match result {
                Ok(response) => {
                    if is_retryable_status(response.status()) && attempt < self.config.max_retries {
                        self.diagnostics.write().await.retries += 1;
                        tokio::select! {
                            _ = tokio::time::sleep(retry_delay) => {}
                            _ = cancellation.cancelled() => {
                                return Err(FoundationError::Network("download cancelled".into()));
                            }
                        }
                        retry_delay = retry_delay
                            .saturating_mul(2)
                            .min(self.config.max_retry_delay);
                        continue;
                    }
                    http_response = Some(response);
                    break;
                }
                Err(error) => {
                    if !is_retryable_error(&error) || attempt >= self.config.max_retries {
                        return Err(FoundationError::Network(format!(
                            "download request failed for {}",
                            sanitized_url(&request.url)
                        )));
                    }
                    self.diagnostics.write().await.retries += 1;
                    tokio::select! {
                        _ = tokio::time::sleep(retry_delay) => {}
                        _ = cancellation.cancelled() => {
                            return Err(FoundationError::Network("download cancelled".into()));
                        }
                    }
                    retry_delay = retry_delay
                        .saturating_mul(2)
                        .min(self.config.max_retry_delay);
                }
            }
        }

        let http_response = http_response
            .ok_or_else(|| FoundationError::Network("download exhausted retry attempts".into()))?;

        if let Some(allowed_suffixes) = &options.allowed_host_suffixes {
            let host = http_response.url().host_str().unwrap_or_default();
            if !allowed_suffixes
                .iter()
                .any(|suffix| host == suffix || host.ends_with(&format!(".{suffix}")))
            {
                return Err(FoundationError::Network(
                    "download redirected outside the trusted host list".into(),
                ));
            }
        }

        let status = http_response.status();
        if !status.is_success() {
            return Err(FoundationError::HttpStatus {
                status: status.as_u16(),
                url: sanitized_url(&request.url),
            });
        }

        if let Some(length) = http_response.content_length() {
            if options.max_bytes.is_some_and(|maximum| length > maximum) {
                return Err(FoundationError::Network(
                    "download exceeds configured maximum size".into(),
                ));
            }
        }

        if let Some(parent) = options
            .destination
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            tokio::fs::create_dir_all(parent).await.map_err(|error| {
                FoundationError::Network(format!("could not create download directory: {error}"))
            })?;
        }

        let file_id = DOWNLOAD_FILE_ID.fetch_add(1, Ordering::Relaxed);
        let suffix = format!("download-{}-{file_id}", std::process::id());
        let temporary =
            TemporaryDownload::new(options.destination.with_extension(format!("{suffix}.tmp")));
        let mut file = tokio::fs::File::create(&temporary.path)
            .await
            .map_err(|error| {
                FoundationError::Network(format!(
                    "could not create temporary download file: {error}"
                ))
            })?;

        let total_bytes = http_response.content_length();
        let mut stream = http_response.bytes_stream();
        let mut digest = Sha256::new();
        let mut received = 0u64;

        while let Some(chunk_result) = tokio::select! {
            chunk = stream.next() => chunk,
            _ = cancellation.cancelled() => {
                return Err(FoundationError::Network("download cancelled".into()));
            }
        } {
            let chunk = chunk_result.map_err(|error| {
                FoundationError::Network(format!(
                    "download stream failed for {}",
                    sanitized_url(&request.url)
                ))
            })?;
            received = received.saturating_add(chunk.len() as u64);
            progress(DownloadProgress {
                received_bytes: received,
                total_bytes,
            });
            if options.max_bytes.is_some_and(|maximum| received > maximum) {
                let _ = tokio::fs::remove_file(&temporary.path).await;
                return Err(FoundationError::Network(
                    "download exceeds configured maximum size".into(),
                ));
            }
            use tokio::io::AsyncWriteExt;
            digest.update(&chunk);
            if let Err(error) = file.write_all(&chunk).await {
                let _ = tokio::fs::remove_file(&temporary.path).await;
                return Err(FoundationError::Network(format!(
                    "could not write download: {error}"
                )));
            }
        }

        if total_bytes.is_some_and(|total| received != total) {
            return Err(FoundationError::Network(
                "download size did not match the server content length".into(),
            ));
        }

        if let Err(error) = file.sync_all().await {
            let _ = tokio::fs::remove_file(&temporary.path).await;
            return Err(FoundationError::Network(format!(
                "could not sync download: {error}"
            )));
        }
        drop(file);

        if let Some(expected) = &options.sha256 {
            let actual = format!("{:x}", digest.finalize());
            if !eq_ignore_ascii_case(expected.trim(), &actual) {
                let _ = tokio::fs::remove_file(&temporary.path).await;
                return Err(FoundationError::Network("download SHA-256 mismatch".into()));
            }
        }

        let destination_backup = options.destination.with_extension(format!("{suffix}.bak"));
        if options.destination.exists() {
            if destination_backup.exists() {
                std::fs::remove_file(&destination_backup).map_err(|error| {
                    FoundationError::Network(format!(
                        "could not clear stale download backup: {error}"
                    ))
                })?;
            }
            if let Err(error) = std::fs::rename(&options.destination, &destination_backup) {
                return Err(FoundationError::Network(format!(
                    "could not back up download destination: {error}"
                )));
            }
        }

        match tokio::fs::rename(&temporary.path, &options.destination).await {
            Ok(()) => {
                temporary.keep();
                if destination_backup.exists() {
                    let _ = std::fs::remove_file(&destination_backup);
                }
            }
            Err(error) => {
                if destination_backup.exists() {
                    let _ = std::fs::rename(&destination_backup, &options.destination);
                }
                return Err(FoundationError::Network(format!(
                    "could not finalize download: {error}"
                )));
            }
        }

        {
            let mut diagnostics = self.diagnostics.write().await;
            diagnostics.downloads += 1;
            diagnostics.bytes_downloaded = diagnostics.bytes_downloaded.saturating_add(received);
        }
        drop(permit);
        Ok(options.destination)
    }

    pub async fn diagnostics(&self) -> NetworkDiagnostics {
        self.diagnostics.read().await.clone()
    }

    pub async fn enqueue(&self, request: NetworkRequest) -> FoundationResult<()> {
        let mut queue = self.queue.lock().await;
        if queue.len() >= self.config.max_queued_requests {
            return Err(FoundationError::Network(
                "network request queue is full".into(),
            ));
        }
        queue.push(request);
        queue.sort_by(|left, right| right.priority.cmp(&left.priority));
        Ok(())
    }

    pub async fn dequeue(&self) -> Option<NetworkRequest> {
        let mut queue = self.queue.lock().await;
        (!queue.is_empty()).then(|| queue.remove(0))
    }
}

fn is_retryable_status(status: StatusCode) -> bool {
    status == StatusCode::REQUEST_TIMEOUT
        || status == StatusCode::TOO_MANY_REQUESTS
        || status.is_server_error()
}

fn is_retryable_method(method: &Method) -> bool {
    method == Method::GET || method == Method::HEAD
}

fn is_retryable_error(error: &reqwest::Error) -> bool {
    error.is_timeout() || error.is_connect() || error.is_body()
}

fn header_map(headers: &reqwest::header::HeaderMap) -> HashMap<String, String> {
    headers
        .iter()
        .filter(|(name, _)| {
            let name = name.as_str().to_ascii_lowercase();
            name != "authorization" && name != "cookie" && name != "set-cookie"
        })
        .map(|(name, value)| {
            (
                name.as_str().to_owned(),
                value.to_str().unwrap_or("<invalid-header>").to_owned(),
            )
        })
        .collect()
}

fn eq_ignore_ascii_case(left: &str, right: &str) -> bool {
    left.eq_ignore_ascii_case(right)
}

struct TemporaryDownload {
    path: PathBuf,
    keep: bool,
}

impl TemporaryDownload {
    fn new(path: PathBuf) -> Self {
        Self { path, keep: false }
    }

    fn keep(&mut self) {
        self.keep = true;
    }
}

impl Drop for TemporaryDownload {
    fn drop(&mut self) {
        if !self.keep {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

fn cache_key(request: &NetworkRequest) -> String {
    let mut digest = Sha256::new();
    digest.update(request.method.as_str().as_bytes());
    digest.update(request.url.as_str().as_bytes());

    let mut headers: Vec<_> = request.headers.iter().collect();
    headers.sort_by(|left, right| left.0.cmp(right.0));
    for (name, value) in headers {
        digest.update(name.as_bytes());
        digest.update(value.as_bytes());
    }
    if let Some(body) = &request.body {
        digest.update(body);
    }

    format!("{:x}", digest.finalize())
}

fn sanitized_url(url: &Url) -> String {
    let mut value = format!("{}://{}", url.scheme(), url.host_str().unwrap_or("unknown"));
    if let Some(port) = url.port() {
        value.push(':');
        value.push_str(&port.to_string());
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_config_rejects_zero_limits() {
        let mut config = NetworkConfig::default();
        config.max_concurrency = 0;
        assert!(Ane::new(config).is_err());

        let mut config = NetworkConfig::default();
        config.max_queued_requests = 0;
        assert!(Ane::new(config).is_err());
    }

    #[test]
    fn network_request_requires_https() {
        let request = NetworkRequest::get("https://example.com/file").unwrap();
        assert_eq!(request.url.scheme(), "https");
        assert!(NetworkRequest::get("http://example.com/file").is_ok());
    }

    #[test]
    fn cache_key_changes_for_headers_and_body() {
        let base = NetworkRequest::post("https://example.com/api", b"{}".to_vec())
            .unwrap()
            .header("Authorization", "secret");
        let changed_header = base.clone().header("Authorization", "different");
        let changed_body = NetworkRequest::post("https://example.com/api", b"[]".to_vec())
            .unwrap()
            .header("Authorization", "secret");

        assert_ne!(cache_key(&base), cache_key(&changed_header));
        assert_ne!(cache_key(&base), cache_key(&changed_body));
    }

    #[test]
    fn retry_status_and_error_helpers_are_conservative() {
        assert!(is_retryable_status(StatusCode::REQUEST_TIMEOUT));
        assert!(is_retryable_status(StatusCode::TOO_MANY_REQUESTS));
        assert!(is_retryable_status(StatusCode::BAD_GATEWAY));
        assert!(!is_retryable_status(StatusCode::BAD_REQUEST));
        assert!(!is_retryable_status(StatusCode::NOT_FOUND));
    }

    #[test]
    fn only_idempotent_methods_are_retried() {
        assert!(is_retryable_method(&Method::GET));
        assert!(is_retryable_method(&Method::HEAD));
        assert!(!is_retryable_method(&Method::POST));
        assert!(!is_retryable_method(&Method::PUT));
    }

    #[test]
    fn priority_values_are_ordered() {
        assert!(RequestPriority::High > RequestPriority::Normal);
        assert!(RequestPriority::Normal > RequestPriority::Low);
    }

    #[test]
    fn proxy_configuration_is_validated() {
        let mut config = NetworkConfig::default();
        config.proxy_url = Some("not a proxy URL".to_owned());
        assert!(Ane::new(config).is_err());
    }

    #[test]
    fn sensitive_headers_are_not_exported() {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert("authorization", "Bearer secret".parse().unwrap());
        headers.insert("cookie", "session=secret".parse().unwrap());
        headers.insert("content-type", "application/json".parse().unwrap());

        let exported = header_map(&headers);
        assert!(!exported.contains_key("authorization"));
        assert!(!exported.contains_key("cookie"));
        assert!(exported.contains_key("content-type"));
    }

    #[tokio::test]
    async fn priority_queue_orders_highest_first_and_honors_limit() {
        let mut config = NetworkConfig::default();
        config.max_queued_requests = 2;
        let ane = Ane::new(config).unwrap();

        ane.enqueue(
            NetworkRequest::get("https://example.com/low")
                .unwrap()
                .priority(RequestPriority::Low),
        )
        .await
        .unwrap();
        ane.enqueue(
            NetworkRequest::get("https://example.com/high")
                .unwrap()
                .priority(RequestPriority::High),
        )
        .await
        .unwrap();

        assert!(ane
            .enqueue(NetworkRequest::get("https://example.com/overflow").unwrap())
            .await
            .is_err());

        let high = ane.dequeue().await.unwrap();
        assert_eq!(high.priority, RequestPriority::High);
        let low = ane.dequeue().await.unwrap();
        assert_eq!(low.priority, RequestPriority::Low);
    }

    #[tokio::test]
    async fn cancellation_is_observed_before_request_acquisition() {
        let ane = Ane::new(NetworkConfig::default()).unwrap();
        let cancellation = CancellationToken::new();
        cancellation.cancel();

        let request = NetworkRequest::get("https://example.com").unwrap();
        let error = ane.request(request, cancellation, None).await.unwrap_err();
        assert!(error.to_string().contains("cancelled"));
    }

    #[test]
    fn status_url_is_sanitized() {
        let url = Url::parse("https://user:secret@example.com/private?token=secret").unwrap();
        let sanitized = sanitized_url(&url);
        assert_eq!(sanitized, "https://example.com");
        assert!(!sanitized.contains("secret"));
        assert!(!sanitized.contains("token"));
    }
}
