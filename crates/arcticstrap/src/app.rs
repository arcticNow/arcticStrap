use std::path::PathBuf;

use arcticstrap_core::{
    sidebar_navigation, AccountStore, Ane, ApplicationConfig, ConfigStore, CustomizationStore,
    DiagnosticLevel, DiagnosticStore, DiscordPresenceIntegration, FastFlagCatalog, FastFlagStore,
    IntegrationManager, IntegrationState, IntegrationStatus, PluginManager, PluginPackageStore,
    PluginPermission, PluginState, RobloxManager, RobloxOAuthClient, ThemeMode, APPLICATION_NAME,
};
use iced::theme::Palette;
use iced::widget::{button, checkbox, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Color, Element, Length, Task, Theme};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Home,
    Installation,
    Accounts,
    FastFlags,
    Customization,
    Plugins,
    Integrations,
    Updates,
    Diagnostics,
    Settings,
}

impl Page {
    fn title(self) -> &'static str {
        match self {
            Self::Home => "Overview",
            Self::Installation => "Roblox Player",
            Self::Accounts => "Accounts",
            Self::FastFlags => "Fast Flags",
            Self::Customization => "Appearance",
            Self::Plugins => "Plugins",
            Self::Integrations => "Integrations",
            Self::Updates => "Updates",
            Self::Diagnostics => "Diagnostics & privacy",
            Self::Settings => "Settings",
        }
    }

    fn from_core(page: arcticstrap_core::AppPage) -> Option<Self> {
        Some(match page {
            arcticstrap_core::AppPage::Home => Self::Home,
            arcticstrap_core::AppPage::Installation => Self::Installation,
            arcticstrap_core::AppPage::Accounts => Self::Accounts,
            arcticstrap_core::AppPage::FastFlags => Self::FastFlags,
            arcticstrap_core::AppPage::Customization => Self::Customization,
            arcticstrap_core::AppPage::Plugins => Self::Plugins,
            arcticstrap_core::AppPage::Integrations => Self::Integrations,
            arcticstrap_core::AppPage::Updates => Self::Updates,
            arcticstrap_core::AppPage::Diagnostics | arcticstrap_core::AppPage::Privacy => {
                Self::Diagnostics
            }
            arcticstrap_core::AppPage::Settings => Self::Settings,
        })
    }
}

#[derive(Debug, Clone)]
enum Message {
    Navigate(Page),
    SearchChanged(String),
    SetTelemetry(bool),
    SetPortableMode(bool),
    OAuthClientIdChanged(String),
    OAuthRedirectUriChanged(String),
    SaveOAuthSettings,
    BeginAccountSignIn,
    CancelAccountSignIn,
    AccountSignInCompleted(Result<String, String>),
    DiscordApplicationIdChanged(String),
    SaveDiscordSettings,
    SetDiscordConnection(bool),
    DiscordConnectionCompleted(Result<IntegrationStatus, String>),
    PluginPackagePathChanged(String),
    GrantPluginDiagnostics(bool),
    RefreshPlugins,
    InstallPlugin,
    PluginEnable(String),
    PluginDisable(String),
    PluginRemove(String),
    PluginActionCompleted(Result<String, String>),
    SetTheme(ThemeMode),
    AssetPathChanged(String),
    ImportAsset,
    SelectAccount(String),
    RequestAccountRemoval(String),
    ConfirmAccountRemoval,
    CancelAccountRemoval,
    RefreshInstallations,
    LaunchInstallation(PathBuf),
    RefreshFlagCatalog,
    FlagCatalogLoaded(Result<FastFlagCatalog, String>),
    FlagFilterChanged(String),
    SelectFlagProfile(String),
    LoadFlag(String, String),
    RemoveFlag(String),
    RemoveFlagProfile(String),
    NewFlagProfileChanged(String),
    CreateFlagProfile,
    FlagNameChanged(String),
    FlagValueChanged(String),
    AllowUnverifiedFlags(bool),
    SaveFlag,
    ResetFlags,
    ExportDiagnostics,
    ClearStatus,
}

struct App {
    config_store: Option<ConfigStore>,
    config: ApplicationConfig,
    theme_mode: ThemeMode,
    asset_path: String,
    customization: Option<CustomizationStore>,
    diagnostics: Option<DiagnosticStore>,
    accounts: Option<AccountStore>,
    account_index_path: Option<PathBuf>,
    roblox: Option<RobloxManager>,
    fast_flags: Option<FastFlagStore>,
    network: Option<Ane>,
    plugins: PluginManager,
    plugin_store: Option<PluginPackageStore>,
    plugin_package_path: String,
    grant_plugin_diagnostics: bool,
    plugin_action_pending: bool,
    integrations: IntegrationManager,
    discord_presence: Option<Arc<DiscordPresenceIntegration>>,
    discord_connection_pending: bool,
    discord_application_id: String,
    page: Page,
    search: String,
    flag_filter: String,
    new_flag_profile_name: String,
    flag_name: String,
    flag_value: String,
    allow_unverified_flags: bool,
    pending_account_removal: Option<String>,
    oauth_pending: bool,
    oauth_cancellation: Option<CancellationToken>,
    installations: Vec<arcticstrap_core::RobloxInstallation>,
    status: String,
}

impl Default for App {
    fn default() -> Self {
        let mut app = Self {
            config_store: None,
            config: ApplicationConfig::default(),
            theme_mode: ThemeMode::Dark,
            asset_path: String::new(),
            customization: None,
            diagnostics: None,
            accounts: None,
            account_index_path: None,
            roblox: None,
            fast_flags: None,
            network: None,
            plugins: PluginManager::default(),
            plugin_store: None,
            plugin_package_path: String::new(),
            grant_plugin_diagnostics: false,
            plugin_action_pending: false,
            integrations: IntegrationManager::default(),
            discord_presence: None,
            discord_connection_pending: false,
            discord_application_id: String::new(),
            page: Page::Home,
            search: String::new(),
            flag_filter: String::new(),
            new_flag_profile_name: String::new(),
            flag_name: String::new(),
            flag_value: String::new(),
            allow_unverified_flags: false,
            pending_account_removal: None,
            oauth_pending: false,
            oauth_cancellation: None,
            installations: Vec::new(),
            status: String::new(),
        };
        app.initialize();
        app
    }
}

