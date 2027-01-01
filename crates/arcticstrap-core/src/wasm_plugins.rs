use std::sync::{Arc, Mutex};

use wasmtime::{
    Caller, Config, Engine, ExternType, FuncType, Linker, Memory, Module, Store, StoreLimits,
    StoreLimitsBuilder, ValType,
};

use crate::{
    DiagnosticLevel, DiagnosticStore, FoundationError, FoundationResult, PluginLifecycle,
    PluginManifest, PluginPermission,
};

const MAX_WASM_BYTES: usize = 8 * 1024 * 1024;
const MAX_GUEST_MEMORY_BYTES: usize = 64 * 1024 * 1024;
const MAX_GUEST_FUEL: u64 = 5_000_000;
const MAX_GUEST_STACK_BYTES: usize = 256 * 1024;
const MAX_GUEST_LOG_BYTES: usize = 1_024;
const MAX_GUEST_LOG_MESSAGES: usize = 32;

struct GuestState {
    limits: StoreLimits,
    log_messages: Vec<String>,
}

struct GuestInstance {
    store: Store<GuestState>,
    instance: wasmtime::Instance,
}

impl GuestInstance {
    fn call(&mut self, export_name: &str) -> FoundationResult<Vec<String>> {
        let call_result = self
            .instance
            .get_typed_func::<(), ()>(&mut self.store, export_name)
            .and_then(|function| function.call(&mut self.store, ()))
            .map_err(|_| FoundationError::Plugin("sandboxed plugin call failed safely".into()));
        let messages = std::mem::take(&mut self.store.data_mut().log_messages);
        call_result.map(|()| messages)
    }
}

struct WasmPluginRuntime {
    engine: Engine,
    module: Module,
    diagnostics_enabled: bool,
    diagnostics: Option<DiagnosticStore>,
}

impl WasmPluginRuntime {
    fn instantiate(&self) -> FoundationResult<GuestInstance> {
        let limits = StoreLimitsBuilder::new()
            .memory_size(MAX_GUEST_MEMORY_BYTES)
            .table_elements(4_096)
            .instances(1)
            .memories(1)
            .tables(1)
            .trap_on_grow_failure(true)
            .build();
        let mut store = Store::new(
            &self.engine,
            GuestState {
                limits,
                log_messages: Vec::new(),
            },
        );
        store.limiter(|state| &mut state.limits);
        store.set_fuel(MAX_GUEST_FUEL).map_err(|_| {
            FoundationError::Plugin("could not initialize plugin fuel limit".into())
        })?;

        let mut linker = Linker::new(&self.engine);
        if self.diagnostics_enabled {
            linker
                .func_wrap(
                    "arcticstrap",
                    "log",
                    |mut caller: Caller<'_, GuestState>, pointer: i32, length: i32| {
                        if caller.data().log_messages.len() >= MAX_GUEST_LOG_MESSAGES {
                            return Ok(());
                        }
                        if length < 0 || length as usize > MAX_GUEST_LOG_BYTES {
                            return Err(wasmtime::Error::msg("diagnostic message exceeds limit"));
                        }
                        let memory: Memory = caller
                            .get_export("memory")
                            .and_then(|value| value.into_memory())
                            .ok_or_else(|| wasmtime::Error::msg("plugin memory export missing"))?;
                        let start = usize::try_from(pointer)
                            .map_err(|_| wasmtime::Error::msg("invalid guest memory offset"))?;
                        let end = start
                            .checked_add(length as usize)
                            .ok_or_else(|| wasmtime::Error::msg("invalid guest memory range"))?;
                        let message = {
                            let bytes = memory.data(&caller).get(start..end).ok_or_else(|| {
                                wasmtime::Error::msg("guest memory range invalid")
                            })?;
                            std::str::from_utf8(bytes)
                                .map_err(|_| {
                                    wasmtime::Error::msg("diagnostic message is not UTF-8")
                                })?
                                .to_owned()
                        };
                        let messages = &mut caller.data_mut().log_messages;
                        if messages.len() < MAX_GUEST_LOG_MESSAGES {
                            messages.push(message);
                        }
                        Ok(())
                    },
                )
                .map_err(|_| {
                    FoundationError::Plugin("could not register diagnostics capability".into())
                })?;
        }
        let instance = linker.instantiate(&mut store, &self.module).map_err(|_| {
            FoundationError::Plugin("sandboxed plugin imports could not be resolved".into())
        })?;
        Ok(GuestInstance { store, instance })
    }

    fn record_logs(&self, messages: Vec<String>) {
        if let Some(diagnostics) = &self.diagnostics {
            for message in messages {
                let _ = diagnostics.record(DiagnosticLevel::Info, "plugin", "guest_log", &message);
            }
        }
    }
}

pub(crate) struct WasmPluginLifecycle {
    runtime: Arc<WasmPluginRuntime>,
    instance: Mutex<Option<GuestInstance>>,
}

