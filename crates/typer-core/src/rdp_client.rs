//! RDP-клиент: окна его сессий становятся чатами.

use serde::{Deserialize, Serialize};

use crate::platform::Platform;

/// Идентификатор Windows App на macOS (bundle ID).
pub const WINDOWS_APP_CLIENT_ID: &str = "com.microsoft.rdc.macos";

/// Клиента определяет `client_id`: на macOS bundle ID, на Windows имя
/// исполняемого файла, на Linux значение `WM_CLASS`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RdpClient {
    pub client_id: String,
    pub name: String,
    /// Заголовки служебных окон — они не чаты.
    pub service_window_titles: Vec<String>,
    /// Есть ли у клиента режимы клавиатуры (меню Keyboard Mode, ⌃⌘U/⌃⌘K).
    pub has_keyboard_modes: bool,
}

impl RdpClient {
    pub fn windows_app() -> Self {
        Self {
            client_id: WINDOWS_APP_CLIENT_ID.into(),
            name: "Windows App".into(),
            service_window_titles: vec!["Connection Center".into(), "Settings".into()],
            has_keyboard_modes: true,
        }
    }

    /// Клиенты по умолчанию. Значения для Windows и Linux не проверены на
    /// живых клиентах: `WM_CLASS` и заголовки служебных окон уточнятся на
    /// этапах 6 и 7.
    pub fn defaults_for(platform: Platform) -> Vec<Self> {
        let plain = |client_id: &str, name: &str, service: &[&str]| Self {
            client_id: client_id.into(),
            name: name.into(),
            service_window_titles: service.iter().map(|&s| s.into()).collect(),
            has_keyboard_modes: false,
        };
        match platform {
            Platform::MacOs => vec![Self::windows_app()],
            Platform::Windows => {
                vec![plain(
                    "mstsc.exe",
                    "Remote Desktop Connection",
                    &["Remote Desktop Connection"],
                )]
            }
            Platform::Linux => vec![
                plain("remmina", "Remmina", &["Remmina Remote Desktop Client"]),
                plain("xfreerdp", "FreeRDP (X11)", &[]),
                plain("sdl-freerdp", "FreeRDP (SDL)", &[]),
            ],
        }
    }

    pub fn is_windows_app(&self) -> bool {
        self.client_id == WINDOWS_APP_CLIENT_ID
    }
}

/// Чтение: отсутствующее поле берётся по умолчанию, как в Swift.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RdpClientRaw {
    #[serde(default)]
    client_id: String,
    name: Option<String>,
    #[serde(default)]
    service_window_titles: Vec<String>,
    has_keyboard_modes: Option<bool>,
}

impl<'de> Deserialize<'de> for RdpClient {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let raw = RdpClientRaw::deserialize(d)?;
        let is_windows_app = raw.client_id == WINDOWS_APP_CLIENT_ID;
        Ok(Self {
            name: raw.name.unwrap_or_else(|| raw.client_id.clone()),
            has_keyboard_modes: raw.has_keyboard_modes.unwrap_or(is_windows_app),
            client_id: raw.client_id,
            service_window_titles: raw.service_window_titles,
        })
    }
}
