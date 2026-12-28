//! Порты тестов декодирования из `PersistenceTests.swift` и `SettingsStoreTests.swift`
//! (то, что не требует файлов), плюс проверки формата JSON и умолчаний по ОС.

#![allow(clippy::assert_is_empty)]

mod common;

use common::*;
use serde_json::json;
use typer_core::time::{format_date, parse_date};
use typer_core::{
    Chat, ChatSettings, CredentialAuthenticationMode, DeliveryResult, GlobalSettings, HotKey, HotKeyBindings, Message,
    Modifier, Platform, RdpClient, WINDOWS_APP_CLIENT_ID,
};

#[test]
fn chat_decodes_with_missing_keys() {
    let chats: Vec<Chat> = serde_json::from_str(r#"[{"clientId":"app","title":"Старый"}]"#).unwrap();
    assert_eq!(chats.len(), 1);
    assert_eq!(chats[0].title, "Старый");
    assert_eq!(chats[0].settings, ChatSettings::default());
    assert!(chats[0].messages.is_empty() && !chats[0].pinned && chats[0].last_sent_at.is_none());
    // Нет lastSeenAt — «только что виден».
    assert!((chrono::Utc::now() - chats[0].last_seen_at).num_seconds().abs() < 5);
}

#[test]
fn message_decodes_with_missing_keys() {
    let json = r#"
        {"id":"d5a3e6a3-15fa-4d88-bb16-6d7db9df2adf","date":"2023-11-14T22:13:20Z",
         "text":"Старое сообщение","length":16,"source":"field","result":{"finished":{}}}"#;
    let message: Message = serde_json::from_str(json).unwrap();
    assert_eq!(message.text.as_deref(), Some("Старое сообщение"));
    assert!(!message.is_pinned());
    assert_eq!(message.send_count(), 1);
    assert_eq!(message.date, t(0));
}

#[test]
fn send_count_of_unfinished_message_defaults_to_zero() {
    let json = r#"{"id":"D5A3E6A3-15FA-4D88-BB16-6D7DB9DF2ADF","date":"2023-11-14T22:13:20.000Z",
        "length":3,"source":"clipboard","result":{"failed":{"_0":"x"}}}"#;
    let message: Message = serde_json::from_str(json).unwrap();
    assert_eq!(message.send_count(), 0);
    assert!(message.is_secret());
}