impl WasmPluginLifecycle {
    pub(crate) fn new(
        manifest: &PluginManifest,
        granted: &std::collections::BTreeSet<PluginPermission>,
        wasm: &[u8],
        diagnostics: Option<DiagnosticStore>,
    ) -> FoundationResult<Self> {
        if wasm.is_empty() || wasm.len() > MAX_WASM_BYTES {
            return Err(FoundationError::Plugin(
                "WebAssembly plugin is empty or exceeds the package size limit".into(),
            ));
        }
        if manifest
            .requested_permissions
            .iter()
            .any(|permission| *permission != PluginPermission::Diagnostics)
        {
            return Err(FoundationError::Plugin(
                "this sandbox currently supports only the diagnostics capability".into(),
            ));
        }
        if !granted.is_subset(&manifest.requested_permissions) {
            return Err(FoundationError::Plugin(
                "granted permissions must be requested by the plugin".into(),
            ));
        }

        let mut config = Config::new();
        config
            .consume_fuel(true)
            .wasm_backtrace(false)
            .max_wasm_stack(MAX_GUEST_STACK_BYTES);
        let engine = Engine::new(&config).map_err(|_| {
            FoundationError::Plugin("could not initialize the WebAssembly sandbox".into())
        })?;
        let module = Module::from_binary(&engine, wasm).map_err(|_| {
            FoundationError::Plugin("plugin is not a valid supported WebAssembly module".into())
        })?;

        let mut diagnostics_imported = false;
        let diagnostics_log_type =
            FuncType::new(&engine, [ValType::I32, ValType::I32], std::iter::empty());
        for import in module.imports() {
            let is_log = import.module() == "arcticstrap" && import.name() == "log";
            let valid_log_type = import
                .ty()
                .func()
                .is_some_and(|function| function.matches(&diagnostics_log_type));
            if !is_log
                || !valid_log_type
                || !manifest
                    .requested_permissions
                    .contains(&PluginPermission::Diagnostics)
                || !granted.contains(&PluginPermission::Diagnostics)
            {
                return Err(FoundationError::Plugin(
                    "plugin imports an unsupported or ungranted host capability".into(),
                ));
            }
            diagnostics_imported = true;
        }
        if diagnostics_imported
            && !matches!(module.get_export("memory"), Some(ExternType::Memory(_)))
        {
            return Err(FoundationError::Plugin(
                "diagnostics-capable plugin must export linear memory".into(),
            ));
        }
        for name in ["plugin_start", "plugin_stop"] {
            let valid = module.get_export(name).is_some_and(|export| {
                export.func().is_some_and(|function| {
                    function.params().next().is_none() && function.results().next().is_none()
                })
            });
            if !valid {
                return Err(FoundationError::Plugin(format!(
                    "plugin must export a no-argument {name} function"
                )));
            }
        }

        Ok(Self {
            runtime: Arc::new(WasmPluginRuntime {
                engine,
                module,
                diagnostics_enabled: diagnostics_imported,
                diagnostics,
            }),
            instance: Mutex::new(None),
        })
    }
}

impl PluginLifecycle for WasmPluginLifecycle {
    fn start(&self) -> FoundationResult<()> {
        let mut slot = self
            .instance
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if slot.is_some() {
            return Ok(());
        }
        let mut guest = self.runtime.instantiate()?;
        let result = guest.call("plugin_start");
        if let Ok(messages) = &result {
            self.runtime.record_logs(messages.clone());
        }
        result?;
        *slot = Some(guest);
        Ok(())
    }

