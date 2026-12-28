//! Ключ шифрования в Связке ключей и подтверждение доступа (агент C).
//! Служба `local.rdptyper.credentials` и аккаунт — те же, что у 0.1.0
//! (`CredentialKeychain`, `MacCredentialAuthentication` в `CredentialSecurity.swift`).

use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

use block2::RcBlock;
use core_foundation::base::{CFType, CFTypeRef, TCFType};
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2_foundation::{NSError, NSString};
use objc2_local_authentication::{LAContext, LAError, LAPolicy};
use security_framework::item::{ItemClass, ItemSearchOptions, SearchResult};
use security_framework::passwords::set_generic_password;
use security_framework::random::SecRandom;
use typer_platform::{AuthError, AuthOutcome, Callback, SecretKeyError, SecretKeyStore, UserAuth};

/// Служба элемента Связки ключей (как у 0.1.0).
pub const KEYCHAIN_SERVICE: &str = "local.rdptyper.credentials";

// Коды OSStatus, которые нужно различать.
const ERR_SEC_ITEM_NOT_FOUND: i32 = -25300;
const ERR_SEC_DUPLICATE_ITEM: i32 = -25299;
const ERR_SEC_AUTH_FAILED: i32 = -25293;
const ERR_SEC_INTERACTION_NOT_ALLOWED: i32 = -25308;
const ERR_SEC_USER_CANCELED: i32 = -128;
const ERR_SEC_NO_ACCESS_FOR_ITEM: i32 = -25243;

/// Аккаунт элемента: путь каталога данных как у Swift
/// `directory.standardizedFileURL.resolvingSymlinksInPath().path`.
///
/// Отличия от `canonicalize`: несуществующий хвост пути не ошибка; префикс
/// `/private` снимается у `/private/var`, `/private/tmp`, `/private/etc`
/// (так делает Foundation); завершающий `/` не попадает в результат.
/// Расхождение возможно лишь в экзотике (например, симлинк на несуществующий
/// путь, регистр на регистронезависимых томах): у стандартного каталога
/// `~/Library/Application Support/RDP Typer` их нет.
pub fn account_for_directory(directory: &Path) -> String {
    let absolute = if directory.is_absolute() {
        directory.to_path_buf()
    } else {
        std::env::current_dir().map_or_else(|_| directory.to_path_buf(), |cwd| cwd.join(directory))
    };
    let resolved = resolve_path(&normalize_lexically(&absolute));
    strip_private_prefix(&resolved).to_string_lossy().into_owned()
}

/// Убирает `.`, `..` и повторные разделители без обращения к диску.
fn normalize_lexically(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                // Выше корня не поднимаемся.
                if result.parent().is_some() {
                    result.pop();
                }
            }
            other => result.push(other.as_os_str()),
        }
    }
    result
}

/// Раскрывает симлинки у самого длинного существующего префикса.
fn resolve_path(path: &Path) -> PathBuf {
    let mut existing = path;
    let mut tail = Vec::new();
    loop {
        if let Ok(real) = std::fs::canonicalize(existing) {
            let mut result = real;
            result.extend(tail.iter().rev());
            return result;
        }
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                tail.push(name.to_owned());
                existing = parent;
            }
            _ => return path.to_path_buf(),
        }
    }
}

fn strip_private_prefix(path: &Path) -> PathBuf {
    if let Ok(rest) = path.strip_prefix("/private") {
        let first = rest.components().next();
        if let Some(Component::Normal(name)) = first
            && ["var", "tmp", "etc"].iter().any(|n| name == *n)
        {
            return Path::new("/").join(rest);
        }
    }
    path.to_path_buf()
}

/// Отображение `OSStatus` на ошибку хранилища.
fn map_status(status: i32) -> SecretKeyError {
    match status {
        ERR_SEC_ITEM_NOT_FOUND => SecretKeyError::NotFound,
        ERR_SEC_AUTH_FAILED | ERR_SEC_INTERACTION_NOT_ALLOWED | ERR_SEC_USER_CANCELED | ERR_SEC_NO_ACCESS_FOR_ITEM => {
            SecretKeyError::Denied
        }
        other => SecretKeyError::Failed(format!("OSStatus {other}")),
    }
}

