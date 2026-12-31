//! Локализация на Fluent: выбор языка, сообщения с аргументами, числа по языку.

use std::sync::Arc;

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};
use typer_model::{Localizer, StorageIssue};
use typer_platform::{StopReason, TypingError};
use unic_langid::LanguageIdentifier;

/// Ресурсы Fluent по владельцам. Чтобы добавить ключ, правьте файл своего экрана
/// в обоих языках; новый файл подключается здесь.
const RU_FTL: [&str; 6] = [
    include_str!("../i18n/ru/app.ftl"),
    include_str!("../i18n/ru/sidebar.ftl"),
    include_str!("../i18n/ru/chat.ftl"),
    include_str!("../i18n/ru/settings.ftl"),
    include_str!("../i18n/ru/dialogs.ftl"),
    include_str!("../i18n/ru/credentials.ftl"),
];
const EN_FTL: [&str; 6] = [
    include_str!("../i18n/en/app.ftl"),
    include_str!("../i18n/en/sidebar.ftl"),
    include_str!("../i18n/en/chat.ftl"),
    include_str!("../i18n/en/settings.ftl"),
    include_str!("../i18n/en/dialogs.ftl"),
    include_str!("../i18n/en/credentials.ftl"),
];

/// Имя переменной окружения, которая задаёт язык (`ru` или `en`).
pub const LANG_ENV: &str = "RDP_TYPER_LANG";

/// Язык интерфейса.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Ru,
    En,
}

impl Lang {
    /// Язык по коду: `ru…` — русский, остальное — английский.
    fn from_code(code: &str) -> Self {
        if code.trim().to_lowercase().starts_with("ru") {
            Self::Ru
        } else {
            Self::En
        }
    }

    /// Выбирает язык: сначала переопределение, затем система.
    pub fn select(override_code: Option<&str>, system_code: Option<&str>) -> Self {
        match (override_code, system_code) {
            (Some(code), _) if matches!(code.trim().to_lowercase().as_str(), "ru" | "en") => Self::from_code(code),
            (_, Some(code)) => Self::from_code(code),
            _ => Self::En,
        }
    }

    /// Язык по `RDP_TYPER_LANG` и языку системы.
    pub fn detect() -> Self {
        Self::select(
            std::env::var(LANG_ENV).ok().as_deref(),
            sys_locale::get_locale().as_deref(),
        )
    }

    fn tag(self) -> &'static str {
        match self {
            Self::Ru => "ru",
            Self::En => "en",
        }
    }

    /// Разделитель тысяч: у русского неразрывный пробел, как в `ru_RU` у Swift.
    fn group_separator(self) -> &'static str {
        match self {
            Self::Ru => "\u{a0}",
            Self::En => ",",
        }
    }
}

/// Набор сообщений одного языка. Дёшево клонируется.
#[derive(Clone)]
pub struct I18n {
    inner: Arc<Inner>,
}

struct Inner {
    lang: Lang,
    bundle: FluentBundle<FluentResource>,
}

impl I18n {
    pub fn new(lang: Lang) -> Self {
        let sources = match lang {
            Lang::Ru => &RU_FTL,
            Lang::En => &EN_FTL,
        };
        let id: LanguageIdentifier = lang.tag().parse().expect("код языка");
        let mut bundle = FluentBundle::new_concurrent(vec![id]);
        // Без символов изоляции направления: в тексте они не нужны.
        bundle.set_use_isolating(false);
        for source in sources {
            let resource = FluentResource::try_new((*source).to_owned()).expect("ошибка в .ftl");
            bundle.add_resource(resource).expect("повтор ключей в .ftl");
        }
        Self {
            inner: Arc::new(Inner { lang, bundle }),
        }
    }

    pub fn lang(&self) -> Lang {
        self.inner.lang
    }

    /// Сообщение без аргументов.
    pub fn tr(&self, id: &str) -> String {
        self.tr_args(id, None)
    }

    /// Сообщение с аргументами. Нет ключа — возвращается сам ключ.
    pub fn tr_args(&self, id: &str, args: Option<&FluentArgs>) -> String {
        let bundle = &self.inner.bundle;
        let Some(pattern) = bundle.get_message(id).and_then(|m| m.value()) else {
            return id.to_owned();
        };
        let mut errors = Vec::new();
        bundle.format_pattern(pattern, args, &mut errors).into_owned()
    }

