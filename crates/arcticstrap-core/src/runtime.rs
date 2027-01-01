use std::sync::{Mutex, RwLock};

use crate::{ApplicationConfig, FoundationError, FoundationResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeState {
    Stopped,
    Starting,
    Running,
    Stopping,
    Failed,
}

pub trait ApplicationService: Send + Sync {
    fn name(&self) -> &str;
    fn start(&mut self) -> FoundationResult<()>;
    fn shutdown(&mut self) -> FoundationResult<()>;
}

pub struct ApplicationRuntime {
    lifecycle: Mutex<()>,
    state: RwLock<RuntimeState>,
    config: RwLock<ApplicationConfig>,
    services: RwLock<Vec<Box<dyn ApplicationService>>>,
    started_services: RwLock<Vec<bool>>,
}

impl ApplicationRuntime {
    pub fn new(config: ApplicationConfig) -> Self {
        Self {
            lifecycle: Mutex::new(()),
            state: RwLock::new(RuntimeState::Stopped),
            config: RwLock::new(config),
            services: RwLock::new(Vec::new()),
            started_services: RwLock::new(Vec::new()),
        }
    }

    pub fn state(&self) -> RuntimeState {
        *self
            .state
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn config(&self) -> ApplicationConfig {
        self.config
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub fn update_config(&self, config: ApplicationConfig) -> FoundationResult<()> {
        let config = config.validated()?;
        *self
            .config
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = config;
        Ok(())
    }

    pub fn register_service(&self, service: Box<dyn ApplicationService>) -> FoundationResult<()> {
        let _lifecycle = self
            .lifecycle
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        let state = self
            .state
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if *state != RuntimeState::Stopped {
            return Err(FoundationError::InvalidState {
                from: *state,
                operation: "register service",
            });
        }

        self.services
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(service);
        self.started_services
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(false);
        Ok(())
    }

    pub fn start(&self) -> FoundationResult<()> {
        let _lifecycle = self
            .lifecycle
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        let mut state = self
            .state
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match *state {
            RuntimeState::Stopped => *state = RuntimeState::Starting,
            RuntimeState::Running => return Ok(()),
            current => {
                return Err(FoundationError::InvalidState {
                    from: current,
                    operation: "start",
                });
            }
        }
        drop(state);

        let mut services = self
            .services
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut started_services = self
            .started_services
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        for index in 0..services.len() {
            started_services[index] = true;
            let start_result = services[index].start();
            if let Err(error) = start_result {
                let failed_service_name = services[index].name().to_owned();
                let mut cleanup_errors = Vec::new();
                if let Err(cleanup_error) = services[index].shutdown() {
                    cleanup_errors.push(format!("{failed_service_name}: {cleanup_error}"));
                } else {
                    started_services[index] = false;
                }
                for previous_index in (0..index).rev() {
                    if started_services[previous_index] {
                        if let Err(cleanup_error) = services[previous_index].shutdown() {
                            cleanup_errors.push(format!(
                                "{}: {cleanup_error}",
                                services[previous_index].name()
                            ));
                        } else {
                            started_services[previous_index] = false;
                        }
                    }
                }

                let mut message = error.to_string();
                if !cleanup_errors.is_empty() {
                    message.push_str("; cleanup failures: ");
                    message.push_str(&cleanup_errors.join("; "));
                }

                *self
                    .state
                    .write()
                    .unwrap_or_else(|poisoned| poisoned.into_inner()) = RuntimeState::Failed;
                return Err(FoundationError::Service {
                    name: failed_service_name,
                    message,
                });
            }
        }

        *self
            .state
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = RuntimeState::Running;
        Ok(())
    }

    pub fn shutdown(&self) -> FoundationResult<()> {
        let _lifecycle = self
            .lifecycle
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        let mut state = self
            .state
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match *state {
            RuntimeState::Stopped => return Ok(()),
            RuntimeState::Running | RuntimeState::Failed => *state = RuntimeState::Stopping,
            current => {
                return Err(FoundationError::InvalidState {
                    from: current,
                    operation: "shutdown",
                });
            }
        }
        drop(state);

        let mut services = self
            .services
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut started_services = self
            .started_services
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut failures = Vec::new();

        for index in (0..services.len()).rev() {
            if started_services[index] {
                if let Err(error) = services[index].shutdown() {
                    failures.push(format!("{}: {error}", services[index].name()));
                } else {
                    started_services[index] = false;
                }
            }
        }

        let mut state = self
            .state
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !failures.is_empty() {
            *state = RuntimeState::Failed;
            Err(FoundationError::Service {
                name: "runtime".to_owned(),
                message: format!("shutdown failures: {}", failures.join("; ")),
            })
        } else {
            *state = RuntimeState::Stopped;
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    #[derive(Default)]
    struct RecordingService {
        name: &'static str,
        starts: usize,
        shutdowns: usize,
        fail_start: bool,
        fail_shutdown: bool,
    }

    impl ApplicationService for RecordingService {
        fn name(&self) -> &str {
            self.name
        }

        fn start(&mut self) -> FoundationResult<()> {
            self.starts += 1;
            if self.fail_start {
                Err(FoundationError::Configuration("test start failure".into()))
            } else {
                Ok(())
            }
        }

        fn shutdown(&mut self) -> FoundationResult<()> {
            self.shutdowns += 1;
            if self.fail_shutdown {
                Err(FoundationError::Configuration(
                    "test shutdown failure".into(),
                ))
            } else {
                Ok(())
            }
        }
    }

    struct OrderedService {
        name: &'static str,
        order: Arc<Mutex<Vec<&'static str>>>,
    }

    impl ApplicationService for OrderedService {
        fn name(&self) -> &str {
            self.name
        }

        fn start(&mut self) -> FoundationResult<()> {
            Ok(())
        }

        fn shutdown(&mut self) -> FoundationResult<()> {
            self.order.lock().unwrap().push(self.name);
            Ok(())
        }
    }

    #[test]
    fn runtime_starts_and_shutdowns() {
        let runtime = ApplicationRuntime::new(ApplicationConfig::default());
        runtime
            .register_service(Box::new(RecordingService {
                name: "test",
                ..RecordingService::default()
            }))
            .unwrap();

        assert_eq!(runtime.state(), RuntimeState::Stopped);
        runtime.start().unwrap();
        assert_eq!(runtime.state(), RuntimeState::Running);
        assert!(runtime.start().is_ok());
        runtime.shutdown().unwrap();
        assert_eq!(runtime.state(), RuntimeState::Stopped);
    }

    #[test]
    fn start_failure_marks_runtime_failed() {
        let runtime = ApplicationRuntime::new(ApplicationConfig::default());
        runtime
            .register_service(Box::new(RecordingService {
                name: "failing",
                fail_start: true,
                ..RecordingService::default()
            }))
            .unwrap();

        assert!(runtime.start().is_err());
        assert_eq!(runtime.state(), RuntimeState::Failed);
        runtime.shutdown().unwrap();
    }

    #[test]
    fn failing_service_is_also_shut_down() {
        struct PartialFailure(Arc<Mutex<usize>>);
        impl ApplicationService for PartialFailure {
            fn name(&self) -> &str {
                "partial-failure"
            }
            fn start(&mut self) -> FoundationResult<()> {
                Err(FoundationError::Configuration("partial start".into()))
            }
            fn shutdown(&mut self) -> FoundationResult<()> {
                *self.0.lock().unwrap() += 1;
                Ok(())
            }
        }

        let runtime = ApplicationRuntime::new(ApplicationConfig::default());
        let shutdowns = Arc::new(Mutex::new(0));
        runtime
            .register_service(Box::new(PartialFailure(shutdowns.clone())))
            .unwrap();

        assert!(runtime.start().is_err());
        runtime.shutdown().unwrap();
        assert_eq!(*shutdowns.lock().unwrap(), 1);
    }

    #[test]
    fn failed_start_cleanup_is_retried_during_shutdown() {
        struct RetryCleanup(Arc<Mutex<usize>>);

        impl ApplicationService for RetryCleanup {
            fn name(&self) -> &str {
                "retry-cleanup"
            }

            fn start(&mut self) -> FoundationResult<()> {
                Err(FoundationError::Configuration("partial start".into()))
            }

            fn shutdown(&mut self) -> FoundationResult<()> {
                let mut attempts = self.0.lock().unwrap();
                *attempts += 1;
                if *attempts == 1 {
                    Err(FoundationError::Configuration(
                        "first cleanup failed".into(),
                    ))
                } else {
                    Ok(())
                }
            }
        }

        let runtime = ApplicationRuntime::new(ApplicationConfig::default());
        let attempts = Arc::new(Mutex::new(0));
        runtime
            .register_service(Box::new(RetryCleanup(attempts.clone())))
            .unwrap();

        assert!(runtime.start().is_err());
        assert!(runtime.shutdown().is_ok());
        assert_eq!(*attempts.lock().unwrap(), 2);
    }

    #[test]
    fn service_cannot_be_registered_after_start() {
        let runtime = ApplicationRuntime::new(ApplicationConfig::default());
        runtime.start().unwrap();
        assert!(runtime
            .register_service(Box::new(RecordingService::default()))
            .is_err());
    }

    #[test]
    fn configuration_updates_are_validated_and_shared() {
        let runtime = ApplicationRuntime::new(ApplicationConfig::default());
        let updated = ApplicationConfig {
            telemetry_enabled: true,
            ..ApplicationConfig::default()
        };
        runtime.update_config(updated.clone()).unwrap();
        assert_eq!(runtime.config(), updated);

        let unsupported = ApplicationConfig {
            schema_version: 99,
            ..ApplicationConfig::default()
        };
        assert!(runtime.update_config(unsupported).is_err());
    }

    #[test]
    fn services_shutdown_in_reverse_order_of_startup() {
        let runtime = ApplicationRuntime::new(ApplicationConfig::default());
        let order = Arc::new(Mutex::new(Vec::new()));
        runtime
            .register_service(Box::new(OrderedService {
                name: "a",
                order: order.clone(),
            }))
            .unwrap();
        runtime
            .register_service(Box::new(OrderedService {
                name: "b",
                order: order.clone(),
            }))
            .unwrap();

        runtime.start().unwrap();
        runtime.shutdown().unwrap();

        assert_eq!(*order.lock().unwrap(), vec!["b", "a"]);
    }

    #[test]
    fn partial_shutdown_failure_marks_runtime_failed() {
        let runtime = ApplicationRuntime::new(ApplicationConfig::default());
        let failing_service = RecordingService {
            name: "failing",
            fail_shutdown: true,
            ..RecordingService::default()
        };
        runtime.register_service(Box::new(failing_service)).unwrap();

        runtime.start().unwrap();
        assert_eq!(runtime.state(), RuntimeState::Running);
        assert!(runtime.shutdown().is_err());
        assert_eq!(runtime.state(), RuntimeState::Failed);
    }

    #[test]
    fn failed_runtime_can_still_shutdown_services() {
        let runtime = ApplicationRuntime::new(ApplicationConfig::default());
        let failing_service = RecordingService {
            name: "failing",
            fail_start: true,
            ..RecordingService::default()
        };
        runtime.register_service(Box::new(failing_service)).unwrap();

        runtime.start().unwrap_err();
        assert_eq!(runtime.state(), RuntimeState::Failed);

        runtime.shutdown().unwrap();
        assert_eq!(runtime.state(), RuntimeState::Stopped);
    }

    #[test]
    fn startup_cleanup_failures_are_reported() {
        let runtime = ApplicationRuntime::new(ApplicationConfig::default());

        runtime
            .register_service(Box::new(RecordingService {
                name: "started",
                fail_shutdown: true,
                ..RecordingService::default()
            }))
            .unwrap();
        runtime
            .register_service(Box::new(RecordingService {
                name: "failed",
                fail_start: true,
                ..RecordingService::default()
            }))
            .unwrap();

        let error = runtime.start().unwrap_err();
        assert_eq!(runtime.state(), RuntimeState::Failed);
        assert!(error.to_string().contains("cleanup failures"));
        assert!(error.to_string().contains("started"));
    }
}