fn key_from_bytes(bytes: &[u8]) -> Result<[u8; 32], SecretKeyError> {
    <[u8; 32]>::try_from(bytes).map_err(|_| SecretKeyError::Corrupted)
}

/// Общий ключ шифрования в связке входа.
#[derive(Debug)]
pub struct KeychainSecretKeys {
    service: String,
    account: String,
}

impl KeychainSecretKeys {
    /// Каталог данных по умолчанию (`~/Library/Application Support/RDP Typer`).
    pub fn new() -> Self {
        Self::for_directory(&typer_store::paths::default_directory())
    }

    pub fn for_directory(directory: &Path) -> Self {
        Self::with_service(KEYCHAIN_SERVICE, account_for_directory(directory))
    }

    /// Своя служба и аккаунт (для тестов; не трогает рабочий элемент).
    pub fn with_service(service: impl Into<String>, account: impl Into<String>) -> Self {
        Self {
            service: service.into(),
            account: account.into(),
        }
    }

    fn lookup(&self) -> Result<[u8; 32], SecretKeyError> {
        // Без интерактива: диалог доступа к ключу не показываем (как в Swift).
        // SAFETY: LAContext создаётся и настраивается на этом потоке; указатель
        // действителен, `wrap_under_get_rule` берёт собственную ссылку.
        let context = unsafe {
            let context = LAContext::new();
            context.setInteractionNotAllowed(true);
            CFType::wrap_under_get_rule(Retained::as_ptr(&context) as CFTypeRef)
        };
        let results = ItemSearchOptions::new()
            .class(ItemClass::generic_password())
            .service(&self.service)
            .account(&self.account)
            .load_data(true)
            .local_authentication_context(Some(context))
            .search()
            .map_err(|e| map_status(e.code()))?;
        match results.into_iter().next() {
            Some(SearchResult::Data(data)) => key_from_bytes(&data),
            _ => Err(SecretKeyError::Corrupted),
        }
    }
}

impl Default for KeychainSecretKeys {
    fn default() -> Self {
        Self::new()
    }
}

impl SecretKeyStore for KeychainSecretKeys {
    fn key(&self, create: bool) -> Result<[u8; 32], SecretKeyError> {
        match self.lookup() {
            Err(SecretKeyError::NotFound) if create => {}
            other => return other,
        }
        let mut key = [0u8; 32];
        SecRandom::default()
            .copy_bytes(&mut key)
            .map_err(|e| SecretKeyError::Failed(e.to_string()))?;
        match set_generic_password(&self.service, &self.account, &key) {
            Ok(()) => Ok(key),
            // Параллельный запуск уже создал ключ — читаем его.
            Err(e) if e.code() == ERR_SEC_DUPLICATE_ITEM => self.lookup(),
            Err(e) => Err(map_status(e.code())),
        }
    }
}

/// Отображение кода `LAError` на исход.
fn map_auth_code(code: isize) -> Result<AuthOutcome, AuthError> {
    if [LAError::UserCancel, LAError::SystemCancel, LAError::AppCancel]
        .iter()
        .any(|c| c.0 == code)
    {
        Ok(AuthOutcome::Cancelled)
    } else if code == LAError::PasscodeNotSet.0 {
        Err(AuthError::Unavailable)
    } else {
        Err(AuthError::Failed(format!("LAError {code}")))
    }
}

/// Контекст LocalAuthentication; сам потокобезопасен (документация Apple).
struct SharedContext(Retained<LAContext>);
// SAFETY: LAContext можно использовать с любого потока.
unsafe impl Send for SharedContext {}

/// `LocalAuthentication`: Touch ID или пароль.
#[derive(Default)]
pub struct MacUserAuth {
    context: Arc<Mutex<Option<SharedContext>>>,
}

impl std::fmt::Debug for MacUserAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MacUserAuth").finish_non_exhaustive()
    }
}

impl MacUserAuth {
    pub fn new() -> Self {
        Self::default()
    }
}

