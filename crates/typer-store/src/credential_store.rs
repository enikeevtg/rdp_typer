//! Зашифрованные учётные данные.
//!
//! Файл `credentials.json` не менялся с 0.1.0 и читается обеими версиями:
//! `{"buckets": [{"session": {"clientBundleID", "title"}, "count", "ciphertext"}]}`.
//! Имя поля `clientBundleID` внутри файла осталось прежним, хотя в ядре
//! клиент называется `client_id`: формат шифрования привязан к файлу 0.1.0.
//!
//! Шифрование — AES-256-GCM как в CryptoKit: `ciphertext` — base64 от
//! `nonce (12) ‖ данные ‖ тег (16)`. Дополнительные данные: для каждого из
//! `[клиент, заголовок, count]` строка `"<длина в байтах UTF-8>:"` и сами байты.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::PathBuf;

use aes_gcm::aead::{Aead, OsRng, Payload};
use aes_gcm::{AeadCore, Aes256Gcm, KeyInit, Nonce};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use typer_core::{Credential, CredentialSession};

use crate::error::{KeyError, StoreError};
use crate::json_file::write_json;

const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;

/// Источник 256-битного ключа (на macOS — Связка ключей).
pub trait KeyProvider {
    /// `create` — ключа ещё может не быть и его нужно создать (файл пуст).
    fn key(&self, create: bool) -> Result<[u8; 32], KeyError>;
}

impl<F: Fn(bool) -> Result<[u8; 32], KeyError>> KeyProvider for F {
    fn key(&self, create: bool) -> Result<[u8; 32], KeyError> {
        self(create)
    }
}

#[derive(Serialize, Deserialize)]
struct IndexFile {
    buckets: Vec<BucketFile>,
}

#[derive(Serialize, Deserialize)]
struct BucketFile {
    session: SessionFile,
    count: usize,
    /// Base64, как `Data` в Swift.
    ciphertext: String,
}

/// Имена полей 0.1.0.
#[derive(Serialize, Deserialize)]
struct SessionFile {
    #[serde(rename = "clientBundleID")]
    client_bundle_id: String,
    title: String,
}

#[derive(Clone)]
struct Bucket {
    count: usize,
    ciphertext: Vec<u8>,
}

pub struct CredentialStore<K: KeyProvider> {
    path: PathBuf,
    key_provider: K,
    buckets: HashMap<CredentialSession, Bucket>,
    key: Option<[u8; 32]>,
    /// Ошибка чтения блокирует запись, чтобы восстановление файла было возможно.
    read_error: Option<String>,
}

impl<K: KeyProvider> CredentialStore<K> {
    pub fn open(path: PathBuf, key_provider: K) -> Self {
        let (buckets, read_error) = match load_index(&path) {
            Ok(buckets) => (buckets, None),
            Err(message) => (HashMap::new(), Some(message)),
        };
        Self {
            path,
            key_provider,
            buckets,
            key: None,
            read_error,
        }
    }

    pub fn sessions(&self) -> HashSet<CredentialSession> {
        self.buckets.keys().cloned().collect()
    }

    pub fn count(&self, session: &CredentialSession) -> usize {
        self.buckets.get(session).map_or(0, |b| b.count)
    }

    /// Получает ключ (создаёт, если файл пуст); ошибки чтения и ключа — наружу.
    pub fn unlock(&mut self) -> Result<(), StoreError> {
        self.check_readable()?;
        self.encryption_key().map(|_| ())
    }

    /// Забывает ключ в памяти.
    pub fn lock(&mut self) {
        self.key = None;
    }

    pub fn records(&mut self, session: &CredentialSession) -> Result<Vec<Credential>, StoreError> {
        self.check_readable()?;
        let Some(bucket) = self.buckets.get(session).cloned() else {
            return Ok(Vec::new());
        };
        let key = self.encryption_key()?;
        if bucket.ciphertext.len() < NONCE_LEN + TAG_LEN {
            return Err(StoreError::Crypto);
        }
        let (nonce, sealed) = bucket.ciphertext.split_at(NONCE_LEN);
        let payload = Aes256Gcm::new(&key.into())
            .decrypt(
                Nonce::from_slice(nonce),
                Payload {
                    msg: sealed,
                    aad: &associated_data(session, bucket.count),
                },
            )
            .map_err(|_| StoreError::Crypto)?;
        let records: Vec<Credential> = serde_json::from_slice(&payload).map_err(|source| StoreError::Json {
            path: self.path.clone(),
            source,
        })?;
        if records.len() != bucket.count {
            return Err(StoreError::InvalidIndex);
        }
        Ok(Credential::validated(&records)?)
    }