impl App {
    fn initialize(&mut self) {
        let result = (|| -> Result<(), String> {
            let config_store = ConfigStore::default_path().map_err(|error| error.to_string())?;
            let config = config_store.load().map_err(|error| error.to_string())?;
            let data_root = config_store
                .path()
                .parent()
                .ok_or_else(|| "configuration path has no parent directory".to_owned())?
                .to_path_buf();
            let network = Ane::new(Default::default()).map_err(|error| error.to_string())?;
            let accounts = AccountStore::open(data_root.join("accounts.json"))
                .map_err(|error| error.to_string())?;
            let account_index_path = data_root.join("accounts.json");
            let diagnostics = DiagnosticStore::open(data_root.join("diagnostics"))
                .map_err(|error| error.to_string())?;
            let customization = CustomizationStore::new(data_root.join("customization"));
            let profile = match customization.load_profile("default") {
                Ok(profile) => profile,
                Err(error) => {
                    self.status = format!("Could not load the default appearance profile: {error}");
                    arcticstrap_core::AppearanceProfile::default()
                }
            };
            let mut fast_flags = FastFlagStore::new(
                data_root.join("fast-flags"),
                FastFlagCatalog::from_names(std::iter::empty()),
            );
            if fast_flags
                .profiles()
                .map_err(|error| error.to_string())?
                .is_empty()
            {
                fast_flags
                    .create_profile("default")
                    .map_err(|error| error.to_string())?;
            }
            fast_flags
                .restore_active_profile()
                .map_err(|error| error.to_string())?;
            let roblox = RobloxManager::new(network.clone(), data_root.join("roblox"));
            let plugin_store = PluginPackageStore::new(data_root.join("plugins"));
            let discord_presence = Arc::new(DiscordPresenceIntegration::default());
            discord_presence
                .configure_client_id(&config.discord_application_id)
                .map_err(|error| error.to_string())?;
            let integrations = IntegrationManager::default();
            integrations
                .register(discord_presence.clone())
                .map_err(|error| error.to_string())?;

            self.config_store = Some(config_store);
            self.discord_application_id = config.discord_application_id.clone();
            self.config = config;
            self.theme_mode = profile.theme;
            self.customization = Some(customization);
            self.diagnostics = Some(diagnostics);
            self.accounts = Some(accounts);
            self.account_index_path = Some(account_index_path);
            self.roblox = Some(roblox);
            self.plugin_store = Some(plugin_store);
            self.fast_flags = Some(fast_flags);
            self.network = Some(network);
            self.discord_presence = Some(discord_presence);
            self.integrations = integrations;
            Ok(())
        })();

        if let Err(error) = result {
            self.status = format!("Startup needs attention: {error}");
        }
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        let previous_status = self.status.clone();
        match message {
            Message::Navigate(page) => {
                self.page = page;
                self.status.clear();
            }
            Message::SearchChanged(value) => self.search = value,
            Message::SetTelemetry(value) => {
                if let Some(store) = &self.diagnostics {
                    let mut preferences = store.preferences();
                    preferences.telemetry_opt_in = value;
                    match store.set_preferences(preferences) {
                        Ok(()) => {
                            self.config.telemetry_enabled = value;
                            self.persist_config();
                        }
                        Err(error) => {
                            self.status = format!("Could not save privacy preferences: {error}");
                        }
                    }
                } else {
                    self.status = "Privacy preferences are unavailable.".into();
                }
            }
            Message::OAuthClientIdChanged(value) => self.config.roblox_oauth_client_id = value,
            Message::OAuthRedirectUriChanged(value) => {
                self.config.roblox_oauth_redirect_uri = value
            }
            Message::SaveOAuthSettings => {
                self.persist_config();
            }
            Message::BeginAccountSignIn => {
                if self.oauth_pending {
                    self.status = "An account authorization is already pending.".into();
                    return Task::none();
                }
                let client_id = self.config.roblox_oauth_client_id.trim().to_owned();
                let redirect_uri = self.config.roblox_oauth_redirect_uri.trim().to_owned();
                let (Some(network), Some(account_index_path)) =
                    (self.network.clone(), self.account_index_path.clone())
                else {
                    self.status =
                        "Account authorization is unavailable until startup completes.".into();
                    return Task::none();
                };
                if client_id.is_empty() {
                    self.status =
                        "Enter and save a registered Roblox OAuth client ID first.".into();
                    return Task::none();
                }
                self.oauth_pending = true;
                let cancellation = CancellationToken::new();
                self.oauth_cancellation = Some(cancellation.clone());
                self.status = "Waiting for Roblox authorization in your browser.".into();
                return Task::perform(
                    run_oauth_sign_in(
                        network,
                        client_id,
                        redirect_uri,
                        account_index_path,
                        cancellation,
                    ),
                    Message::AccountSignInCompleted,
                );
            }
            Message::CancelAccountSignIn => {
                if let Some(cancellation) = self.oauth_cancellation.take() {
                    cancellation.cancel();
                }
                self.oauth_pending = false;
                self.status = "Account authorization cancelled.".into();
            }
            Message::AccountSignInCompleted(result) => {
                if !self.oauth_pending {
                    return Task::none();
                }
                self.oauth_pending = false;
                self.oauth_cancellation = None;
                self.status = match result {
                    Ok(username) => format!("Added Roblox account @{username}.",),
                    Err(error) => format!("Account authorization failed: {error}"),
                };
            }
            Message::DiscordApplicationIdChanged(value) => self.discord_application_id = value,
            Message::SaveDiscordSettings => {
                let client_id = self.discord_application_id.trim().to_owned();
                let previous_id = self.config.discord_application_id.clone();
                let save_result = match self.discord_presence.as_ref() {
                    Some(integration) => match integration.configure_client_id(&client_id) {
                        Ok(()) => {
                            let mut updated_config = self.config.clone();
                            updated_config.discord_application_id = client_id;
                            match self
                                .config_store
                                .as_ref()
                                .ok_or_else(|| "configuration storage is unavailable".to_owned())
                                .and_then(|store| {
                                    store
                                        .save(&updated_config)
                                        .map_err(|error| error.to_string())
                                }) {
                                Ok(()) => {
                                    self.config = updated_config;
                                    Ok(())
                                }
                                Err(error) => {
                                    let rollback = integration.configure_client_id(&previous_id);
                                    Err(match rollback {
                                        Ok(()) => error,
                                        Err(rollback_error) => format!(
                                            "{error}; could not restore the previous Discord ID: {rollback_error}"
                                        ),
                                    })
                                }
                            }
                        }
                        Err(error) => Err(error.to_string()),
                    },
                    None => Err("Discord integration is unavailable".into()),
                };
                self.status = match save_result {
                    Ok(()) => "Discord application settings saved. Presence remains disconnected until enabled.".into(),
                    Err(error) => format!("Could not save Discord settings: {error}"),
                };
            }
            Message::SetDiscordConnection(connect) => {
                if self.discord_connection_pending {
                    return Task::none();
                }
                self.discord_connection_pending = true;
                let integrations = self.integrations.clone();
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            if connect {
                                integrations.connect("discord-rich-presence")
                            } else {
                                integrations.disconnect("discord-rich-presence")
                            }
                        })
                        .await
                        .map_err(|_| "Discord worker failed safely".to_owned())?
                        .map_err(|_| "Discord integration is unavailable".to_owned())
                    },
                    Message::DiscordConnectionCompleted,
                );
            }
            Message::DiscordConnectionCompleted(result) => {
                self.discord_connection_pending = false;
                self.status = match result {
                    Ok(status) if status.state == IntegrationState::Connected => {
                        "Discord Rich Presence connected.".into()
                    }
                    Ok(status) if status.state == IntegrationState::Ready => {
                        "Discord Rich Presence disconnected.".into()
                    }
                    Ok(status) => status
                        .message
                        .unwrap_or_else(|| "Discord Rich Presence is unavailable.".into()),
                    Err(error) => format!("Discord Rich Presence action failed: {error}"),
                };
            }
            Message::PluginPackagePathChanged(path) => self.plugin_package_path = path,
            Message::GrantPluginDiagnostics(value) => self.grant_plugin_diagnostics = value,
            Message::RefreshPlugins => {
                if self.plugin_action_pending {
                    return Task::none();
                }
                let (Some(store), Some(diagnostics)) =
                    (self.plugin_store.clone(), self.diagnostics.clone())
                else {
                    self.status = "Plugin storage is unavailable.".into();
                    return Task::none();
                };
                self.plugin_action_pending = true;
                let manager = self.plugins.clone();
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let report = store.load_installed(&manager, Some(diagnostics));
                            Ok(format!(
                                "Loaded {} installed sandboxed plugin(s); {} package(s) failed validation.",
                                report.loaded.len(),
                                report.failed.len()
                            ))
                        })
                        .await
                        .map_err(|_| "Plugin discovery worker failed safely".to_owned())?
                    },
                    Message::PluginActionCompleted,
                );
            }
            Message::InstallPlugin => {
                if self.plugin_action_pending {
                    return Task::none();
                }
                let (Some(store), Some(diagnostics)) =
                    (self.plugin_store.clone(), self.diagnostics.clone())
                else {
                    self.status = "Plugin storage is unavailable.".into();
                    return Task::none();
                };
                let source = PathBuf::from(self.plugin_package_path.trim());
                if self.plugin_package_path.trim().is_empty() {
                    self.status = "Select a plugin package directory first.".into();
                    return Task::none();
                }
                let permissions = if self.grant_plugin_diagnostics {
                    [PluginPermission::Diagnostics].into_iter().collect()
                } else {
                    Default::default()
                };
                self.plugin_action_pending = true;
                let manager = self.plugins.clone();
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            store
                                .install_from_directory(
                                    &source,
                                    permissions,
                                    &manager,
                                    Some(diagnostics),
                                )
                                .map(|id| format!("Installed sandboxed plugin '{id}'."))
                                .map_err(|error| error.to_string())
                        })
                        .await
                        .map_err(|_| "Plugin installation worker failed safely".to_owned())?
                    },
                    Message::PluginActionCompleted,
                );
            }
            Message::PluginEnable(id) => return self.run_plugin_action(id, PluginAction::Enable),
            Message::PluginDisable(id) => return self.run_plugin_action(id, PluginAction::Disable),
            Message::PluginRemove(id) => return self.run_plugin_action(id, PluginAction::Remove),
            Message::PluginActionCompleted(result) => {
                self.plugin_action_pending = false;
                self.status = match result {
                    Ok(message) => message,
                    Err(error) => format!("Plugin operation failed: {error}"),
                };
            }
            Message::SetPortableMode(value) => {
                self.config.portable_mode = value;
                let save_result = (|| -> Result<(), String> {
                    let standard =
                        ConfigStore::standard_path().map_err(|error| error.to_string())?;
                    let portable =
                        ConfigStore::portable_path().map_err(|error| error.to_string())?;
                    let (first, second) = if value {
                        (&portable, &standard)
                    } else {
                        (&standard, &portable)
                    };
                    let previous_first = first.load().map_err(|error| error.to_string())?;
                    first
                        .save(&self.config)
                        .map_err(|error| error.to_string())?;
                    if first.path() != second.path() {
                        if let Err(error) = second.save(&self.config) {
                            let rollback = first.save(&previous_first);
                            return Err(match rollback {
                                Ok(()) => error.to_string(),
                                Err(rollback_error) => format!(
                                    "{error}; could not restore the previous configuration: {rollback_error}"
                                ),
                            });
                        }
                    }
                    self.config_store = Some(if value {
                        portable.clone()
                    } else {
                        standard.clone()
                    });
                    Ok(())
                })();
                self.status = match save_result {
                    Ok(()) => "Portable mode preference saved. Restart the application to move its data directory.".into(),
                    Err(error) => {
                        self.config.portable_mode = !value;
                        format!("Could not save portable mode setting: {error}")
                    }
                }
            }
            Message::SetTheme(theme) => {
                self.theme_mode = theme.clone();
                if let Some(store) = &self.customization {
                    let mut profile = store.load_profile("default").unwrap_or_default();
                    profile.theme = theme;
                    self.status = match store.save_profile(&profile) {
                        Ok(()) => "Appearance saved.".into(),
                        Err(error) => format!("Could not save appearance: {error}"),
                    };
                }
            }
            Message::AssetPathChanged(path) => self.asset_path = path,
            Message::ImportAsset => {
                let imported = self
                    .customization
                    .as_ref()
                    .ok_or_else(|| {
                        arcticstrap_core::FoundationError::Customization(
                            "customization storage is unavailable".into(),
                        )
                    })
                    .and_then(|store| {
                        let asset = store.import_asset(std::path::Path::new(&self.asset_path))?;
                        let mut profile = store.load_profile("default").unwrap_or_default();
                        profile
                            .asset_ids
                            .insert("sidebar-mark".into(), asset.id.clone());
                        store.save_profile(&profile)?;
                        Ok(asset)
                    });
                self.status = match imported {
                    Ok(asset) => format!("Asset {} was stored in the local appearance profile. It is not applied to Roblox Player.", asset.id),
                    Err(error) => format!("Could not import appearance asset: {error}"),
                };
            }
            Message::RefreshInstallations => {
                let discovered = self
                    .roblox
                    .as_ref()
                    .ok_or_else(|| {
                        arcticstrap_core::FoundationError::Roblox(
                            "Roblox service is unavailable".into(),
                        )
                    })
                    .and_then(RobloxManager::discover_default);
                self.status = match discovered {
                    Ok(installations) => {
                        let count = installations.len();
                        self.installations = installations;
                        if count == 0 {
                            "No Roblox Player installations were found.".into()
                        } else {
                            format!("Found {count} Roblox Player installation(s).")
                        }
                    }
                    Err(error) => format!("Could not inspect Roblox installations: {error}"),
                };
            }
            Message::LaunchInstallation(path) => {
                let installation = self
                    .installations
                    .iter()
                    .find(|installation| installation.executable.as_ref() == Some(&path));
                self.status = match installation {
                    Some(installation) => match RobloxManager::launch(installation) {
                        Ok(()) => "Roblox Player launch requested.".into(),
                        Err(error) => format!("Could not launch Roblox Player: {error}"),
                    },
                    None => "The selected installation changed. Refresh and try again.".into(),
                };
            }
            Message::SelectAccount(user_id) => {
                self.status = match self
                    .accounts
                    .as_ref()
                    .map(|store| store.select_account(&user_id))
                {
                    Some(Ok(())) => "Account profile selected. Open Cloud credentials do not authenticate or switch Roblox Player.".into(),
                    Some(Err(error)) => format!("Could not select account: {error}"),
                    None => "Account storage is unavailable.".into(),
                };
            }
            Message::RequestAccountRemoval(user_id) => {
                self.pending_account_removal = Some(user_id);
                self.status = "Confirm account removal. Its saved Open Cloud credential will also be deleted.".into();
            }
            Message::CancelAccountRemoval => {
                self.pending_account_removal = None;
                self.status.clear();
            }
            Message::ConfirmAccountRemoval => {
                let result = self
                    .pending_account_removal
                    .take()
                    .ok_or_else(|| {
                        arcticstrap_core::FoundationError::Account(
                            "no account removal is pending".into(),
                        )
                    })
                    .and_then(|user_id| {
                        self.accounts
                            .as_ref()
                            .ok_or_else(|| {
                                arcticstrap_core::FoundationError::Account(
                                    "account storage is unavailable".into(),
                                )
                            })?
                            .remove_account(&user_id)
                    });
                self.status = match result {
                    Ok(()) => "Account profile and its saved credential were removed.".into(),
                    Err(error) => format!("Could not remove account: {error}"),
                };
            }
            Message::RefreshFlagCatalog => {
                let Some(network) = self.network.clone() else {
                    self.status = "Networking is unavailable.".into();
                    return Task::none();
                };
                return Task::perform(
                    async move {
                        FastFlagCatalog::refresh_official(&network)
                            .await
                            .map_err(|error| error.to_string())
                    },
                    Message::FlagCatalogLoaded,
                );
            }
            Message::FlagCatalogLoaded(result) => match result {
                Ok(catalog) => {
                    let count = catalog.supported_names().len();
                    if let Some(store) = self.fast_flags.as_mut() {
                        store.replace_catalog(catalog);
                        self.status =
                            format!("Loaded {count} flags from Roblox's public allowlist.");
                    }
                }
                Err(error) => {
                    self.status = format!("Could not refresh the official flag catalog: {error}")
                }
            },
            Message::FlagFilterChanged(value) => self.flag_filter = value,
            Message::SelectFlagProfile(name) => {
                self.status = match self
                    .fast_flags
                    .as_mut()
                    .map(|store| store.select_profile(&name))
                {
                    Some(Ok(())) => format!(
                        "Selected Fast Flag profile '{name}'. It is saved configuration only."
                    ),
                    Some(Err(error)) => format!("Could not select profile: {error}"),
                    None => "Fast Flag storage is unavailable.".into(),
                };
            }
            Message::RemoveFlagProfile(name) => {
                self.status = match self
                    .fast_flags
                    .as_mut()
                    .map(|store| store.remove_profile(&name))
                {
                    Some(Ok(())) => format!("Removed profile '{name}'."),
                    Some(Err(error)) => format!("Could not remove profile '{name}': {error}"),
                    None => "Fast Flag storage is unavailable.".into(),
                };
            }
            Message::LoadFlag(name, value) => {
                self.flag_name = name;
                self.flag_value = value;
                self.status = "Loaded the saved value into the editor.".into();
            }
            Message::RemoveFlag(name) => {
                self.status = match self
                    .fast_flags
                    .as_ref()
                    .map(|store| store.remove_flag(&name))
                {
                    Some(Ok(true)) => format!("Removed {name} from the active profile."),
                    Some(Ok(false)) => format!("{name} was not present in the active profile."),
                    Some(Err(error)) => format!("Could not remove {name}: {error}"),
                    None => "Fast Flag storage is unavailable.".into(),
                };
            }
            Message::NewFlagProfileChanged(value) => self.new_flag_profile_name = value,
            Message::CreateFlagProfile => {
                let result = self
                    .fast_flags
                    .as_mut()
                    .map(|store| store.create_profile(&self.new_flag_profile_name));
                self.status = match result {
                    Some(Ok(())) => {
                        let name = std::mem::take(&mut self.new_flag_profile_name);
                        format!("Created Fast Flag profile '{name}'.")
                    }
                    Some(Err(error)) => format!("Could not create profile: {error}"),
                    None => "Fast Flag storage is unavailable.".into(),
                };
            }
            Message::FlagNameChanged(value) => self.flag_name = value,
            Message::FlagValueChanged(value) => self.flag_value = value,
            Message::AllowUnverifiedFlags(value) => self.allow_unverified_flags = value,
            Message::SaveFlag => {
                self.status = match serde_json::from_str::<serde_json::Value>(&self.flag_value) {
                    Ok(value) => match self.fast_flags.as_ref().map(|store| {
                        store.set_flag(&self.flag_name, value, self.allow_unverified_flags)
                    }) {
                        Some(Ok(_status)) => {
                            "Fast Flag profile saved. Player configuration was not changed.".into()
                        }
                        Some(Err(error)) => format!("Could not save flag: {error}"),
                        None => "Fast Flag storage is unavailable.".into(),
                    },
                    Err(error) => {
                        format!("Enter a JSON value such as true, 12, or a quoted string: {error}")
                    }
                };
            }
            Message::ResetFlags => {
                self.status = match self.fast_flags.as_ref().map(FastFlagStore::reset_profile) {
                    Some(Ok(())) => "Active Fast Flag profile reset.".into(),
                    Some(Err(error)) => format!("Could not reset Fast Flag profile: {error}"),
                    None => "Fast Flag storage is unavailable.".into(),
                };
            }
            Message::ExportDiagnostics => {
                self.status = match self.export_diagnostics() {
                    Ok(path) => format!("Diagnostics exported to {}", path.display()),
                    Err(error) => format!("Could not export diagnostics: {error}"),
                };
            }
            Message::ClearStatus => self.status.clear(),
        }
        if self.status != previous_status && !self.status.is_empty() {
            let (level, code, message) = status_diagnostic(&self.status);
            if let Some(diagnostics) = &self.diagnostics {
                let _ = diagnostics.record(level, "app", code, message);
            }
        }
        Task::none()
    }

    fn persist_config(&mut self) {
        self.status = match &self.config_store {
            Some(store) => match store.save(&self.config) {
                Ok(()) => "Settings saved.".into(),
                Err(error) => format!("Could not save settings: {error}"),
            },
            None => "Settings could not be saved because configuration is unavailable.".into(),
        };
    }

    fn run_plugin_action(&mut self, id: String, action: PluginAction) -> Task<Message> {
        if self.plugin_action_pending {
            return Task::none();
        }
        let Some(store) = self.plugin_store.clone() else {
            self.status = "Plugin storage is unavailable.".into();
            return Task::none();
        };
        let manager = self.plugins.clone();
        self.plugin_action_pending = true;
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || match action {
                    PluginAction::Enable => manager
                        .enable(&id)
                        .map(|()| format!("Enabled plugin '{id}'."))
                        .map_err(|error| error.to_string()),
                    PluginAction::Disable => manager
                        .disable(&id)
                        .map(|()| format!("Disabled plugin '{id}'."))
                        .map_err(|error| error.to_string()),
                    PluginAction::Remove => manager
                        .unregister(&id)
                        .and_then(|()| store.remove(&id))
                        .map(|()| format!("Removed plugin '{id}'."))
                        .map_err(|error| error.to_string()),
                })
                .await
                .map_err(|_| "Plugin lifecycle worker failed safely".to_owned())?
            },
            Message::PluginActionCompleted,
        )
    }

    fn export_diagnostics(&self) -> Result<PathBuf, String> {
        let store = self
            .diagnostics
            .as_ref()
            .ok_or_else(|| "diagnostics storage is unavailable".to_owned())?;
        let base = self
            .config_store
            .as_ref()
            .and_then(|config| config.path().parent())
            .ok_or_else(|| "application data path is unavailable".to_owned())?;
        let directory = base.join("exports");
        std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_nanos();
        let path = directory.join(format!("diagnostics-{timestamp}.json"));
        store.export(&path).map_err(|error| error.to_string())?;
        Ok(path)
    }

    fn theme(&self) -> Theme {
        let use_light = match self.theme_mode {
            ThemeMode::Light => true,
            ThemeMode::Dark => false,
            ThemeMode::System => matches!(dark_light::detect(), Ok(dark_light::Mode::Light)),
        };
        let palette = if use_light {
            Palette {
                background: Color::from_rgb8(246, 246, 248),
                text: Color::from_rgb8(28, 28, 30),
                primary: Color::from_rgb8(0, 122, 255),
                success: Color::from_rgb8(40, 170, 90),
                danger: Color::from_rgb8(220, 45, 55),
            }
        } else {
            Palette {
                background: Color::from_rgb8(28, 28, 30),
                text: Color::from_rgb8(245, 245, 247),
                primary: Color::from_rgb8(10, 132, 255),
                success: Color::from_rgb8(48, 209, 88),
                danger: Color::from_rgb8(255, 69, 58),
            }
        };
        Theme::custom("arcticStrap".into(), palette)
    }

    fn view(&self) -> Element<'_, Message> {
        let sidebar = self.sidebar();
        let content = self.content();
        row![sidebar, content].height(Length::Fill).into()
    }

    fn sidebar(&self) -> Element<'_, Message> {
        let account_label = self
            .accounts
            .as_ref()
            .and_then(AccountStore::selected_account)
            .map(|account| account.display_name)
            .unwrap_or_else(|| "No account selected".into());

        let account = button(
            column![
                text(account_label).size(14),
                text("Account profiles").size(11)
            ]
            .spacing(4)
            .padding(10),
        )
        .width(Length::Fill)
        .on_press(Message::Navigate(Page::Accounts));

        let mut items = column![
            text(APPLICATION_NAME).size(20),
            text("Roblox companion").size(12),
            account,
        ]
        .spacing(12)
        .padding(16);

        let filter = self.search.to_lowercase();
        for (region, nav_items) in sidebar_navigation() {
            for item in nav_items {
                let Some(page) = Page::from_core(item.page) else {
                    continue;
                };
                if page == Page::Diagnostics || page == Page::Settings {
                    continue;
                }
                if !filter.is_empty() && !page.title().to_lowercase().contains(&filter) {
                    continue;
                }
                if region != arcticstrap_core::SidebarRegion::AccountSwitcher {
                    items = items.push(nav_button(page.title(), page, self.page));
                }
            }
        }

        let settings = column![
            text_input("Search settings", &self.search)
                .on_input(Message::SearchChanged)
                .padding(8),
            nav_button("Diagnostics & privacy", Page::Diagnostics, self.page),
            nav_button("Settings", Page::Settings, self.page),
        ]
        .spacing(6);

        container(
            column![
                scrollable(items).height(Length::Fill),
                settings,
                text("Windows 10 / 11").size(11),
            ]
            .spacing(12)
            .padding(12),
        )
        .width(230)
        .height(Length::Fill)
        .into()
    }

    fn content(&self) -> Element<'_, Message> {
        let body = match self.page {
            Page::Home => self.home_page(),
            Page::Installation => self.installation_page(),
            Page::Accounts => self.accounts_page(),
            Page::FastFlags => self.fast_flags_page(),
            Page::Customization => self.customization_page(),
            Page::Plugins => self.plugins_page(),
            Page::Integrations => self.integrations_page(),
            Page::Updates => self.simple_page(
                "Application updates",
                "Automatic updates are unavailable because a trusted signed update mechanism has not been established.",
            ),
            Page::Diagnostics => self.diagnostics_page(),
            Page::Settings => self.settings_page(),
        };

        let status: Element<'_, Message> = if self.status.is_empty() {
            column![].into()
        } else {
            row![
                text(&self.status).size(13),
                button("Dismiss").on_press(Message::ClearStatus)
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
        };

        container(
            column![
                text(self.page.title()).size(28),
                status,
                scrollable(body).height(Length::Fill),
            ]
            .spacing(16)
            .padding(28),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }

    fn home_page(&self) -> Element<'_, Message> {
        column![
            text("Manage Roblox Player settings in one place.").size(16),
            text("Installation and launch actions use Roblox's installed Player. Account profiles do not change the active Player session.").size(13),
            button("Open Roblox Player").on_press(Message::Navigate(Page::Installation)),
            text("Package authenticity is not currently established. Review the limitation before installing or repairing Roblox.").size(13),
        ]
        .spacing(14)
        .into()
    }

    fn installation_page(&self) -> Element<'_, Message> {
        let mut items = column![
            text("Installed Player versions").size(17),
            text("Roblox package publisher authenticity is not verified by arcticStrap.").size(13),
            button("Refresh installations").on_press(Message::RefreshInstallations),
        ]
        .spacing(10);

        if self.installations.is_empty() {
            items = items.push(text(
                "No installations loaded. Refresh to inspect the standard Windows location.",
            ));
        } else {
            for installation in &self.installations {
                let details = format!(
                    "{} · {:?}",
                    installation.version.as_deref().unwrap_or("Unknown version"),
                    installation.state
                );
                let launch = installation
                    .executable
                    .clone()
                    .map(Message::LaunchInstallation);
                let action = if launch.is_some() {
                    button("Launch Player").on_press_maybe(launch)
                } else {
                    button("Unavailable")
                };
                items = items.push(
                    row![
                        column![
                            text(details),
                            text(installation.root.display().to_string()).size(11)
                        ]
                        .width(Length::Fill),
                        action,
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center),
                );
            }
        }
        items.into()
    }

    fn accounts_page(&self) -> Element<'_, Message> {
        let selected_id = self
            .accounts
            .as_ref()
            .and_then(AccountStore::selected_account)
            .map(|account| account.user_id);
        let accounts = self
            .accounts
            .as_ref()
            .map(AccountStore::accounts)
            .unwrap_or_default();
        let mut items = column![
            text("Saved account profiles").size(17),
            text("Open Cloud OAuth profiles do not switch Roblox Player sessions.").size(13),
        ]
        .spacing(10);
        if accounts.is_empty() {
            items = items.push(text("No saved accounts."));
        } else {
            for account in accounts {
                let action = if selected_id.as_deref() == Some(account.user_id.as_str()) {
                    button("Selected")
                } else {
                    button("Select").on_press(Message::SelectAccount(account.user_id.clone()))
                };
                let removal =
                    if self.pending_account_removal.as_deref() == Some(account.user_id.as_str()) {
                        row![
                            button("Confirm removal").on_press(Message::ConfirmAccountRemoval),
                            button("Cancel").on_press(Message::CancelAccountRemoval),
                        ]
                        .spacing(6)
                    } else {
                        row![button("Remove")
                            .on_press(Message::RequestAccountRemoval(account.user_id.clone()))]
                    };
                items = items.push(
                    row![
                        column![
                            text(format!("{} (@{})", account.display_name, account.username)),
                            text(format!("{:?}", account.credential_state)).size(12),
                        ]
                        .width(Length::Fill),
                        action,
                        removal,
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center),
                );
            }
        }
        items
            .push(text_input(
                "Registered Roblox OAuth client ID",
                &self.config.roblox_oauth_client_id,
            )
            .on_input(Message::OAuthClientIdChanged)
            .padding(8))
            .push(text_input(
                "Registered loopback redirect URI",
                &self.config.roblox_oauth_redirect_uri,
            )
            .on_input(Message::OAuthRedirectUriChanged)
            .padding(8))
            .push(row![
                button("Save OAuth settings").on_press(Message::SaveOAuthSettings),
                if self.oauth_pending {
                    button("Cancel authorization").on_press(Message::CancelAccountSignIn)
                } else {
                    button("Add account").on_press(Message::BeginAccountSignIn)
                },
            ]
            .spacing(8))
            .push(text("Register this exact loopback URI for your Roblox OAuth application. The client ID is public; access and refresh tokens are stored in Windows Credential Manager. Open Cloud authorization does not switch Player sessions.").size(13))
            .into()
    }

    fn fast_flags_page(&self) -> Element<'_, Message> {
        let count = self
            .fast_flags
            .as_ref()
            .map(|store| store.catalog().supported_names().len())
            .unwrap_or(0);
        let supported = self
            .fast_flags
            .as_ref()
            .map(|store| {
                let filter = self.flag_filter.to_lowercase();
                store
                    .catalog()
                    .supported_names()
                    .into_iter()
                    .filter(|name| name.to_lowercase().contains(&filter))
                    .take(80)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let saved_flags = self
            .fast_flags
            .as_ref()
            .and_then(|store| store.search("").ok())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(name, value, status)| {
                let value = value?;
                if !name
                    .to_lowercase()
                    .contains(&self.flag_filter.to_lowercase())
                {
                    return None;
                }
                Some((
                    name,
                    value.to_string(),
                    format!("{:?}", status.verification),
                ))
            })
            .collect::<Vec<_>>();
        let profiles = self
            .fast_flags
            .as_ref()
            .and_then(|store| store.profiles().ok())
            .unwrap_or_default();
        let active_profile = self
            .fast_flags
            .as_ref()
            .map(FastFlagStore::active_profile)
            .unwrap_or("unavailable");
        let mut items = column![
            text("Supported configuration catalog").size(17),
            text(format!("Active profile: {active_profile}")),
            text(format!("{count} supported flags are currently loaded.")),
            text("Saved Fast Flag profiles are not applied to Roblox Player configuration.")
                .size(13),
            text("Unverified flags may be ignored or cause unexpected behavior in Roblox.")
                .size(13),
            button("Refresh official allowlist").on_press(Message::RefreshFlagCatalog),
            text_input("Filter supported flags", &self.flag_filter)
                .on_input(Message::FlagFilterChanged)
                .padding(8),
        ]
        .spacing(10);
        for profile in profiles {
            let label = if profile == active_profile {
                format!("• {profile}")
            } else {
                profile.clone()
            };
            let controls = if profile == "default" {
                row![button(text(label)).on_press(Message::SelectFlagProfile(profile))]
            } else {
                row![
                    button(text(label)).on_press(Message::SelectFlagProfile(profile.clone())),
                    button("Remove").on_press(Message::RemoveFlagProfile(profile)),
                ]
                .spacing(8)
            };
            items = items.push(controls);
        }
        if saved_flags.is_empty() {
            items = items.push(text("No values are saved in this profile."));
        } else {
            items = items.push(text("Saved profile values").size(15));
            for (name, value, verification) in saved_flags {
                items = items.push(
                    row![
                        button(text(format!("{name} = {value} · {verification}")))
                            .on_press(Message::LoadFlag(name.clone(), value)),
                        button("Remove").on_press(Message::RemoveFlag(name)),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                );
            }
        }
        items = items.push(
            row![
                text_input("New profile name", &self.new_flag_profile_name)
                    .on_input(Message::NewFlagProfileChanged)
                    .padding(8),
                button("Create profile").on_press(Message::CreateFlagProfile),
            ]
            .spacing(8),
        );
        if supported.is_empty() {
            items = items.push(text(
                "No supported flags loaded. Refresh the official allowlist while online.",
            ));
        } else {
            for flag in supported {
                items = items.push(text(flag).size(12));
            }
        }
        items = items.push(
            text_input("Flag name", &self.flag_name)
                .on_input(Message::FlagNameChanged)
                .padding(8),
        );
        items = items.push(
            text_input("JSON value (true, 5, or \"text\")", &self.flag_value)
                .on_input(Message::FlagValueChanged)
                .padding(8),
        );
        items = items.push(
            checkbox("Allow an unverified flag", self.allow_unverified_flags)
                .on_toggle(Message::AllowUnverifiedFlags),
        );
        items = items.push(
            row![
                button("Save to profile").on_press(Message::SaveFlag),
                button("Reset active profile").on_press(Message::ResetFlags)
            ]
            .spacing(8),
        );
        items.into()
    }

    fn customization_page(&self) -> Element<'_, Message> {
        column![
            text("Theme").size(17),
            button("Dark").on_press(Message::SetTheme(ThemeMode::Dark)),
            button("Light").on_press(Message::SetTheme(ThemeMode::Light)),
            button("System").on_press(Message::SetTheme(ThemeMode::System)),
            text("Managed appearance asset").size(17),
            text_input("Local PNG, JPEG, or WebP path", &self.asset_path)
                .on_input(Message::AssetPathChanged)
                .padding(8),
            button("Import asset into appearance profile").on_press(Message::ImportAsset),
            text("Appearance profile changes are saved locally. Managed assets are not applied to Roblox Player.").size(13),
        ]
        .spacing(10)
        .into()
    }

    fn plugins_page(&self) -> Element<'_, Message> {
        let records = self.plugins.records();
        let mut items = column![
            text("Registered plugins").size(17),
            text("Plugins run as WebAssembly with no WASI or filesystem/network access. Only the explicitly granted bounded diagnostics log capability is available.").size(13),
            text_input("Directory containing plugin.json and plugin.wasm", &self.plugin_package_path)
                .on_input(Message::PluginPackagePathChanged)
                .padding(8),
            checkbox("Grant bounded diagnostic logging", self.grant_plugin_diagnostics)
                .on_toggle(Message::GrantPluginDiagnostics),
            row![
                button("Discover installed").on_press_maybe((!self.plugin_action_pending).then_some(Message::RefreshPlugins)),
                button("Install sandboxed package").on_press_maybe((!self.plugin_action_pending).then_some(Message::InstallPlugin)),
            ]
            .spacing(8),
        ]
        .spacing(10);
        if records.is_empty() {
            items = items.push(text("No plugins are registered."));
        } else {
            for plugin in records {
                let mut actions = row![text(format!(
                    "{} · {} · {:?}",
                    plugin.manifest.name, plugin.manifest.version, plugin.state
                ))];
                if self.plugin_action_pending {
                    actions = actions.push(text("Plugin operation in progress"));
                } else {
                    if plugin.state == PluginState::Enabled {
                        actions = actions.push(
                            button("Disable")
                                .on_press(Message::PluginDisable(plugin.manifest.id.clone())),
                        );
                    } else if matches!(
                        plugin.state,
                        PluginState::Registered | PluginState::Disabled
                    ) {
                        actions = actions.push(
                            button("Enable")
                                .on_press(Message::PluginEnable(plugin.manifest.id.clone())),
                        );
                    }
                    if matches!(
                        plugin.state,
                        PluginState::Registered | PluginState::Disabled | PluginState::Failed
                    ) {
                        actions = actions.push(
                            button("Remove")
                                .on_press(Message::PluginRemove(plugin.manifest.id.clone())),
                        );
                    }
                }
                items = items.push(actions.spacing(8));
            }
        }
        items.into()
    }

    fn integrations_page(&self) -> Element<'_, Message> {
        let statuses = self.integrations.statuses();
        let discord_state = statuses
            .iter()
            .find(|status| status.id == "discord-rich-presence")
            .map(|status| status.state)
            .unwrap_or(IntegrationState::Disabled);
        let mut items = column![
            text("Optional integrations").size(17),
            text("Discord is optional. No connection occurs until you explicitly connect. The activity is generic and reveals only that arcticStrap is open.").size(13),
            text_input("Discord application ID", &self.discord_application_id)
                .on_input(Message::DiscordApplicationIdChanged)
                .padding(8),
            button("Save Discord settings").on_press_maybe(
                (discord_state != IntegrationState::Connected)
                    .then_some(Message::SaveDiscordSettings),
            ),
            if self.discord_connection_pending {
                button("Connecting...")
            } else if discord_state == IntegrationState::Connected {
                button("Disconnect Discord").on_press(Message::SetDiscordConnection(false))
            } else {
                button("Connect Discord").on_press_maybe(
                    (!self.discord_application_id.trim().is_empty())
                        .then_some(Message::SetDiscordConnection(true)),
                )
            },
        ]
        .spacing(10);
        if statuses.is_empty() {
            items = items.push(text("No external integrations are registered."));
        } else {
            for status in statuses {
                items = items.push(text(format!("{} · {:?}", status.id, status.state)));
            }
        }
        items.into()
    }

    fn diagnostics_page(&self) -> Element<'_, Message> {
        let telemetry_enabled = self
            .diagnostics
            .as_ref()
            .map(|store| store.preferences().telemetry_opt_in)
            .unwrap_or(false);
        let telemetry = checkbox(
            "Allow optional telemetry payload generation",
            telemetry_enabled,
        )
        .on_toggle(Message::SetTelemetry);
        let recent_events = self
            .diagnostics
            .as_ref()
            .map(|store| store.recent_events(8))
            .unwrap_or_default();
        let mut items = column![
            text("Diagnostics stay on this device unless you explicitly export them.").size(13),
            telemetry,
            button("Export redacted diagnostics").on_press(Message::ExportDiagnostics),
            text("No telemetry is sent automatically. Exported data should be reviewed before sharing.").size(13),
        ]
        .spacing(12);
        if recent_events.is_empty() {
            items = items.push(text("No application events have been recorded yet."));
        } else {
            items = items.push(text("Recent application events").size(15));
            for event in recent_events {
                items = items.push(text(format!(
                    "{} · {:?} · {}",
                    event.timestamp_unix, event.level, event.code
                )));
            }
        }
        items.into()
    }

    fn settings_page(&self) -> Element<'_, Message> {
        column![
            text("Application preferences").size(17),
            checkbox("Portable mode", self.config.portable_mode)
                .on_toggle(Message::SetPortableMode),
            text("Portable mode stores application data beside the installation. Restart after changing this setting; existing data is preserved during migration.").size(13),
            text(format!(
                "Configuration file: {}",
                self.config_store
                    .as_ref()
                    .map(|s| s.path().display().to_string())
                    .unwrap_or_else(|| "Unavailable".into())
            ))
            .size(12),
            text("Changes are written before the interface reports that they are saved.").size(13),
        ]
        .spacing(12)
        .into()
    }

    fn simple_page(&self, title: &'static str, detail: &'static str) -> Element<'_, Message> {
        column![text(title).size(17), text(detail).size(13)]
            .spacing(10)
            .into()
    }
}