    /// Сообщение с аргументами списком: `i18n.tr_with("key", [("name", "x".into())])`.
    pub fn tr_with<'a>(&self, id: &str, args: impl IntoIterator<Item = (&'a str, FluentValue<'a>)>) -> String {
        let mut fluent_args = FluentArgs::new();
        for (name, value) in args {
            fluent_args.set(name, value);
        }
        self.tr_args(id, Some(&fluent_args))
    }

    /// «15 230 символов» / «15,230 characters»: число для склонения и текст числа по языку.
    pub fn chars_count(&self, count: u64) -> String {
        let mut args = FluentArgs::new();
        args.set("count", FluentValue::from(count));
        args.set("formatted", format_number(self.inner.lang, count));
        self.tr_args("chars-count", Some(&args))
    }

    /// Текст проблемы файла данных на языке интерфейса.
    pub fn storage_issue(&self, issue: &StorageIssue) -> String {
        match issue {
            StorageIssue::Recovered { backup } => {
                self.tr_with("storage-issue-recovered", [("file", backup.as_str().into())])
            }
            StorageIssue::Read { file, message } => self.tr_with(
                "storage-issue-read",
                [("file", file.as_str().into()), ("message", message.as_str().into())],
            ),
            StorageIssue::Write { file, message } => self.tr_with(
                "storage-issue-write",
                [("file", file.as_str().into()), ("message", message.as_str().into())],
            ),
            StorageIssue::Other(text) => text.clone(),
        }
    }

    /// Надписи меню значка в строке меню или трее.
    pub fn status_labels(&self) -> typer_platform::StatusLabels {
        typer_platform::StatusLabels {
            open_window: self.tr("status-open-window"),
            open_settings: self.tr("status-open-settings"),
            stop: self.tr("status-stop"),
            quit: self.tr("status-quit"),
        }
    }
}

/// Тексты причин остановки и ошибок набора для истории (`DeliveryResult`).
pub struct FluentLocalizer(pub I18n);

impl Localizer for FluentLocalizer {
    fn stop_reason(&self, reason: StopReason) -> String {
        self.0.tr(match reason {
            StopReason::UserKey => "stop-reason-user-key",
            StopReason::UserModifier => "stop-reason-user-modifier",
            StopReason::MouseClick => "stop-reason-mouse-click",
            StopReason::FocusLost => "stop-reason-focus-lost",
            StopReason::StopRequested => "stop-reason-stop-requested",
        })
    }

    fn typing_error(&self, error: &TypingError) -> String {
        let id = match error {
            TypingError::AlreadyTyping => "typing-error-already-typing",
            TypingError::PermissionDenied => "typing-error-permission-denied",
            TypingError::ClientNotFrontmost => "typing-error-client-not-frontmost",
            TypingError::KeyboardModeFailed => "typing-error-keyboard-mode-failed",
            TypingError::EventCreationFailed => "typing-error-event-creation-failed",
            TypingError::TargetElevated => "typing-error-target-elevated",
            TypingError::Unsupported => "typing-error-unsupported",
            TypingError::Other(message) => {
                return self
                    .0
                    .tr_with("typing-error-other", [("message", message.as_str().into())]);
            }
        };
        self.0.tr(id)
    }

    fn credential_entered(&self, name: &str) -> String {
        self.0.tr_with("credential-entered", [("name", name.into())])
    }

    fn credential_auth_reason(&self) -> String {
        self.0.tr("credential-auth-reason")
    }
}

