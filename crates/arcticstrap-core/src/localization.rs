use std::collections::HashMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct LocalePreference {
    pub locale: String,
}

impl Default for LocalePreference {
    fn default() -> Self {
        Self {
            locale: "en-US".to_owned(),
        }
    }
}

impl LocalePreference {
    pub fn normalized(&self) -> String {
        let normalized = self.locale.trim().replace('_', "-");
        if normalized.is_empty() {
            "en-US".to_owned()
        } else {
            normalized
        }
    }
}

#[derive(Debug, Clone)]
pub struct Localization {
    locale: LocalePreference,
    default_messages: HashMap<&'static str, &'static str>,
    messages: HashMap<String, HashMap<&'static str, &'static str>>,
}

impl Default for Localization {
    fn default() -> Self {
        Self::new(LocalePreference::default())
    }
}

impl Localization {
    pub fn new(locale: LocalePreference) -> Self {
        let mut default_messages = HashMap::new();
        default_messages.insert("app.ready", "arcticStrap is ready");
        default_messages.insert("app.shutdown", "arcticStrap is shutting down");
        default_messages.insert("error.configuration", "Configuration error: {message}");
        default_messages.insert("error.network", "Network error: {message}");
        default_messages.insert("status.loading", "Loading...");
        default_messages.insert("status.success", "Success");

        Self {
            locale,
            default_messages,
            messages: HashMap::new(),
        }
    }

    pub fn locale(&self) -> &str {
        &self.locale.locale
    }

    pub fn message(&self, key: &str) -> String {
        self.message_with(key, &HashMap::new())
    }

    pub fn message_with(&self, key: &str, parameters: &HashMap<&str, &str>) -> String {
        let template = self
            .messages
            .get(&self.locale.normalized())
            .and_then(|catalog| catalog.get(key))
            .or_else(|| self.default_messages.get(key))
            .copied()
            .unwrap_or(key);

        let mut rendered = template.to_owned();
        for (name, value) in parameters {
            rendered = rendered.replace(&format!("{{{name}}}"), value);
        }
        rendered
    }

    pub fn add_catalog(
        &mut self,
        locale: impl Into<String>,
        messages: impl IntoIterator<Item = (&'static str, &'static str)>,
    ) {
        let locale = locale.into().trim().replace('_', "-");
        self.messages.insert(locale, messages.into_iter().collect());
    }

    pub fn format_number(&self, number: i64) -> String {
        let sign = if number < 0 { '-' } else { '\0' };
        let digits = number.unsigned_abs().to_string();
        let locale = self.locale.normalized();
        let thousands = if locale.starts_with("de-")
            || locale.starts_with("fr-")
            || locale.starts_with("es-")
        {
            '.'
        } else {
            ','
        };

        let mut rendered = String::new();
        for (index, digit) in digits.chars().rev().enumerate() {
            if index > 0 && index % 3 == 0 {
                rendered.push(thousands);
            }
            rendered.push(digit);
        }
        let mut rendered: String = rendered.chars().rev().collect();
        if sign != '\0' {
            rendered.insert(0, sign);
        }
        rendered
    }

    pub fn format_decimal(&self, number: f64, decimal_places: usize) -> String {
        let rendered = format!("{number:.decimal_places$}");
        let locale = self.locale.normalized();
        if locale.starts_with("de-") || locale.starts_with("fr-") || locale.starts_with("es-") {
            rendered.replace('.', ",")
        } else {
            rendered
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageSeverity {
    Information,
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserMessage {
    pub severity: MessageSeverity,
    pub title: String,
    pub message: String,
}

impl UserMessage {
    pub fn new(
        severity: MessageSeverity,
        title: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            severity,
            title: title.into(),
            message: message.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_is_the_default_locale() {
        let localization = Localization::default();
        assert_eq!(localization.locale(), "en-US");
        assert_eq!(localization.message("status.loading"), "Loading...");
    }

    #[test]
    fn missing_translation_falls_back_to_key() {
        let localization = Localization::new(LocalePreference {
            locale: "fr-FR".to_owned(),
        });
        assert_eq!(localization.message("unknown.message"), "unknown.message");
    }

    #[test]
    fn parameters_are_rendered_utf8_safely() {
        let localization = Localization::default();
        let parameters = HashMap::from([("message", "設定を保存できません")]);
        assert_eq!(
            localization.message_with("error.configuration", &parameters),
            "Configuration error: 設定を保存できません"
        );
    }

    #[test]
    fn custom_catalogs_support_additional_locales() {
        let mut localization = Localization::new(LocalePreference {
            locale: "fr-FR".to_owned(),
        });
        localization.add_catalog("fr-FR", [("status.loading", "Chargement...")]);
        assert_eq!(localization.message("status.loading"), "Chargement...");
    }

    #[test]
    fn locale_normalizes_underscores() {
        let preference = LocalePreference {
            locale: "pt_BR".to_owned(),
        };
        assert_eq!(preference.normalized(), "pt-BR");
    }

    #[test]
    fn number_formatting_works() {
        let localization = Localization::default();
        assert_eq!(localization.format_number(1234), "1,234");
        assert_eq!(localization.format_number(-5678), "-5,678");
    }

    #[test]
    fn decimal_formatting_works() {
        let localization = Localization::default();
        assert_eq!(localization.format_decimal(12.3456, 2), "12.35");
        assert_eq!(localization.format_decimal(9.87654, 3), "9.877");
    }

    #[test]
    fn french_number_formatting() {
        let mut localization = Localization::new(LocalePreference {
            locale: "fr-FR".to_owned(),
        });
        localization.add_catalog("fr-FR", [("status.loading", "Chargement...")]);
        assert_eq!(localization.format_number(1234), "1.234");
        assert_eq!(localization.format_number(-5678), "-5.678");
    }

    #[test]
    fn french_decimal_formatting() {
        let mut localization = Localization::new(LocalePreference {
            locale: "fr-FR".to_owned(),
        });
        localization.add_catalog("fr-FR", [("status.loading", "Chargement...")]);
        assert_eq!(localization.format_decimal(12.3456, 2), "12,35");
        assert_eq!(localization.format_decimal(9.87654, 3), "9,877");
    }

    #[test]
    fn regional_number_and_decimal_formatting_is_supported() {
        let english = Localization::default();
        assert_eq!(english.format_number(1234567), "1,234,567");
        assert_eq!(english.format_decimal(1234.5, 2), "1234.50");

        let german = Localization::new(LocalePreference {
            locale: "de-DE".to_owned(),
        });
        assert_eq!(german.format_number(1234567), "1.234.567");
        assert_eq!(german.format_decimal(1234.5, 2), "1234,50");
    }
}