#[derive(Clone, Copy)]
enum PluginAction {
    Enable,
    Disable,
    Remove,
}

fn status_diagnostic(status: &str) -> (DiagnosticLevel, &'static str, &'static str) {
    let lower = status.to_ascii_lowercase();
    let failed = lower.contains("could not")
        || lower.contains("failed")
        || lower.contains("unavailable")
        || lower.starts_with("startup needs attention");
    if failed {
        (
            DiagnosticLevel::Error,
            "action_failed",
            "An application action failed; inspect the visible status message.",
        )
    } else {
        (
            DiagnosticLevel::Info,
            "action_status",
            "An application action updated its status.",
        )
    }
}

fn loopback_redirect_address(redirect_uri: &str) -> Result<(reqwest::Url, SocketAddr), String> {
    let redirect = reqwest::Url::parse(redirect_uri)
        .map_err(|_| "The OAuth redirect URI is invalid.".to_owned())?;
    if redirect.scheme() != "http"
        || redirect.query().is_some()
        || redirect.fragment().is_some()
        || !redirect.username().is_empty()
        || redirect.password().is_some()
    {
        return Err(
            "The OAuth callback must be an HTTP loopback URI without query or fragment.".into(),
        );
    }
    let port = redirect
        .port()
        .ok_or_else(|| "The OAuth loopback redirect URI must include a port.".to_owned())?;
    let address = match redirect.host_str() {
        Some("localhost" | "127.0.0.1") => SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port),
        Some("::1" | "[::1]") => SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), port),
        _ => return Err("The OAuth callback listener may bind only to loopback.".into()),
    };
    Ok((redirect, address))
}

