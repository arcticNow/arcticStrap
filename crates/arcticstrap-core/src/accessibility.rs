use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AccessibilityPreferences {
    pub reduced_motion: bool,
    pub high_contrast: bool,
    pub text_scale_percent: u16,
}

impl Default for AccessibilityPreferences {
    fn default() -> Self {
        Self {
            reduced_motion: false,
            high_contrast: false,
            text_scale_percent: 100,
        }
    }
}

impl AccessibilityPreferences {
    pub fn validated(mut self) -> Self {
        self.text_scale_percent = self.text_scale_percent.clamp(75, 200);
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SemanticRole {
    Button,
    Link,
    Text,
    Heading,
    Status,
    Alert,
    Dialog,
    Navigation,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AccessibleDescription {
    pub name: String,
    pub description: Option<String>,
    pub role: SemanticRole,
}

impl AccessibleDescription {
    pub fn new(name: impl Into<String>, role: SemanticRole) -> Self {
        Self {
            name: name.into(),
            description: None,
            role,
        }
    }

    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }
}

impl Default for AccessibleDescription {
    fn default() -> Self {
        Self {
            name: String::new(),
            description: None,
            role: SemanticRole::Text,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusBehavior {
    NotFocusable,
    TabFocusable,
    InitialFocus,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accessibility_preferences_are_safe_by_default() {
        let preferences = AccessibilityPreferences::default();
        assert!(!preferences.reduced_motion);
        assert!(!preferences.high_contrast);
        assert_eq!(preferences.text_scale_percent, 100);
    }

    #[test]
    fn text_scale_is_bounded() {
        let too_small = AccessibilityPreferences {
            text_scale_percent: 10,
            ..AccessibilityPreferences::default()
        }
        .validated();
        assert_eq!(too_small.text_scale_percent, 75);

        let too_large = AccessibilityPreferences {
            text_scale_percent: 500,
            ..AccessibilityPreferences::default()
        }
        .validated();
        assert_eq!(too_large.text_scale_percent, 200);
    }

    #[test]
    fn accessible_description_is_role_and_name_based() {
        let description = AccessibleDescription::new("Close", SemanticRole::Button)
            .with_description("Close the current window");
        assert_eq!(description.role, SemanticRole::Button);
        assert_eq!(description.name, "Close");
        assert_eq!(
            description.description.as_deref(),
            Some("Close the current window")
        );
    }
}