    /// Заменяет записи сессии; пустой список удаляет сессию. Возвращает
    /// записи после проверки (имена обрезаны).
    pub fn replace(
        &mut self,
        records: &[Credential],
        session: &CredentialSession,
    ) -> Result<Vec<Credential>, StoreError> {
        let records = Credential::validated(records)?;
        if records.is_empty() {
            self.remove(session)?;
            return Ok(records);
        }
        self.check_readable()?;
        let payload = crate::json_file::to_pretty_bytes(&serde_json::to_value(&records).expect("записи сериализуются"));
        let key = self.encryption_key()?;
        let cipher = Aes256Gcm::new(&key.into());
        let nonce = Aes256Gcm::generate_nonce(&mut OsRng);
        let sealed = cipher
            .encrypt(
                &nonce,
                Payload {
                    msg: &payload,
                    aad: &associated_data(session, records.len()),
                },
            )
            .map_err(|_| StoreError::Crypto)?;
        let mut ciphertext = nonce.to_vec();
        ciphertext.extend_from_slice(&sealed);
        let mut next = self.buckets.clone();
        next.insert(
            session.clone(),
            Bucket {
                count: records.len(),
                ciphertext,
            },
        );
        self.save(next)?;
        Ok(records)
    }

    pub fn remove(&mut self, session: &CredentialSession) -> Result<(), StoreError> {
        self.check_readable()?;
        let mut next = self.buckets.clone();
        if next.remove(session).is_none() {
            return Ok(());
        }
        self.save(next)
    }

    fn check_readable(&self) -> Result<(), StoreError> {
        self.read_error
            .clone()
            .map_or(Ok(()), |m| Err(StoreError::ReadBlocked(m)))
    }

    fn encryption_key(&mut self) -> Result<[u8; 32], StoreError> {
        if let Some(key) = self.key {
            return Ok(key);
        }
        let key = self
            .key_provider
            .key(self.buckets.is_empty())
            .map_err(StoreError::Key)?;
        self.key = Some(key);
        Ok(key)
    }

    fn save(&mut self, next: HashMap<CredentialSession, Bucket>) -> Result<(), StoreError> {
        let mut sessions: Vec<&CredentialSession> = next.keys().collect();
        sessions.sort();
        let buckets = sessions
            .into_iter()
            .map(|session| BucketFile {
                session: SessionFile {
                    client_bundle_id: session.client_id.clone(),
                    title: session.title.clone(),
                },
                count: next[session].count,
                ciphertext: STANDARD.encode(&next[session].ciphertext),
            })
            .collect();
        let value: Value = serde_json::to_value(IndexFile { buckets }).expect("индекс сериализуется");
        write_json(&self.path, &value).map_err(|source| StoreError::Io {
            path: self.path.clone(),
            source,
        })?;
        self.buckets = next;
        Ok(())
    }
}

/// Нет файла — пустой индекс. Любая другая ошибка блокирует запись.
fn load_index(path: &PathBuf) -> Result<HashMap<CredentialSession, Bucket>, String> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(HashMap::new()),
        Err(error) => return Err(error.to_string()),
    };
    let index: IndexFile = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let mut buckets = HashMap::new();
    for bucket in index.buckets {
        let session = CredentialSession::new(bucket.session.client_bundle_id, bucket.session.title);
        if bucket.count == 0 || buckets.contains_key(&session) {
            return Err(StoreError::InvalidIndex.to_string());
        }
        let ciphertext = STANDARD.decode(&bucket.ciphertext).map_err(|e| e.to_string())?;
        buckets.insert(
            session,
            Bucket {
                count: bucket.count,
                ciphertext,
            },
        );
    }
    Ok(buckets)
}

/// Для каждого значения: длина в байтах, двоеточие, байты.
fn associated_data(session: &CredentialSession, count: usize) -> Vec<u8> {
    let mut data = Vec::new();
    for value in [session.client_id.as_str(), session.title.as_str(), &count.to_string()] {
        data.extend_from_slice(format!("{}:", value.len()).as_bytes());
        data.extend_from_slice(value.as_bytes());
    }
    data
}