fn callback_url(redirect: &reqwest::Url, target: &str) -> Option<reqwest::Url> {
    if !target.starts_with('/') || target.starts_with("//") {
        return None;
    }
    let callback = redirect.join(target).ok()?;
    (callback.origin() == redirect.origin() && callback.path() == redirect.path())
        .then_some(callback)
}

async fn receive_oauth_callback<F>(
    listener: &TcpListener,
    redirect: &reqwest::Url,
    validate_callback: F,
    cancellation: &CancellationToken,
) -> Result<String, String>
where
    F: Fn(&str) -> bool,
{
    loop {
        let accepted = tokio::select! {
            _ = cancellation.cancelled() => {
                return Err("Account authorization was cancelled.".into());
            }
            accepted = listener.accept() => accepted,
        };
        let (mut stream, peer) =
            accepted.map_err(|_| "Could not accept the local OAuth callback.".to_owned())?;
        if !peer.ip().is_loopback() {
            continue;
        }
        let mut request = Vec::with_capacity(1024);
        let mut buffer = [0u8; 1024];
        while !request.windows(4).any(|window| window == b"\r\n\r\n") {
            let read = tokio::select! {
                _ = cancellation.cancelled() => {
                    return Err("Account authorization was cancelled.".into());
                }
                read = tokio::time::timeout(Duration::from_secs(10), stream.read(&mut buffer)) => read,
            };
            let count = match read {
                Ok(Ok(count)) => count,
                Ok(Err(_)) | Err(_) => {
                    let _ = respond_oauth_callback(&mut stream, false).await;
                    break;
                }
            };
            if count == 0 || request.len().saturating_add(count) > 8192 {
                let _ = respond_oauth_callback(&mut stream, false).await;
                break;
            }
            request.extend_from_slice(&buffer[..count]);
        }
        if !request.windows(4).any(|window| window == b"\r\n\r\n") {
            continue;
        }
        let first_line = request
            .split(|byte| *byte == b'\n')
            .next()
            .and_then(|line| std::str::from_utf8(line).ok())
            .map(str::trim_end)
            .unwrap_or_default();
        let mut parts = first_line.split_ascii_whitespace();
        if parts.next() != Some("GET") {
            let _ = respond_oauth_callback(&mut stream, false).await;
            continue;
        }
        let Some(target) = parts.next() else {
            let _ = respond_oauth_callback(&mut stream, false).await;
            continue;
        };
        let Some(callback) = callback_url(redirect, target) else {
            let _ = respond_oauth_callback(&mut stream, false).await;
            continue;
        };
        let callback = callback.to_string();
        if !validate_callback(&callback) {
            let _ = respond_oauth_callback(&mut stream, false).await;
            continue;
        }
        respond_oauth_callback(&mut stream, true).await?;
        return Ok(callback);
    }
}