impl UserAuth for MacUserAuth {
    fn authenticate(&self, reason: &str, done: Callback<Result<AuthOutcome, AuthError>>) {
        // SAFETY: создание контекста без требований к потоку.
        let context = unsafe { LAContext::new() };
        *self.context.lock().unwrap() = Some(SharedContext(context.clone()));
        let slot = Arc::clone(&self.context);
        let done = Mutex::new(Some(done));
        let reply = RcBlock::new(move |ok: Bool, error: *mut NSError| {
            let result = if ok.as_bool() {
                Ok(AuthOutcome::Granted)
            } else {
                // SAFETY: при ошибке система передаёт действительный NSError.
                match unsafe { error.as_ref() } {
                    Some(error) => map_auth_code(error.code()),
                    None => Err(AuthError::Failed("нет описания ошибки".into())),
                }
            };
            // Сбрасываем запомненный контекст, если он всё ещё наш.
            slot.lock().unwrap().take();
            if let Some(done) = done.lock().unwrap().take() {
                done(result);
            }
        });
        let reason = NSString::from_str(reason);
        // SAFETY: блок `Send`, строка и контекст живы на время вызова.
        unsafe {
            context.evaluatePolicy_localizedReason_reply(LAPolicy::DeviceOwnerAuthentication, &reason, &reply);
        }
    }

    fn cancel(&self) {
        if let Some(context) = self.context.lock().unwrap().take() {
            // SAFETY: invalidate безопасен с любого потока; reply получит AppCancel.
            unsafe { context.0.invalidate() };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_drops_trailing_slash_and_dots() {
        assert_eq!(
            account_for_directory(Path::new("/nonexistent-rdp/a/./b/../c/")),
            "/nonexistent-rdp/a/c"
        );
    }

    #[test]
    fn account_strips_private_for_var_tmp_etc() {
        assert_eq!(
            strip_private_prefix(Path::new("/private/var/x")),
            PathBuf::from("/var/x")
        );
        assert_eq!(strip_private_prefix(Path::new("/private/tmp")), PathBuf::from("/tmp"));
        assert_eq!(
            strip_private_prefix(Path::new("/private/other")),
            PathBuf::from("/private/other")
        );
        assert_eq!(strip_private_prefix(Path::new("/privatex")), PathBuf::from("/privatex"));
    }

    #[test]
    fn account_resolves_symlinked_tmp() {
        // /tmp — симлинк на /private/tmp; Foundation вернул бы /tmp/...
        assert_eq!(
            account_for_directory(Path::new("/tmp/rdp-typer-none/x")),
            "/tmp/rdp-typer-none/x"
        );
    }

    #[test]
    fn status_mapping() {
        assert_eq!(map_status(-25300), SecretKeyError::NotFound);
        assert_eq!(map_status(-25293), SecretKeyError::Denied);
        assert_eq!(map_status(-25308), SecretKeyError::Denied);
        assert_eq!(map_status(-1), SecretKeyError::Failed("OSStatus -1".into()));
    }

    #[test]
    fn key_length_check() {
        assert_eq!(key_from_bytes(&[7; 32]), Ok([7; 32]));
        assert_eq!(key_from_bytes(&[7; 31]), Err(SecretKeyError::Corrupted));
    }

    #[test]
    fn auth_code_mapping() {
        assert_eq!(map_auth_code(-2), Ok(AuthOutcome::Cancelled));
        assert_eq!(map_auth_code(-4), Ok(AuthOutcome::Cancelled));
        assert_eq!(map_auth_code(-9), Ok(AuthOutcome::Cancelled));
        assert_eq!(map_auth_code(-5), Err(AuthError::Unavailable));
        assert!(matches!(map_auth_code(-1), Err(AuthError::Failed(_))));
    }

    /// Трогает реальную Связку ключей: только вручную, службы с тестовым именем.
    #[test]
    #[ignore = "обращается к Связке ключей"]
    fn keychain_roundtrip_with_test_service() {
        let store = KeychainSecretKeys::with_service("local.rdptyper.credentials.test", "agent-c-test");
        assert_eq!(store.key(false), Err(SecretKeyError::NotFound));
        let created = store.key(true).unwrap();
        assert_eq!(store.key(false).unwrap(), created);
        let _ =
            security_framework::passwords::delete_generic_password("local.rdptyper.credentials.test", "agent-c-test");
    }
}