    fn stop(&self) -> FoundationResult<()> {
        let mut slot = self
            .instance
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let Some(mut guest) = slot.take() else {
            return Ok(());
        };
        let result = guest.call("plugin_stop");
        if let Ok(messages) = &result {
            self.runtime.record_logs(messages.clone());
        }
        result.map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    const LIFECYCLE_MODULE: &[u8] = &[
        0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, 0x01, 0x04, 0x01, 0x60, 0x00, 0x00, 0x03,
        0x03, 0x02, 0x00, 0x00, 0x07, 0x1e, 0x02, 0x0c, b'p', b'l', b'u', b'g', b'i', b'n', b'_',
        b's', b't', b'a', b'r', b't', 0x00, 0x00, 0x0b, b'p', b'l', b'u', b'g', b'i', b'n', b'_',
        b's', b't', b'o', b'p', 0x00, 0x01, 0x0a, 0x07, 0x02, 0x02, 0x00, 0x0b, 0x02, 0x00, 0x0b,
    ];

    const LOOPING_LIFECYCLE_MODULE: &[u8] = &[
        0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, 0x01, 0x04, 0x01, 0x60, 0x00, 0x00, 0x03,
        0x03, 0x02, 0x00, 0x00, 0x07, 0x1e, 0x02, 0x0c, b'p', b'l', b'u', b'g', b'i', b'n', b'_',
        b's', b't', b'a', b'r', b't', 0x00, 0x00, 0x0b, b'p', b'l', b'u', b'g', b'i', b'n', b'_',
        b's', b't', b'o', b'p', 0x00, 0x01, 0x0a, 0x0c, 0x02, 0x07, 0x00, 0x03, 0x40, 0x0c, 0x00,
        0x0b, 0x0b, 0x02, 0x00, 0x0b,
    ];

    const IMPORTING_MODULE: &[u8] = &[
        0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, 0x01, 0x04, 0x01, 0x60, 0x00, 0x00, 0x02,
        0x0b, 0x01, 0x03, b'e', b'n', b'v', 0x03, b'f', b'o', b'o', 0x00, 0x00,
    ];

    const DIAGNOSTICS_MODULE: &[u8] = &[
        0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, 0x01, 0x09, 0x02, 0x60, 0x02, 0x7f, 0x7f,
        0x00, 0x60, 0x00, 0x00, 0x02, 0x13, 0x01, 0x0b, b'a', b'r', b'c', b't', b'i', b'c', b's',
        b't', b'r', b'a', b'p', 0x03, b'l', b'o', b'g', 0x00, 0x00, 0x03, 0x03, 0x02, 0x01, 0x01,
        0x05, 0x03, 0x01, 0x00, 0x01, 0x07, 0x27, 0x03, 0x0c, b'p', b'l', b'u', b'g', b'i', b'n',
        b'_', b's', b't', b'a', b'r', b't', 0x00, 0x01, 0x0b, b'p', b'l', b'u', b'g', b'i', b'n',
        b'_', b's', b't', b'o', b'p', 0x00, 0x02, 0x06, b'm', b'e', b'm', b'o', b'r', b'y', 0x02,
        0x00, 0x0a, 0x0d, 0x02, 0x08, 0x00, 0x41, 0x00, 0x41, 0x00, 0x10, 0x00, 0x0b, 0x02, 0x00,
        0x0b,
    ];

    fn manifest(permissions: BTreeSet<PluginPermission>) -> PluginManifest {
        PluginManifest {
            id: "wasm-test".into(),
            name: "Wasm test".into(),
            version: "1.0.0".into(),
            api_version: 1,
            requested_permissions: permissions,
        }
    }

    #[test]
    fn wasm_plugin_lifecycle_runs_in_a_bounded_instance() {
        let lifecycle = WasmPluginLifecycle::new(
            &manifest(BTreeSet::new()),
            &BTreeSet::new(),
            LIFECYCLE_MODULE,
            None,
        )
        .unwrap();

        lifecycle.start().unwrap();
        lifecycle.stop().unwrap();
    }

    #[test]
    fn wasm_plugin_rejects_unrecognized_host_imports() {
        let error = WasmPluginLifecycle::new(
            &manifest(BTreeSet::new()),
            &BTreeSet::new(),
            IMPORTING_MODULE,
            None,
        )
        .err()
        .unwrap();

        assert!(error.to_string().contains("unsupported or ungranted"));
    }

    #[test]
    fn wasm_plugin_rejects_capabilities_outside_the_sandbox_contract() {
        let requested = [PluginPermission::Filesystem].into_iter().collect();
        let error = WasmPluginLifecycle::new(
            &manifest(requested),
            &BTreeSet::new(),
            LIFECYCLE_MODULE,
            None,
        )
        .err()
        .unwrap();

        assert!(error
            .to_string()
            .contains("supports only the diagnostics capability"));
    }

    #[test]
    fn wasm_diagnostics_import_requires_grant_and_records_a_bounded_event() {
        let permissions: BTreeSet<PluginPermission> =
            [PluginPermission::Diagnostics].into_iter().collect();
        let manifest = manifest(permissions.clone());
        let root =
            std::env::temp_dir().join(format!("arcticstrap-wasm-guest-log-{}", std::process::id()));
        let diagnostics = DiagnosticStore::open(&root).unwrap();
        let denied = WasmPluginLifecycle::new(
            &manifest,
            &BTreeSet::new(),
            DIAGNOSTICS_MODULE,
            Some(diagnostics.clone()),
        );
        assert!(denied.is_err());

        let lifecycle = WasmPluginLifecycle::new(
            &manifest,
            &permissions,
            DIAGNOSTICS_MODULE,
            Some(diagnostics.clone()),
        )
        .unwrap();
        lifecycle.start().unwrap();
        assert_eq!(diagnostics.event_count(), 1);
        assert_eq!(diagnostics.recent_events(1)[0].code, "guest_log");
        lifecycle.stop().unwrap();
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn wasm_plugin_fuel_stops_an_infinite_loop() {
        let lifecycle = WasmPluginLifecycle::new(
            &manifest(BTreeSet::new()),
            &BTreeSet::new(),
            LOOPING_LIFECYCLE_MODULE,
            None,
        )
        .unwrap();

        assert!(lifecycle.start().is_err());
    }
}
