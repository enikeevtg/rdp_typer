//! Тексты для перечислений модели: ошибки, причины блокировки, проблемы
//! запуска, состояние окна. В модели текстов нет, перевод — здесь.

use typer_core::CredentialValidationError;
use typer_model::{BlockReason, CredentialError, Localizer as _, ModelError, StartupIssue, WindowStatus};
use typer_platform::{LaunchError, WindowLookupError};

use crate::i18n::{FluentLocalizer, I18n};

pub fn block_reason(i18n: &I18n, reason: BlockReason) -> String {
    i18n.tr(match reason {
        BlockReason::ChatRemoved => "chat-block-chat-removed",
        BlockReason::Typing => "chat-block-typing",
        BlockReason::ShowingSessionWindow => "chat-block-showing-session-window",
        BlockReason::PendingConfirmation => "chat-block-pending-confirmation",
        BlockReason::NoAccessibility => "chat-block-no-accessibility",
        BlockReason::SessionClosed => "chat-block-session-closed",
    })
}

pub fn window_status(i18n: &I18n, status: WindowStatus) -> String {
    i18n.tr(match status {
        WindowStatus::Connecting => "chat-status-connecting",
        WindowStatus::Closed => "chat-status-closed",
        WindowStatus::NeedsVisit => "chat-status-needs-visit",
        WindowStatus::Open => "chat-status-open",
    })
}

fn launch_error(i18n: &I18n, error: &LaunchError) -> String {
    match error {
        LaunchError::Unsupported => i18n.tr("chat-launch-unsupported"),
        LaunchError::ClientNotInstalled { client_id } => i18n.tr_with(
            "chat-launch-client-not-installed",
            [("client", client_id.as_str().into())],
        ),
        LaunchError::DevicesUnavailable => i18n.tr("chat-launch-devices-unavailable"),
        LaunchError::DeviceNotFound(name) => {
            i18n.tr_with("chat-launch-device-not-found", [("name", name.as_str().into())])
        }
        LaunchError::AmbiguousDevice(name) => {
            i18n.tr_with("chat-launch-device-ambiguous", [("name", name.as_str().into())])
        }
        LaunchError::Failed(message) => i18n.tr_with("chat-launch-failed", [("message", message.as_str().into())]),
    }
}

fn window_error(i18n: &I18n, error: &WindowLookupError, title: &str) -> String {
    let id = match error {
        WindowLookupError::Ambiguous => "chat-error-window-ambiguous",
        WindowLookupError::Unavailable => "chat-error-window-unavailable",
        WindowLookupError::FocusFailed => return i18n.tr("chat-error-window-focus-failed"),
    };
    i18n.tr_with(id, [("title", title.into())])
}

/// Первая буква строчная: «Нет разрешения…» → «нет разрешения…» (как в Swift).
fn lowercase_first(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map_or_else(String::new, |first| first.to_lowercase().chain(chars).collect())
}

/// Текст ошибки в полосе над историей.
pub fn model_error(i18n: &I18n, error: &ModelError) -> String {
    let with_title = |id: &str, title: &str| i18n.tr_with(id, [("title", title.into())]);
    match error {
        ModelError::SessionChanged => i18n.tr("chat-error-session-changed"),
        ModelError::SessionOrCredentialsChanged => i18n.tr("chat-error-session-or-credentials-changed"),
        ModelError::NotRdpFile => i18n.tr("chat-error-not-rdp-file"),
        ModelError::NotSent(reason) => i18n.tr_with(
            "chat-error-not-sent",
            [("reason", lowercase_first(&block_reason(i18n, *reason)).into())],
        ),
        ModelError::ClientNotConfigured => i18n.tr("chat-error-client-not-configured"),
        ModelError::SavedDeviceNeedsAccessibility => i18n.tr("chat-error-saved-device-needs-accessibility"),
        ModelError::DeviceNameMissing => i18n.tr("chat-error-device-name-missing"),
        ModelError::ConnectionFileMissing { title } => with_title("chat-error-connection-file-missing", title),
        ModelError::ConnectionFailed { title, error } => i18n.tr_with(
            "chat-error-connection-failed",
            [
                ("title", title.as_str().into()),
                ("reason", launch_error(i18n, error).into()),
            ],
        ),
        ModelError::WindowNotAppeared { title } => with_title("chat-error-window-not-appeared", title),
        ModelError::Window { error, title } => window_error(i18n, error, title),
        ModelError::NoFrontApplication => i18n.tr("chat-error-no-front-application"),
        ModelError::NoTargetWindow => i18n.tr("chat-error-no-target-window"),
        ModelError::TypingFailed(error) => i18n.tr_with(
            "chat-error-typing-failed",
            [("reason", FluentLocalizer(i18n.clone()).typing_error(error).into())],
        ),
        ModelError::ResumeStale => i18n.tr("chat-error-resume-stale"),
        ModelError::Credential(error) => credential_error(i18n, error),
        ModelError::HistoryDeletedCredentialsKept(error) => i18n.tr_with(
            "chat-error-history-deleted-credentials-kept",
            [("reason", credential_error(i18n, error).into())],
        ),
        ModelError::CredentialInputStopped(reason) => i18n.tr_with(
            "chat-error-credential-input-stopped",
            [("reason", FluentLocalizer(i18n.clone()).stop_reason(*reason).into())],
        ),
    }
}