async fn respond_oauth_callback(
    stream: &mut tokio::net::TcpStream,
    accepted: bool,
) -> Result<(), String> {
    let (status, body) = if accepted {
        ("200 OK", "Authorization received. Return to arcticStrap.")
    } else {
        ("400 Bad Request", "Invalid authorization callback.")
    };
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'\r\nX-Content-Type-Options: nosniff\r\n\r\n{body}",
        body.len()
    );
    stream
        .write_all(response.as_bytes())
        .await
        .map_err(|_| "Could not respond to the OAuth callback.".to_owned())
}

async fn run_oauth_sign_in(
    network: Ane,
    client_id: String,
    redirect_uri: String,
    account_index_path: PathBuf,
    cancellation: CancellationToken,
) -> Result<String, String> {
    let (redirect, address) = loopback_redirect_address(&redirect_uri)?;
    let listener = TcpListener::bind(address)
        .await
        .map_err(|_| "Could not bind the registered local OAuth callback port.".to_owned())?;
    let oauth = RobloxOAuthClient::new(network, client_id, redirect_uri)
        .map_err(|error| error.to_string())?;
    let attempt = oauth
        .begin_authorization()
        .map_err(|error| error.to_string())?;
    webbrowser::open(attempt.authorization_url())
        .map_err(|_| "Could not open the system browser for Roblox authorization.".to_owned())?;
    let callback = tokio::time::timeout(
        Duration::from_secs(300),
        receive_oauth_callback(
            &listener,
            &redirect,
            |callback| attempt.validate_redirect(callback).is_ok(),
            &cancellation,
        ),
    )
    .await
    .map_err(|_| "Roblox authorization timed out.".to_owned())??;
    let (identity, tokens) = oauth
        .complete_authorization(attempt, &callback)
        .await
        .map_err(|error| error.to_string())?;
    let account = AccountStore::open(account_index_path)
        .map_err(|error| error.to_string())?
        .add_authenticated_account(identity, tokens)
        .map_err(|error| error.to_string())?;
    Ok(account.username)
}

