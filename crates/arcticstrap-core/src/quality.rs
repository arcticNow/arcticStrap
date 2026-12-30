use serde::{Deserialize, Serialize};

use crate::UserMessage;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct QualityPreferences {
    pub notifications_enabled: bool,
    pub background_status_enabled: bool,
    pub system_tray_enabled: bool,
}

impl Default for QualityPreferences {
    fn default() -> Self {
        Self {
            notifications_enabled: true,
            background_status_enabled: false,
            system_tray_enabled: false,
        }
    }
}

#[derive(Debug)]
pub struct NotificationQueue {
    limit: usize,
    messages: Vec<UserMessage>,
}

impl NotificationQueue {
    pub fn new(limit: usize) -> Self {
        Self {
            limit: limit.max(1),
            messages: Vec::new(),
        }
    }

    pub fn push(&mut self, message: UserMessage) -> bool {
        if self.messages.len() >= self.limit {
            self.messages.remove(0);
        }
        self.messages.push(message);
        true
    }

    pub fn pop(&mut self) -> Option<UserMessage> {
        (!self.messages.is_empty()).then(|| self.messages.remove(0))
    }

    pub fn clear(&mut self) {
        self.messages.clear();
    }

    pub fn len(&self) -> usize {
        self.messages.len()
    }

    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }
}

impl Default for NotificationQueue {
    fn default() -> Self {
        Self::new(50)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusIndicator {
    Idle,
    Loading,
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackgroundStatus {
    pub indicator: StatusIndicator,
    pub message: String,
}

impl BackgroundStatus {
    pub fn new(indicator: StatusIndicator, message: impl Into<String>) -> Self {
        Self {
            indicator,
            message: message.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MessageSeverity, UserMessage};

    #[test]
    fn quality_preferences_have_sensible_defaults() {
        let preferences = QualityPreferences::default();
        assert!(preferences.notifications_enabled);
        assert!(!preferences.background_status_enabled);
        assert!(!preferences.system_tray_enabled);
    }

    #[test]
    fn notification_queue_is_bounded_and_fifo() {
        let mut queue = NotificationQueue::new(2);
        queue.push(UserMessage::new(
            MessageSeverity::Information,
            "One",
            "First",
        ));
        queue.push(UserMessage::new(
            MessageSeverity::Information,
            "Two",
            "Second",
        ));
        queue.push(UserMessage::new(
            MessageSeverity::Information,
            "Three",
            "Third",
        ));

        assert_eq!(queue.len(), 2);
        assert_eq!(queue.pop().unwrap().title, "Two");
        assert_eq!(queue.pop().unwrap().title, "Three");
        assert!(queue.is_empty());
    }

    #[test]
    fn background_status_is_structured() {
        let status = BackgroundStatus::new(StatusIndicator::Loading, "Checking updates");
        assert_eq!(status.indicator, StatusIndicator::Loading);
        assert_eq!(status.message, "Checking updates");
    }
}
