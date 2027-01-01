use std::collections::{BTreeSet, HashMap};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, RwLock};

use serde::{Deserialize, Serialize};

use crate::{FoundationError, FoundationResult};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PluginPermission {
    ReadInstallation,
    ManageInstallation,
    ReadAccounts,
    ManageAccounts,
    ReadFastFlags,
    ManageFastFlags,
    Network,
    Filesystem,
    Diagnostics,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub api_version: u32,
    #[serde(default)]
    pub requested_permissions: BTreeSet<PluginPermission>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginState {
    Registered,
    Starting,
    Enabled,
    Stopping,
    Disabled,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginRecord {
    pub manifest: PluginManifest,
    pub granted_permissions: BTreeSet<PluginPermission>,
    pub state: PluginState,
    pub failure: Option<String>,
}

pub trait PluginLifecycle: Send + Sync {
    fn start(&self) -> FoundationResult<()>;
    fn stop(&self) -> FoundationResult<()>;
}

pub type PluginApiHandler = Arc<dyn Fn(&[u8]) -> FoundationResult<Vec<u8>> + Send + Sync>;

#[derive(Clone)]
struct ApiRoute {
    plugin_id: String,
    required_permission: PluginPermission,
    handler: PluginApiHandler,
}

#[derive(Default)]
struct PluginStateData {
    plugins: HashMap<String, PluginRecord>,
    lifecycles: HashMap<String, Arc<dyn PluginLifecycle>>,
    routes: HashMap<String, ApiRoute>,
    active_api_calls: HashMap<String, usize>,
}

/// Registers metadata and host-owned API callbacks. It deliberately does not
/// load or execute third-party binaries; an execution sandbox is not present.
#[derive(Clone, Default)]
pub struct PluginManager {
    state: Arc<RwLock<PluginStateData>>,
}

impl PluginManager {
    pub fn register_wasm(
        &self,
        manifest: PluginManifest,
        granted_permissions: BTreeSet<PluginPermission>,
        wasm: &[u8],
        diagnostics: Option<crate::DiagnosticStore>,
    ) -> FoundationResult<()> {
        let lifecycle = crate::wasm_plugins::WasmPluginLifecycle::new(
            &manifest,
            &granted_permissions,
            wasm,
            diagnostics,
        )?;
        self.register(manifest, granted_permissions, Arc::new(lifecycle))
    }

    pub fn register(
        &self,
        manifest: PluginManifest,
        granted_permissions: BTreeSet<PluginPermission>,
        lifecycle: Arc<dyn PluginLifecycle>,
    ) -> FoundationResult<()> {
        validate_manifest(&manifest)?;
        if !granted_permissions.is_subset(&manifest.requested_permissions) {
            return Err(FoundationError::Plugin(
                "granted permissions must be requested by the plugin".into(),
            ));
        }
        let mut state = self
            .state
            .write()
            .unwrap_or_else(|error| error.into_inner());
        if state.plugins.contains_key(&manifest.id) {
            return Err(FoundationError::Plugin(
                "plugin ID is already registered".into(),
            ));
        }
        let id = manifest.id.clone();
        state.plugins.insert(
            id.clone(),
            PluginRecord {
                manifest,
                granted_permissions,
                state: PluginState::Registered,
                failure: None,
            },
        );
        state.lifecycles.insert(id, lifecycle);
        Ok(())
    }

    pub fn register_api(
        &self,
        plugin_id: &str,
        api_name: &str,
        permission: PluginPermission,
        handler: PluginApiHandler,
    ) -> FoundationResult<()> {
        validate_id(plugin_id)?;
        validate_id(api_name)?;
        let route_name = format!("{plugin_id}.{api_name}");
        let mut state = self
            .state
            .write()
            .unwrap_or_else(|error| error.into_inner());
        let record = state
            .plugins
            .get(plugin_id)
            .ok_or_else(|| FoundationError::Plugin("plugin is not registered".into()))?;
        if !record.manifest.requested_permissions.contains(&permission) {
            return Err(FoundationError::Plugin(
                "API permission was not declared in the plugin manifest".into(),
            ));
        }
        if state.routes.contains_key(&route_name) {
            return Err(FoundationError::Plugin(
                "API route is already registered".into(),
            ));
        }
        state.routes.insert(
            route_name,
            ApiRoute {
                plugin_id: plugin_id.into(),
                required_permission: permission,
                handler,
            },
        );
        Ok(())
    }

    pub fn enable(&self, plugin_id: &str) -> FoundationResult<()> {
        let lifecycle =
            {
                let mut state = self
                    .state
                    .write()
                    .unwrap_or_else(|error| error.into_inner());
                let record = state
                    .plugins
                    .get_mut(plugin_id)
                    .ok_or_else(|| FoundationError::Plugin("plugin is not registered".into()))?;
                if record.state == PluginState::Enabled {
                    return Ok(());
                }
                if matches!(record.state, PluginState::Starting | PluginState::Stopping) {
                    return Err(FoundationError::Plugin(
                        "plugin lifecycle transition is already in progress".into(),
                    ));
                }
                if record.state == PluginState::Failed {
                    return Err(FoundationError::Plugin(
                        "failed plugin must be disabled before it can be enabled again".into(),
                    ));
                }
                record.state = PluginState::Starting;
                state.lifecycles.get(plugin_id).cloned().ok_or_else(|| {
                    FoundationError::Plugin("plugin lifecycle is unavailable".into())
                })?
            };
        let result = catch_unwind(AssertUnwindSafe(|| lifecycle.start()));
        let mut state = self
            .state
            .write()
            .unwrap_or_else(|error| error.into_inner());
        let record = state
            .plugins
            .get_mut(plugin_id)
            .ok_or_else(|| FoundationError::Plugin("plugin was removed during startup".into()))?;
        match result {
            Ok(Ok(())) => {
                record.state = PluginState::Enabled;
                record.failure = None;
                Ok(())
            }
            Ok(Err(_error)) => {
                record.state = PluginState::Failed;
                record.failure = Some("plugin lifecycle start returned an error".into());
                Err(FoundationError::Plugin("plugin startup failed".into()))
            }
            Err(_) => {
                record.state = PluginState::Failed;
                record.failure = Some("plugin lifecycle panicked".into());
                Err(FoundationError::Plugin(
                    "plugin startup failed safely".into(),
                ))
            }
        }
    }

    pub fn disable(&self, plugin_id: &str) -> FoundationResult<()> {
        let lifecycle =
            {
                let mut state = self
                    .state
                    .write()
                    .unwrap_or_else(|error| error.into_inner());
                if state
                    .active_api_calls
                    .get(plugin_id)
                    .copied()
                    .unwrap_or_default()
                    > 0
                {
                    return Err(FoundationError::Plugin(
                        "plugin API calls are still active; retry shutdown".into(),
                    ));
                }
                let record = state
                    .plugins
                    .get_mut(plugin_id)
                    .ok_or_else(|| FoundationError::Plugin("plugin is not registered".into()))?;
                if matches!(
                    record.state,
                    PluginState::Registered | PluginState::Disabled
                ) {
                    return Ok(());
                }
                if matches!(record.state, PluginState::Starting | PluginState::Stopping) {
                    return Err(FoundationError::Plugin(
                        "plugin lifecycle transition is already in progress".into(),
                    ));
                }
                record.state = PluginState::Stopping;
                state.lifecycles.get(plugin_id).cloned().ok_or_else(|| {
                    FoundationError::Plugin("plugin lifecycle is unavailable".into())
                })?
            };
        let result = catch_unwind(AssertUnwindSafe(|| lifecycle.stop()));
        let mut state = self
            .state
            .write()
            .unwrap_or_else(|error| error.into_inner());
        let record = state
            .plugins
            .get_mut(plugin_id)
            .ok_or_else(|| FoundationError::Plugin("plugin was removed during shutdown".into()))?;
        match result {
            Ok(Ok(())) => {
                record.state = PluginState::Disabled;
                Ok(())
            }
            Ok(Err(_error)) => {
                record.state = PluginState::Failed;
                record.failure = Some("plugin lifecycle shutdown returned an error".into());
                Err(FoundationError::Plugin("plugin shutdown failed".into()))
            }
            Err(_) => {
                record.state = PluginState::Failed;
                record.failure = Some("plugin lifecycle panicked".into());
                Err(FoundationError::Plugin(
                    "plugin shutdown failed safely".into(),
                ))
            }
        }
    }

    pub fn call_api(&self, route_name: &str, payload: &[u8]) -> FoundationResult<Vec<u8>> {
        let route = {
            let mut state = self
                .state
                .write()
                .unwrap_or_else(|error| error.into_inner());
            let route = state
                .routes
                .get(route_name)
                .cloned()
                .ok_or_else(|| FoundationError::Plugin("API route was not found".into()))?;
            let record = state
                .plugins
                .get(&route.plugin_id)
                .ok_or_else(|| FoundationError::Plugin("API owner is unavailable".into()))?;
            if record.state != PluginState::Enabled
                || !record
                    .granted_permissions
                    .contains(&route.required_permission)
            {
                return Err(FoundationError::Plugin(
                    "plugin is disabled or lacks the required permission".into(),
                ));
            }
            *state
                .active_api_calls
                .entry(route.plugin_id.clone())
                .or_default() += 1;
            route
        };
        let result = catch_unwind(AssertUnwindSafe(|| (route.handler)(payload)));
        let failure = match &result {
            Ok(Ok(_)) => None,
            Ok(Err(_)) => Some("API handler returned an error"),
            Err(_) => Some("API handler panicked"),
        };
        let mut state = self
            .state
            .write()
            .unwrap_or_else(|error| error.into_inner());
        if let Some(active_calls) = state.active_api_calls.get_mut(&route.plugin_id) {
            if *active_calls <= 1 {
                state.active_api_calls.remove(&route.plugin_id);
            } else {
                *active_calls -= 1;
            }
        }
        if let Some(reason) = failure {
            if let Some(record) = state.plugins.get_mut(&route.plugin_id) {
                record.state = PluginState::Failed;
                record.failure = Some(reason.into());
            }
        }
        drop(state);
        match result {
            Ok(Ok(result)) => Ok(result),
            Ok(Err(_)) => Err(FoundationError::Plugin("plugin API failed safely".into())),
            Err(_) => Err(FoundationError::Plugin("plugin API failed safely".into())),
        }
    }

    pub fn records(&self) -> Vec<PluginRecord> {
        let state = self.state.read().unwrap_or_else(|error| error.into_inner());
        let mut records: Vec<_> = state.plugins.values().cloned().collect();
        records.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
        records
    }

    pub fn unregister(&self, plugin_id: &str) -> FoundationResult<()> {
        let mut state = self
            .state
            .write()
            .unwrap_or_else(|error| error.into_inner());
        if state
            .active_api_calls
            .get(plugin_id)
            .copied()
            .unwrap_or_default()
            > 0
        {
            return Err(FoundationError::Plugin(
                "plugin API calls are still active; retry removal".into(),
            ));
        }
        let record = state
            .plugins
            .get(plugin_id)
            .ok_or_else(|| FoundationError::Plugin("plugin is not registered".into()))?;
        if matches!(
            record.state,
            PluginState::Enabled | PluginState::Starting | PluginState::Stopping
        ) {
            return Err(FoundationError::Plugin(
                "disable the plugin before removing it".into(),
            ));
        }
        state.plugins.remove(plugin_id);
        state.lifecycles.remove(plugin_id);
        state.routes.retain(|_, route| route.plugin_id != plugin_id);
        Ok(())
    }
}

pub(crate) fn validate_manifest(manifest: &PluginManifest) -> FoundationResult<()> {
    validate_id(&manifest.id)?;
    if manifest.name.trim().is_empty()
        || manifest.name.len() > 128
        || manifest.version.trim().is_empty()
        || manifest.version.len() > 64
        || manifest.api_version != 1
    {
        return Err(FoundationError::Plugin(
            "plugin metadata or API version is invalid".into(),
        ));
    }
    Ok(())
}

pub(crate) fn validate_id(value: &str) -> FoundationResult<()> {
    if value.is_empty()
        || value.len() > 64
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(FoundationError::Plugin(
            "plugin or API ID is invalid".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Barrier;
    use std::thread;

    struct Lifecycle(AtomicUsize);
    impl PluginLifecycle for Lifecycle {
        fn start(&self) -> FoundationResult<()> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
        fn stop(&self) -> FoundationResult<()> {
            self.0.fetch_sub(1, Ordering::SeqCst);
            Ok(())
        }
    }

    fn manifest() -> PluginManifest {
        PluginManifest {
            id: "sample-plugin".into(),
            name: "Sample".into(),
            version: "1.0.0".into(),
            api_version: 1,
            requested_permissions: [PluginPermission::ReadInstallation].into_iter().collect(),
        }
    }

    #[test]
    fn grants_are_limited_to_declared_permissions_and_lifecycle_is_explicit() {
        let manager = PluginManager::default();
        let lifecycle = Arc::new(Lifecycle(AtomicUsize::new(0)));
        assert!(manager
            .register(
                manifest(),
                [PluginPermission::Filesystem].into_iter().collect(),
                lifecycle.clone()
            )
            .is_err());
        manager
            .register(
                manifest(),
                [PluginPermission::ReadInstallation].into_iter().collect(),
                lifecycle.clone(),
            )
            .unwrap();
        assert_eq!(manager.records()[0].state, PluginState::Registered);
        manager.enable("sample-plugin").unwrap();
        assert_eq!(manager.records()[0].state, PluginState::Enabled);
        manager.disable("sample-plugin").unwrap();
        assert_eq!(lifecycle.0.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn api_routes_enforce_enablement_and_permission() {
        let manager = PluginManager::default();
        let lifecycle = Arc::new(Lifecycle(AtomicUsize::new(0)));
        manager
            .register(manifest(), BTreeSet::new(), lifecycle)
            .unwrap();
        manager
            .register_api(
                "sample-plugin",
                "inspect",
                PluginPermission::ReadInstallation,
                Arc::new(|bytes| Ok(bytes.to_vec())),
            )
            .unwrap();
        assert!(manager.call_api("sample-plugin.inspect", b"data").is_err());
        manager.enable("sample-plugin").unwrap();
        assert!(manager.call_api("sample-plugin.inspect", b"data").is_err());
    }

    #[test]
    fn enabled_plugin_api_runs_only_with_explicit_grant() {
        let manager = PluginManager::default();
        let lifecycle = Arc::new(Lifecycle(AtomicUsize::new(0)));
        manager
            .register(
                manifest(),
                [PluginPermission::ReadInstallation].into_iter().collect(),
                lifecycle,
            )
            .unwrap();
        manager
            .register_api(
                "sample-plugin",
                "inspect",
                PluginPermission::ReadInstallation,
                Arc::new(|payload| Ok(payload.to_vec())),
            )
            .unwrap();
        manager.enable("sample-plugin").unwrap();
        assert_eq!(
            manager.call_api("sample-plugin.inspect", b"data").unwrap(),
            b"data"
        );
    }

    #[test]
    fn panicking_plugin_api_is_contained_and_marks_plugin_failed() {
        let manager = PluginManager::default();
        manager
            .register(
                manifest(),
                [PluginPermission::ReadInstallation].into_iter().collect(),
                Arc::new(Lifecycle(AtomicUsize::new(0))),
            )
            .unwrap();
        manager
            .register_api(
                "sample-plugin",
                "panic",
                PluginPermission::ReadInstallation,
                Arc::new(|_| panic!("plugin failure")),
            )
            .unwrap();
        manager.enable("sample-plugin").unwrap();
        assert!(manager.call_api("sample-plugin.panic", b"").is_err());
        assert_eq!(manager.records()[0].state, PluginState::Failed);
    }

    #[test]
    fn failing_plugin_api_is_contained_and_marks_plugin_failed() {
        let manager = PluginManager::default();
        manager
            .register(
                manifest(),
                [PluginPermission::ReadInstallation].into_iter().collect(),
                Arc::new(Lifecycle(AtomicUsize::new(0))),
            )
            .unwrap();
        manager
            .register_api(
                "sample-plugin",
                "fail",
                PluginPermission::ReadInstallation,
                Arc::new(|_| Err(FoundationError::Plugin("sensitive plugin detail".into()))),
            )
            .unwrap();
        manager.enable("sample-plugin").unwrap();

        let error = manager.call_api("sample-plugin.fail", b"").unwrap_err();
        assert!(!error.to_string().contains("sensitive plugin detail"));
        assert_eq!(manager.records()[0].state, PluginState::Failed);
        manager.disable("sample-plugin").unwrap();
        assert_eq!(manager.records()[0].state, PluginState::Disabled);
    }

    #[test]
    fn plugin_shutdown_waits_until_api_call_finishes() {
        let manager = PluginManager::default();
        let lifecycle = Arc::new(Lifecycle(AtomicUsize::new(0)));
        manager
            .register(
                manifest(),
                [PluginPermission::ReadInstallation].into_iter().collect(),
                lifecycle.clone(),
            )
            .unwrap();
        let entered = Arc::new(Barrier::new(2));
        let release = Arc::new(Barrier::new(2));
        let handler_entered = entered.clone();
        let handler_release = release.clone();
        manager
            .register_api(
                "sample-plugin",
                "inspect",
                PluginPermission::ReadInstallation,
                Arc::new(move |_| {
                    handler_entered.wait();
                    handler_release.wait();
                    Ok(Vec::new())
                }),
            )
            .unwrap();
        manager.enable("sample-plugin").unwrap();

        let call_manager = manager.clone();
        let call = thread::spawn(move || call_manager.call_api("sample-plugin.inspect", b""));
        entered.wait();
        assert!(manager.disable("sample-plugin").is_err());
        assert_eq!(lifecycle.0.load(Ordering::SeqCst), 1);
        release.wait();
        assert!(call.join().unwrap().is_ok());
        manager.disable("sample-plugin").unwrap();
        assert_eq!(lifecycle.0.load(Ordering::SeqCst), 0);
    }
}