#[test]
fn dates_without_fraction_decode() {
    let chats: Vec<Chat> =
        serde_json::from_str(r#"[{"clientId":"app","title":"A","lastSeenAt":"2023-11-14T22:13:20Z"}]"#).unwrap();
    assert_eq!(chats[0].last_seen_at, t(0));
}

#[test]
fn dates_are_iso8601_with_milliseconds() {
    assert_eq!(format_date(&t(0)), "2023-11-14T22:13:20.000Z");
    let parsed = parse_date("2026-12-28T16:20:00.123Z").unwrap();
    assert_eq!(format_date(&parsed), "2026-12-28T16:20:00.123Z");
    assert_eq!(parse_date("2023-11-14T22:13:20Z").unwrap(), t(0));
}

#[test]
fn delivery_result_keeps_swift_json_shape() {
    let cases = [
        (DeliveryResult::Finished, json!({"finished": {}})),
        (
            DeliveryResult::Stopped {
                typed: 5,
                reason: "стоп".into(),
            },
            json!({"stopped": {"typed": 5, "reason": "стоп"}}),
        ),
        (
            DeliveryResult::Failed("ошибка".into()),
            json!({"failed": {"_0": "ошибка"}}),
        ),
    ];
    for (result, expected) in cases {
        assert_eq!(serde_json::to_value(&result).unwrap(), expected);
        assert_eq!(serde_json::from_value::<DeliveryResult>(expected).unwrap(), result);
    }
}

#[test]
fn ids_are_written_uppercase() {
    let chat = Chat::new(APP_A, "A", ChatSettings::default(), t(0));
    let value = serde_json::to_value(&chat).unwrap();
    let id = value["id"].as_str().unwrap();
    assert_eq!(id, id.to_uppercase());
    assert_eq!(serde_json::from_value::<Chat>(value).unwrap(), chat);
}

#[test]
fn authentication_settings_without_inactivity_keep_existing_choices() {
    let settings: GlobalSettings = serde_json::from_str(
        r#"{"credentialAuthentication":{"afterOpening":false,"afterSystemUnlock":true,"mode":"never"}}"#,
    )
    .unwrap();
    let settings = settings.credential_authentication;
    assert!(!settings.after_opening);
    assert!(settings.after_system_unlock);
    assert!(!settings.after_inactivity);
    assert_eq!(settings.mode, CredentialAuthenticationMode::Never);
}

#[test]
fn missing_keys_take_defaults() {
    let json = r#"
        {"historyLimit": 40,
         "defaultChatSettings": {"delayMs": 3},
         "hotKeys": {"typeClipboard": {"key": "S", "modifiers": ["super"]}},
         "clients": [{"clientId": "com.microsoft.rdc.macos", "name": "Windows App"},
                     {"clientId": "other", "name": "Other", "serviceWindowTitles": ["Hub"]}]}"#;
    let s: GlobalSettings = serde_json::from_str(json).unwrap();
    let d = GlobalSettings::default();
    assert_eq!(s.history_limit, 40);
    assert_eq!(s.confirm_threshold, d.confirm_threshold);
    assert_eq!(s.inactive_chat_days, d.inactive_chat_days);
    assert_eq!(s.switch_keyboard_mode, d.switch_keyboard_mode);
    assert_eq!(s.launch_at_login, d.launch_at_login);
    assert_eq!(
        s.default_chat_settings,
        ChatSettings {
            delay_ms: 3,
            ..ChatSettings::default()
        }
    );
    assert_eq!(s.hot_keys.type_clipboard, HotKey::new("S", &[Modifier::Super]));
    assert_eq!(s.hot_keys.type_clipboard_secret, d.hot_keys.type_clipboard_secret);
    assert_eq!(s.clients.len(), 2);
    assert!(s.clients[0].service_window_titles.is_empty());
    assert!(s.clients[0].has_keyboard_modes);
    assert_eq!(s.clients[1].service_window_titles, ["Hub"]);
    assert!(!s.clients[1].has_keyboard_modes);
}

#[test]
fn client_name_defaults_to_client_id() {
    let client: RdpClient = serde_json::from_str(r#"{"clientId":"x.y"}"#).unwrap();
    assert_eq!(client.name, "x.y");
    assert!(!client.has_keyboard_modes);
}

#[test]
fn empty_object_gives_defaults() {
    let decoded: GlobalSettings = serde_json::from_str("{}").unwrap();
    assert_eq!(decoded, GlobalSettings::default());
}

#[test]
fn encoding_stays_synthesized() {
    let value = serde_json::to_value(GlobalSettings::default()).unwrap();
    for key in [
        "clients",
        "defaultChatSettings",
        "hotKeys",
        "switchKeyboardMode",
        "historyLimit",
        "confirmThreshold",
        "inactiveChatDays",
        "launchAtLogin",
        "credentialAuthentication",
    ] {
        assert!(value.get(key).is_some(), "{key}");
    }
}

#[test]
fn defaults_per_platform() {
    use Modifier::{Alt, Ctrl, Shift, Super};
    let mac = HotKeyBindings::defaults_for(Platform::MacOs);
    assert_eq!(mac.type_clipboard, HotKey::new("V", &[Ctrl, Alt, Super]));
    assert_eq!(mac.type_clipboard_secret, HotKey::new("V", &[Ctrl, Alt, Shift, Super]));
    let win = HotKeyBindings::defaults_for(Platform::Windows);
    assert_eq!(win, HotKeyBindings::defaults_for(Platform::Linux));
    assert_eq!(win.type_clipboard, HotKey::new("V", &[Ctrl, Alt, Shift]));
    assert_eq!(win.type_clipboard_secret, HotKey::new("B", &[Ctrl, Alt, Shift]));
    assert_eq!(
        serde_json::to_value(&mac.type_clipboard).unwrap(),
        json!({"key": "V", "modifiers": ["ctrl", "alt", "super"]})
    );

    let clients = |p| {
        RdpClient::defaults_for(p)
            .into_iter()
            .map(|c| c.client_id)
            .collect::<Vec<_>>()
    };
    assert_eq!(clients(Platform::MacOs), [WINDOWS_APP_CLIENT_ID]);
    assert_eq!(clients(Platform::Windows), ["mstsc.exe"]);
    assert_eq!(clients(Platform::Linux), ["remmina", "xfreerdp", "sdl-freerdp"]);
    assert!(RdpClient::defaults_for(Platform::MacOs)[0].has_keyboard_modes);
    assert!(
        RdpClient::defaults_for(Platform::Linux)
            .iter()
            .all(|c| !c.has_keyboard_modes)
    );
}

#[test]
fn connection_defaults_follow_client() {
    let mut chat = Chat::new(WINDOWS_APP_CLIENT_ID, "Сервер", ChatSettings::default(), t(0));
    chat.connection_file_path = Some("/tmp/server.rdp".into());
    assert_eq!(
        chat.effective_connection_method(),
        typer_core::ConnectionMethod::SavedDevice
    );
    assert_eq!(chat.effective_connection_device_name(), "Сервер");
    chat.client_id = "other".into();
    assert_eq!(chat.effective_connection_method(), typer_core::ConnectionMethod::File);
}