fn nav_button(label: &str, page: Page, selected: Page) -> iced::widget::Button<'_, Message> {
    let label = if page == selected {
        format!("•  {label}")
    } else {
        format!("   {label}")
    };
    button(text(label).size(14))
        .width(Length::Fill)
        .padding([8, 10])
        .on_press(Message::Navigate(page))
}

pub fn run() -> iced::Result {
    iced::application(APPLICATION_NAME, App::update, App::view)
        .theme(App::theme)
        .window_size((1000.0, 700.0))
        .run_with(|| (App::default(), Task::none()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpStream;

    #[test]
    fn oauth_listener_accepts_only_explicit_loopback_redirects() {
        let (redirect, address) =
            loopback_redirect_address("http://127.0.0.1:43829/callback").unwrap();
        assert_eq!(redirect.path(), "/callback");
        assert!(address.ip().is_loopback());
        assert!(loopback_redirect_address("http://0.0.0.0:43829/callback").is_err());
        assert!(loopback_redirect_address("https://127.0.0.1:43829/callback").is_err());
        assert!(loopback_redirect_address("http://127.0.0.1:43829/callback?next=x").is_err());
    }

    #[test]
    fn oauth_callback_target_cannot_change_host_or_path() {
        let redirect = reqwest::Url::parse("http://127.0.0.1:43829/callback").unwrap();
        let callback = callback_url(&redirect, "/callback?code=abc&state=state").unwrap();
        assert_eq!(callback.path(), "/callback");
        assert_eq!(callback.query(), Some("code=abc&state=state"));
        assert!(callback_url(&redirect, "//example.com/callback?code=abc").is_none());
        assert!(callback_url(&redirect, "/other?code=abc").is_none());
    }

    #[tokio::test]
    async fn oauth_listener_rejects_forged_state_and_accepts_matching_callback() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let address = listener.local_addr().unwrap();
        let redirect =
            reqwest::Url::parse(&format!("http://127.0.0.1:{}/callback", address.port())).unwrap();
        let cancellation = CancellationToken::new();
        let redirect_for_check = redirect.clone();
        let wait = tokio::spawn(async move {
            receive_oauth_callback(
                &listener,
                &redirect_for_check,
                |callback| {
                    reqwest::Url::parse(callback).ok().is_some_and(|url| {
                        url.query_pairs()
                            .any(|(key, value)| key == "state" && value == "expected-state")
                    })
                },
                &cancellation,
            )
            .await
        });

        let mut forged = TcpStream::connect(address).await.unwrap();
        forged
            .write_all(b"GET /callback?code=forged&state=wrong HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
            .await
            .unwrap();
        let mut forged_response = Vec::new();
        forged.read_to_end(&mut forged_response).await.unwrap();
        assert!(String::from_utf8_lossy(&forged_response).contains("400 Bad Request"));

        let mut valid = TcpStream::connect(address).await.unwrap();
        valid
            .write_all(
                b"GET /callback?code=valid&state=expected-state HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
            )
            .await
            .unwrap();
        let mut valid_response = Vec::new();
        valid.read_to_end(&mut valid_response).await.unwrap();
        assert!(String::from_utf8_lossy(&valid_response).contains("200 OK"));
        assert_eq!(
            wait.await.unwrap().unwrap(),
            format!(
                "http://127.0.0.1:{}/callback?code=valid&state=expected-state",
                address.port()
            )
        );
    }

    #[tokio::test]
    async fn oauth_listener_honors_cancellation_before_accepting() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let redirect = reqwest::Url::parse("http://127.0.0.1:43829/callback").unwrap();
        let cancellation = CancellationToken::new();
        cancellation.cancel();

        let result = receive_oauth_callback(&listener, &redirect, |_| true, &cancellation).await;

        assert!(result.unwrap_err().contains("cancelled"));
    }

    #[test]
    fn status_diagnostics_record_only_generic_messages() {
        let (level, code, message) =
            status_diagnostic("Could not read C:\\Users\\name\\secret.txt: token=secret");

        assert_eq!(level, DiagnosticLevel::Error);
        assert_eq!(code, "action_failed");
        assert!(!message.contains("secret"));
        assert!(!message.contains("C:\\Users"));
    }

    #[test]
    fn every_core_page_has_a_visible_application_route() {
        for page in [
            arcticstrap_core::AppPage::Home,
            arcticstrap_core::AppPage::Installation,
            arcticstrap_core::AppPage::Accounts,
            arcticstrap_core::AppPage::FastFlags,
            arcticstrap_core::AppPage::Customization,
            arcticstrap_core::AppPage::Plugins,
            arcticstrap_core::AppPage::Integrations,
            arcticstrap_core::AppPage::Updates,
            arcticstrap_core::AppPage::Diagnostics,
            arcticstrap_core::AppPage::Privacy,
            arcticstrap_core::AppPage::Settings,
        ] {
            assert!(Page::from_core(page).is_some());
        }
    }
}