/// Число с разделителями тысяч по языку.
pub fn format_number(lang: Lang, value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push_str(lang.group_separator());
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use fluent_syntax::ast::Entry;
    use typer_model::RussianReasons;

    use super::*;

    /// Все ключи (сообщения и термы) набора ресурсов.
    fn keys(sources: &[&str]) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        for source in sources {
            let resource = FluentResource::try_new((*source).to_owned()).expect("ошибка в .ftl");
            for entry in resource.entries() {
                match entry {
                    Entry::Message(m) => out.insert(m.id.name.to_owned()),
                    Entry::Term(t) => out.insert(format!("-{}", t.id.name)),
                    _ => false,
                };
            }
        }
        out
    }

    #[test]
    fn ru_and_en_have_same_keys() {
        let (ru, en) = (keys(&RU_FTL), keys(&EN_FTL));
        let only_ru: Vec<_> = ru.difference(&en).collect();
        let only_en: Vec<_> = en.difference(&ru).collect();
        assert!(only_ru.is_empty(), "нет в en: {only_ru:?}");
        assert!(only_en.is_empty(), "нет в ru: {only_en:?}");
        assert!(!ru.is_empty());
    }

    #[test]
    fn each_file_has_same_keys_in_both_languages() {
        for (ru, en) in RU_FTL.iter().zip(EN_FTL.iter()) {
            assert_eq!(keys(&[*ru]), keys(&[*en]));
        }
    }

    #[test]
    fn formatting_with_args() {
        for lang in [Lang::Ru, Lang::En] {
            let i18n = I18n::new(lang);
            let text = i18n.tr_with("typing-error-other", [("message", "boom".into())]);
            assert_eq!(text, "boom");
        }
    }

    #[test]
    fn status_labels_are_filled() {
        for lang in [Lang::Ru, Lang::En] {
            let labels = I18n::new(lang).status_labels();
            for text in [&labels.open_window, &labels.open_settings, &labels.stop, &labels.quit] {
                assert!(!text.is_empty() && !text.starts_with("status-"), "{text}");
            }
        }
    }

    #[test]
    fn russian_localizer_matches_old_wording() {
        let fluent = FluentLocalizer(I18n::new(Lang::Ru));
        let old = RussianReasons;
        for reason in [
            StopReason::UserKey,
            StopReason::UserModifier,
            StopReason::MouseClick,
            StopReason::FocusLost,
            StopReason::StopRequested,
        ] {
            assert_eq!(fluent.stop_reason(reason), old.stop_reason(reason));
        }
        for error in [
            TypingError::AlreadyTyping,
            TypingError::PermissionDenied,
            TypingError::ClientNotFrontmost,
            TypingError::KeyboardModeFailed,
            TypingError::EventCreationFailed,
            TypingError::TargetElevated,
            TypingError::Unsupported,
            TypingError::Other("что-то".to_owned()),
        ] {
            assert_eq!(fluent.typing_error(&error), old.typing_error(&error));
        }
    }

    #[test]
    fn english_localizer_has_no_missing_keys() {
        let fluent = FluentLocalizer(I18n::new(Lang::En));
        assert_eq!(fluent.stop_reason(StopReason::MouseClick), "mouse click");
        assert_eq!(
            fluent.typing_error(&TypingError::Unsupported),
            "Typing is not supported on this OS"
        );
    }

    #[test]
    fn language_selection() {
        assert_eq!(Lang::select(None, Some("ru-RU")), Lang::Ru);
        assert_eq!(Lang::select(None, Some("RU")), Lang::Ru);
        assert_eq!(Lang::select(None, Some("en-US")), Lang::En);
        assert_eq!(Lang::select(None, Some("de-DE")), Lang::En);
        assert_eq!(Lang::select(None, None), Lang::En);
        assert_eq!(Lang::select(Some("en"), Some("ru-RU")), Lang::En);
        assert_eq!(Lang::select(Some("ru"), Some("en-US")), Lang::Ru);
        assert_eq!(Lang::select(Some("fr"), Some("ru-RU")), Lang::Ru);
    }

    #[test]
    fn russian_plurals() {
        let i18n = I18n::new(Lang::Ru);
        assert_eq!(i18n.chars_count(1), "1 символ");
        assert_eq!(i18n.chars_count(2), "2 символа");
        assert_eq!(i18n.chars_count(5), "5 символов");
        assert_eq!(i18n.chars_count(11), "11 символов");
        assert_eq!(i18n.chars_count(21), "21 символ");
        assert_eq!(i18n.chars_count(15230), "15\u{a0}230 символов");
    }

    #[test]
    fn english_plurals() {
        let i18n = I18n::new(Lang::En);
        assert_eq!(i18n.chars_count(1), "1 character");
        assert_eq!(i18n.chars_count(2), "2 characters");
        assert_eq!(i18n.chars_count(15230), "15,230 characters");
    }

    #[test]
    fn storage_issues_are_localized() {
        let ru = I18n::new(Lang::Ru);
        let en = I18n::new(Lang::En);
        let write = StorageIssue::Write {
            file: "chats.json".into(),
            message: "disk full".into(),
        };
        assert_eq!(ru.storage_issue(&write), "Не удалось сохранить «chats.json». disk full");
        assert_eq!(en.storage_issue(&write), "Could not save “chats.json”. disk full");
        let recovered = StorageIssue::parse("Повреждённый файл сохранён как «chats.json.broken».");
        assert_eq!(
            ru.storage_issue(&recovered),
            "Повреждённый файл сохранён как «chats.json.broken»."
        );
        assert!(en.storage_issue(&recovered).contains("chats.json.broken"));
        assert_eq!(en.storage_issue(&StorageIssue::Other("x".into())), "x");
    }

    #[test]
    fn missing_key_returns_id() {
        assert_eq!(I18n::new(Lang::En).tr("no-such-key"), "no-such-key");
    }
}