/// Текст ошибки учётных данных (и в полосе, и рядом с полями редактора).
pub fn credential_error(i18n: &I18n, error: &CredentialError) -> String {
    let named = |id: &str, name: &str| i18n.tr_with(id, [("name", name.into())]);
    match error {
        CredentialError::Unavailable => i18n.tr("credential-error-unavailable"),
        CredentialError::Locked => i18n.tr("credential-error-locked"),
        CredentialError::EditorInUse => i18n.tr("credential-error-editor-in-use"),
        CredentialError::Validation(error) => match error {
            CredentialValidationError::MissingName => i18n.tr("credential-error-missing-name"),
            CredentialValidationError::DuplicateName => i18n.tr("credential-error-duplicate-name"),
            CredentialValidationError::MissingPassword(name) => named("credential-error-missing-password", name),
            CredentialValidationError::MissingLogin(name) => named("credential-error-missing-login", name),
            CredentialValidationError::ControlCharacter(name) => named("credential-error-control-character", name),
        },
        CredentialError::Key(_)
        | CredentialError::FileUnreadable(_)
        | CredentialError::Corrupted
        | CredentialError::Io(_) => i18n.tr("credential-error-storage"),
        CredentialError::Auth(error) => {
            let detail = match error {
                typer_platform::AuthError::Failed(message) => format!(": {message}"),
                _ => ".".to_owned(),
            };
            i18n.tr_with("credential-error-auth", [("detail", detail.into())])
        }
    }
}

/// Текст проблемы запуска.
pub fn startup_issue(i18n: &I18n, issue: &StartupIssue) -> String {
    match issue {
        StartupIssue::MigrationFailed { backup_dir, message } => i18n.tr_with(
            "chat-startup-migration-failed",
            [
                ("message", message.as_str().into()),
                ("dir", backup_dir.display().to_string().into()),
            ],
        ),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use typer_platform::TypingError;

    use super::*;
    use crate::i18n::Lang;

    const BLOCKS: [BlockReason; 6] = [
        BlockReason::ChatRemoved,
        BlockReason::Typing,
        BlockReason::ShowingSessionWindow,
        BlockReason::PendingConfirmation,
        BlockReason::NoAccessibility,
        BlockReason::SessionClosed,
    ];

    fn errors() -> Vec<ModelError> {
        let title = || "Сервер".to_owned();
        let mut all = vec![
            ModelError::SessionChanged,
            ModelError::SessionOrCredentialsChanged,
            ModelError::NotRdpFile,
            ModelError::ClientNotConfigured,
            ModelError::SavedDeviceNeedsAccessibility,
            ModelError::DeviceNameMissing,
            ModelError::ConnectionFileMissing { title: title() },
            ModelError::WindowNotAppeared { title: title() },
            ModelError::NoFrontApplication,
            ModelError::NoTargetWindow,
            ModelError::TypingFailed(TypingError::Unsupported),
            ModelError::ResumeStale,
            ModelError::CredentialInputStopped(typer_platform::StopReason::FocusLost),
            ModelError::HistoryDeletedCredentialsKept(CredentialError::Corrupted),
        ];
        all.extend(
            [
                CredentialError::Unavailable,
                CredentialError::Locked,
                CredentialError::EditorInUse,
                CredentialError::Corrupted,
                CredentialError::Auth(typer_platform::AuthError::Failed("x".into())),
                CredentialError::Validation(CredentialValidationError::MissingName),
                CredentialError::Validation(CredentialValidationError::DuplicateName),
                CredentialError::Validation(CredentialValidationError::MissingPassword("n".into())),
                CredentialError::Validation(CredentialValidationError::MissingLogin("n".into())),
                CredentialError::Validation(CredentialValidationError::ControlCharacter("n".into())),
            ]
            .map(ModelError::Credential),
        );
        all.extend(BLOCKS.map(ModelError::NotSent));
        all.extend(
            [
                WindowLookupError::Unavailable,
                WindowLookupError::Ambiguous,
                WindowLookupError::FocusFailed,
            ]
            .map(|error| ModelError::Window { error, title: title() }),
        );
        all.extend(
            [
                LaunchError::Unsupported,
                LaunchError::ClientNotInstalled { client_id: "x".into() },
                LaunchError::DevicesUnavailable,
                LaunchError::DeviceNotFound("d".into()),
                LaunchError::AmbiguousDevice("d".into()),
                LaunchError::Failed("f".into()),
            ]
            .map(|error| ModelError::ConnectionFailed { title: title(), error }),
        );
        all
    }

    /// Ни один текст не равен ключу (ключ без перевода возвращается как есть).
    #[test]
    fn every_variant_is_localized_in_both_languages() {
        for lang in [Lang::Ru, Lang::En] {
            let i18n = I18n::new(lang);
            for error in errors() {
                let text = model_error(&i18n, &error);
                assert!(!text.is_empty() && !text.starts_with("chat-"), "{error:?}: {text}");
            }
            for reason in BLOCKS {
                let text = block_reason(&i18n, reason);
                assert!(!text.starts_with("chat-"), "{reason:?}: {text}");
            }
            for status in [
                WindowStatus::Connecting,
                WindowStatus::Closed,
                WindowStatus::NeedsVisit,
                WindowStatus::Open,
            ] {
                assert!(!window_status(&i18n, status).starts_with("chat-"));
            }
            let issue = StartupIssue::MigrationFailed {
                backup_dir: PathBuf::from("/tmp/b"),
                message: "boom".into(),
            };
            let text = startup_issue(&i18n, &issue);
            assert!(text.contains("boom") && text.contains("/tmp/b"), "{text}");
        }
    }

    #[test]
    fn not_sent_lowercases_reason_like_swift() {
        let text = model_error(&I18n::new(Lang::Ru), &ModelError::NotSent(BlockReason::NoAccessibility));
        assert_eq!(text, "Не отправлено: нет разрешения «Универсальный доступ»");
    }
}
