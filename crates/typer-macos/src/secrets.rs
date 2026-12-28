//! Ключ шифрования в Связке ключей и подтверждение доступа (агент C).
//! Служба `local.rdptyper.credentials` и аккаунт — те же, что у 0.1.0
//! (`CredentialKeychain.swift`, `MacCredentialAuthentication`).

use typer_platform::{AuthError, AuthOutcome, Callback, SecretKeyError, SecretKeyStore, UserAuth};

#[derive(Debug, Default)]
pub struct KeychainSecretKeys {}

impl KeychainSecretKeys {
    pub fn new() -> Self {
        Self {}
    }
}

impl SecretKeyStore for KeychainSecretKeys {
    fn key(&self, _create: bool) -> Result<[u8; 32], SecretKeyError> {
        Err(SecretKeyError::Unsupported)
    }
}

/// `LocalAuthentication`: Touch ID или пароль.
#[derive(Debug, Default)]
pub struct MacUserAuth {}

impl MacUserAuth {
    pub fn new() -> Self {
        Self {}
    }
}

impl UserAuth for MacUserAuth {
    fn authenticate(&self, _reason: &str, done: Callback<Result<AuthOutcome, AuthError>>) {
        done(Err(AuthError::Unsupported));
    }
    fn cancel(&self) {}
}
