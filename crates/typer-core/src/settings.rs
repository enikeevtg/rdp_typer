//! Глобальные настройки.

use serde::{Deserialize, Serialize};

use crate::credentials::CredentialAuthenticationSettings;
use crate::hotkey::HotKeyBindings;
use crate::models::ChatSettings;
use crate::platform::Platform;
use crate::rdp_client::RdpClient;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GlobalSettings {
    pub clients: Vec<RdpClient>,
    /// Настройки первого чата клиента; следующие берут их у последнего чата
    /// того же клиента.
    pub default_chat_settings: ChatSettings,
    pub hot_keys: HotKeyBindings,
    /// Перед набором включать в клиенте Unicode, после — вернуть исходный режим.
    pub switch_keyboard_mode: bool,
    /// Сколько последних незакреплённых сообщений хранить на чат.
    pub history_limit: usize,
    /// Текст длиннее — только после подтверждения.
    pub confirm_threshold: usize,
    /// Через сколько дней удалять неактивный чат с историей.
    pub inactive_chat_days: u32,
    pub launch_at_login: bool,
    pub credential_authentication: CredentialAuthenticationSettings,
}

impl GlobalSettings {
    pub fn defaults_for(platform: Platform) -> Self {
        Self {
            clients: RdpClient::defaults_for(platform),
            default_chat_settings: ChatSettings::default(),
            hot_keys: HotKeyBindings::defaults_for(platform),
            switch_keyboard_mode: true,
            history_limit: 11,
            confirm_threshold: 2000,
            inactive_chat_days: 30,
            launch_at_login: true,
            credential_authentication: CredentialAuthenticationSettings::default(),
        }
    }
}

impl Default for GlobalSettings {
    fn default() -> Self {
        Self::defaults_for(Platform::current())
    }
}
