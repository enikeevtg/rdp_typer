//! Локализация на Fluent: выбор языка, сообщения с аргументами, числа по языку.

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};
use unic_langid::LanguageIdentifier;

const RU_FTL: &str = include_str!("../i18n/ru/main.ftl");
const EN_FTL: &str = include_str!("../i18n/en/main.ftl");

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

/// Набор сообщений одного языка.
pub struct I18n {
    lang: Lang,
    bundle: FluentBundle<FluentResource>,
}

impl I18n {
    pub fn new(lang: Lang) -> Self {
        let source = match lang {
            Lang::Ru => RU_FTL,
            Lang::En => EN_FTL,
        };
        let resource = FluentResource::try_new(source.to_owned()).expect("ошибка в .ftl");
        let id: LanguageIdentifier = lang.tag().parse().expect("код языка");
        let mut bundle = FluentBundle::new_concurrent(vec![id]);
        // Без символов изоляции направления: в тексте они не нужны.
        bundle.set_use_isolating(false);
        bundle.add_resource(resource).expect("повтор ключей в .ftl");
        Self { lang, bundle }
    }

    /// Сообщение без аргументов.
    pub fn tr(&self, id: &str) -> String {
        self.tr_args(id, None)
    }

    /// Сообщение с аргументами. Нет ключа — возвращается сам ключ.
    pub fn tr_args(&self, id: &str, args: Option<&FluentArgs>) -> String {
        let Some(pattern) = self.bundle.get_message(id).and_then(|m| m.value()) else {
            return id.to_owned();
        };
        let mut errors = Vec::new();
        self.bundle.format_pattern(pattern, args, &mut errors).into_owned()
    }

    /// «15 230 символов» / «15,230 characters»: число для склонения и текст числа по языку.
    pub fn chars_count(&self, count: u64) -> String {
        let mut args = FluentArgs::new();
        args.set("count", FluentValue::from(count));
        args.set("formatted", format_number(self.lang, count));
        self.tr_args("chars-count", Some(&args))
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
    use super::*;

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
    fn missing_key_returns_id() {
        assert_eq!(I18n::new(Lang::En).tr("no-such-key"), "no-such-key");
    }
}
