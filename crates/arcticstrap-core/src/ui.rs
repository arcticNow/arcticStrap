use serde::{Deserialize, Serialize};

use crate::{AccessibleDescription, SemanticRole};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AppPage {
    Home,
    Installation,
    Accounts,
    FastFlags,
    Customization,
    Plugins,
    Integrations,
    Updates,
    Diagnostics,
    Privacy,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarRegion {
    AccountSwitcher,
    Navigation,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewState {
    Loading,
    Ready,
    Empty,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavigationItem {
    pub page: AppPage,
    pub label_key: &'static str,
    pub description: AccessibleDescription,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesignTokens {
    pub window_min_width: u16,
    pub window_min_height: u16,
    pub sidebar_width: u16,
    pub spacing_unit: u8,
    pub corner_radius: u8,
    pub dark_background: &'static str,
    pub dark_surface: &'static str,
    pub dark_text: &'static str,
    pub dark_muted_text: &'static str,
    pub accent: &'static str,
    pub focus_ring: &'static str,
}

impl Default for DesignTokens {
    fn default() -> Self {
        Self {
            window_min_width: 760,
            window_min_height: 520,
            sidebar_width: 220,
            spacing_unit: 8,
            corner_radius: 6,
            dark_background: "#111318",
            dark_surface: "#191C23",
            dark_text: "#F0F2F7",
            dark_muted_text: "#A4A9B5",
            accent: "#78A6FF",
            focus_ring: "#A8C5FF",
        }
    }
}

pub fn sidebar_navigation() -> Vec<(SidebarRegion, Vec<NavigationItem>)> {
    let account = NavigationItem {
        page: AppPage::Accounts,
        label_key: "nav.accounts",
        description: AccessibleDescription::new("Account switcher", SemanticRole::Navigation)
            .with_description("Select or manage an account profile"),
    };
    let pages = [
        (AppPage::Home, "nav.home", "Home"),
        (
            AppPage::Installation,
            "nav.installation",
            "Manage Roblox Player installation",
        ),
        (AppPage::Accounts, "nav.accounts", "Manage account profiles"),
        (
            AppPage::FastFlags,
            "nav.fast_flags",
            "Manage Fast Flag profiles",
        ),
        (
            AppPage::Customization,
            "nav.customization",
            "Manage appearance and assets",
        ),
        (AppPage::Plugins, "nav.plugins", "Manage trusted plugins"),
        (
            AppPage::Integrations,
            "nav.integrations",
            "Manage optional integrations",
        ),
        (AppPage::Updates, "nav.updates", "Application updates"),
        (
            AppPage::Diagnostics,
            "nav.diagnostics",
            "View and export diagnostics",
        ),
        (
            AppPage::Privacy,
            "nav.privacy",
            "Manage privacy preferences",
        ),
    ]
    .into_iter()
    .map(|(page, label_key, name)| NavigationItem {
        page,
        label_key,
        description: AccessibleDescription::new(name, SemanticRole::Link),
    })
    .collect();
    let settings = vec![NavigationItem {
        page: AppPage::Settings,
        label_key: "nav.settings",
        description: AccessibleDescription::new("Settings", SemanticRole::Link),
    }];
    vec![
        (SidebarRegion::AccountSwitcher, vec![account]),
        (SidebarRegion::Navigation, pages),
        (SidebarRegion::Settings, settings),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_switcher_is_first_sidebar_region_and_navigation_is_described() {
        let regions = sidebar_navigation();
        assert_eq!(regions[0].0, SidebarRegion::AccountSwitcher);
        assert!(regions
            .iter()
            .flat_map(|(_, items)| items)
            .all(|item| !item.description.name.is_empty()));
    }

    #[test]
    fn design_tokens_have_compact_consistent_geometry_and_visible_focus() {
        let tokens = DesignTokens::default();
        assert!(tokens.sidebar_width < tokens.window_min_width);
        assert!(tokens.spacing_unit > 0);
        assert_ne!(tokens.focus_ring, tokens.dark_background);
    }
}
