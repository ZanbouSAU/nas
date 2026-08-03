//! AES-256-GCM authenticated block storage.
//!
//! A logical file `track.aif` is represented on disk as:
//!
//! ```text
//! track.aif.dir/
//! ├── .nas-file-v1.json
//! ├── track.aif.block1
//! └── track.aif.block2
//! ```
//!
//! The manifest is authenticated with a separately-derived HMAC key. Every block has a fresh
//! random 96-bit nonce and is independently authenticated, so HTTP ranges only decrypt the blocks
//! they overlap and an equal-length binary edit never reuses an AES-GCM nonce.

use std::{
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

use aes_gcm::{
    Aes256Gcm,
    aead::{AeadInOut, KeyInit, Nonce},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use tokio::{
    fs::{self, OpenOptions},
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    sync::OwnedSemaphorePermit,
};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    config::StorageMasterKey,
    error::{AppError, AppResult},
};

use super::{Storage, TempPathGuard, parent_path, replace_atomically, temp_path};

pub const CONTAINER_SUFFIX: &str = ".dir";
pub const MANIFEST_NAME: &str = ".nas-file-v1.json";
const FORMAT_VERSION: u32 = 1;
const FORMAT_NAME: &str = "NasServer-AES-256-GCM-blocks";
const BLOCK_MAGIC: &[u8; 8] = b"NASBLK\0\x01";
const NONCE_BYTES: usize = 12;
const TAG_BYTES: usize = 16;
const BLOCK_HEADER_BYTES: usize = BLOCK_MAGIC.len() + NONCE_BYTES;
const SALT_BYTES: usize = 32;
const KEY_BYTES: usize = 32;
const MANIFEST_LIMIT: u64 = 16 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestPayload {
    format: String,
    version: u32,
    file_id: Uuid,
    plain_size: u64,
    block_size: u64,
    block_name: String,
    salt_base64: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestEnvelope {
    manifest: ManifestPayload,
    mac_base64: String,
}

#[derive(Clone, Debug)]
pub struct EncryptedFile {
    pub container: PathBuf,
    pub logical_name: String,
    pub plain_size: u64,
    pub block_size: usize,
    payload: ManifestPayload,
}

impl EncryptedFile {
    pub fn block_count(&self) -> u64 {
        self.plain_size.div_ceil(self.block_size as u64)
    }

    pub fn block_path(&self, index: u64) -> PathBuf {
        self.container
            .join(format!("{}.block{}", self.logical_name, index + 1))
    }
}

impl Storage {
    pub async fn crypto_permit(&self) -> AppResult<OwnedSemaphorePermit> {
        self.crypto_slots
            .clone()
            .acquire_owned()
            .await
            .map_err(|error| AppError::Internal(error.into()))
    }

    pub fn encrypted_container_path(&self, logical_path: &Path) -> AppResult<PathBuf> {
        let parent = parent_path(logical_path)?;
        let name = logical_file_name(logical_path)?;
        Ok(parent.join(format!("{name}{CONTAINER_SUFFIX}")))
    }

    pub async fn load_encrypted_file(
        &self,
        user_id: Uuid,
        logical_path: &Path,
    ) -> AppResult<Option<EncryptedFile>> {
        let container = self.encrypted_container_path(logical_path)?;
        match fs::symlink_metadata(&container).await {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                return Ok(None);
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        }
        self.ensure_no_symlinks(&container, false).await?;
        self.load_encrypted_container(user_id, container).await
    }

    pub async fn load_encrypted_container(
        &self,
        user_id: Uuid,
        container: PathBuf,
    ) -> AppResult<Option<EncryptedFile>> {
        let manifest_path = container.join(MANIFEST_NAME);
        let bytes = match read_small_file(&manifest_path).await {
            Ok(bytes) => bytes,
            Err(AppError::Internal(error))
                if error
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|error| error.kind() == std::io::ErrorKind::NotFound) =>
            {
                return Ok(None);
            }
            Err(error) => return Err(error),
        };
        let payload = verify_manifest(&self.config.master_key, user_id, &bytes)?;
        validate_manifest_files(&container, &payload.block_name, &payload).await?;
        Ok(Some(encrypted_file(container, payload)?))
    }

    pub fn load_encrypted_file_sync(
        &self,
        user_id: Uuid,
        logical_path: &Path,
    ) -> AppResult<Option<EncryptedFile>> {
        let container = self.encrypted_container_path(logical_path)?;
        match std::fs::symlink_metadata(&container) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                return Ok(None);
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        }
        self.ensure_no_symlinks_sync(&container, false)?;
        self.load_encrypted_container_sync(user_id, container)
    }

    pub fn load_encrypted_container_sync(
        &self,
        user_id: Uuid,
        container: PathBuf,
    ) -> AppResult<Option<EncryptedFile>> {
        let bytes = match std::fs::read(container.join(MANIFEST_NAME)) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        if bytes.len() as u64 > MANIFEST_LIMIT {
            return Err(corrupt("加密文件清单过大"));
        }
        let payload = verify_manifest(&self.config.master_key, user_id, &bytes)?;
        validate_manifest_files_sync(&container, &payload.block_name, &payload)?;
        Ok(Some(encrypted_file(container, payload)?))
    }

    /// Streams plaintext directly into authenticated encrypted blocks. No plaintext staging file is
    /// ever written. The destination directory must not exist and is committed by the caller.
    pub async fn write_encrypted_stream_to_new_directory<R>(
        &self,
        user_id: Uuid,
        logical_name: &str,
        reader: &mut R,
        directory: &Path,
        max_bytes: u64,
    ) -> AppResult<u64>
    where
        R: AsyncRead + Unpin,
    {
        fs::create_dir(directory).await?;
        let payload_seed = new_manifest_seed(self.config.block_size, logical_name)?;
        let keys = derive_keys(&self.config.master_key, user_id, &payload_seed)?;
        let mut buffer = vec![0_u8; self.config.block_size];
        let mut total = 0_u64;
        let mut index = 0_u64;

        loop {
            let read = read_chunk(reader, &mut buffer).await?;
            if read == 0 {
                break;
            }
            total = total
                .checked_add(read as u64)
                .ok_or_else(|| AppError::PayloadTooLarge("文件过大".to_owned()))?;
            if total > max_bytes {
                return Err(AppError::PayloadTooLarge(
                    "文件超过允许的最大大小".to_owned(),
                ));
            }
            // Acquire the bounded crypto slot before duplicating a 4 MiB block. Under heavy
            // concurrency this keeps waiting requests from retaining an extra plaintext copy.
            let permit = self
                .crypto_slots
                .clone()
                .acquire_owned()
                .await
                .map_err(|error| AppError::Internal(error.into()))?;
            let plaintext = buffer[..read].to_vec();
            let payload = payload_seed.clone();
            let encryption_key = keys.encryption_key.clone();
            let block = tokio::task::spawn_blocking(move || {
                let _permit = permit;
                encrypt_block(encryption_key, user_id, &payload, index, plaintext)
            })
            .await
            .map_err(|error| AppError::Internal(error.into()))??;
            write_new_block(directory, logical_name, index, &block).await?;
            index += 1;
        }

        let mut payload = payload_seed;
        payload.plain_size = total;
        write_manifest(directory, &payload, keys.manifest_key.as_ref()).await?;
        sync_directory(directory).await?;
        Ok(total)
    }

    pub async fn read_encrypted_range(
        &self,
        user_id: Uuid,
        file: &EncryptedFile,
        offset: u64,
        length: usize,
    ) -> AppResult<Vec<u8>> {
        if offset > file.plain_size {
            return Err(AppError::BadRequest("读取偏移超过文件末尾".to_owned()));
        }
        let wanted = usize::try_from((file.plain_size - offset).min(length as u64))
            .map_err(|error| AppError::Internal(error.into()))?;
        let mut output = Vec::with_capacity(wanted);
        if wanted == 0 {
            return Ok(output);
        }
        let first = offset / file.block_size as u64;
        let end = offset + wanted as u64;
        let last = (end - 1) / file.block_size as u64;
        for index in first..=last {
            let block = self.decrypt_block(user_id, file, index).await?;
            let block_start = index * file.block_size as u64;
            let from = offset.saturating_sub(block_start) as usize;
            let to = usize::try_from((end - block_start).min(block.len() as u64))
                .map_err(|error| AppError::Internal(error.into()))?;
            output.extend_from_slice(&block[from..to]);
        }
        Ok(output)
    }

    pub async fn decrypt_block(
        &self,
        user_id: Uuid,
        file: &EncryptedFile,
        index: u64,
    ) -> AppResult<Vec<u8>> {
        if index >= file.block_count() {
            return Err(corrupt("加密块索引越界"));
        }
        let permit = self
            .crypto_slots
            .clone()
            .acquire_owned()
            .await
            .map_err(|error| AppError::Internal(error.into()))?;
        let encoded = fs::read(file.block_path(index)).await?;
        let payload = file.payload.clone();
        let expected = expected_block_plain_size(file, index)?;
        let keys = derive_keys(&self.config.master_key, user_id, &payload)?;
        let encryption_key = keys.encryption_key.clone();
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            decrypt_block_bytes(encryption_key, user_id, &payload, index, expected, encoded)
        })
        .await
        .map_err(|error| AppError::Internal(error.into()))?
    }

    pub async fn replace_encrypted_block(
        &self,
        user_id: Uuid,
        file: &EncryptedFile,
        index: u64,
        plaintext: Vec<u8>,
    ) -> AppResult<()> {
        let expected = expected_block_plain_size(file, index)?;
        if plaintext.len() != expected {
            return Err(AppError::Conflict("等长编辑不能改变加密块长度".to_owned()));
        }
        let keys = derive_keys(&self.config.master_key, user_id, &file.payload)?;
        let payload = file.payload.clone();
        let encryption_key = keys.encryption_key.clone();
        let encoded = self
            .run_crypto(move || encrypt_block(encryption_key, user_id, &payload, index, plaintext))
            .await?;
        let destination = file.block_path(index);
        let temporary = temp_path(&file.container, "block");
        let mut guard = TempPathGuard::new(temporary);
        let mut output = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(guard.path())
            .await?;
        output.write_all(&encoded).await?;
        output.flush().await?;
        output.sync_data().await?;
        replace_atomically(guard.path(), &destination).await?;
        guard.disarm();
        sync_directory(&file.container).await
    }

    pub fn write_encrypted_reader_to_new_directory_sync<R: Read>(
        &self,
        user_id: Uuid,
        logical_name: &str,
        reader: &mut R,
        directory: &Path,
        max_bytes: u64,
    ) -> AppResult<u64> {
        std::fs::create_dir(directory)?;
        let payload_seed = new_manifest_seed(self.config.block_size, logical_name)?;
        let keys = derive_keys(&self.config.master_key, user_id, &payload_seed)?;
        let mut buffer = vec![0_u8; self.config.block_size];
        let mut total = 0_u64;
        let mut index = 0_u64;
        loop {
            let read = read_chunk_sync(reader, &mut buffer)?;
            if read == 0 {
                break;
            }
            total = total
                .checked_add(read as u64)
                .ok_or_else(|| AppError::PayloadTooLarge("文件过大".to_owned()))?;
            if total > max_bytes {
                return Err(AppError::PayloadTooLarge(
                    "文件超过允许的最大大小".to_owned(),
                ));
            }
            let block = encrypt_block(
                keys.encryption_key.clone(),
                user_id,
                &payload_seed,
                index,
                buffer[..read].to_vec(),
            )?;
            let path = directory.join(format!("{logical_name}.block{}", index + 1));
            let mut output = std::fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(path)?;
            output.write_all(&block)?;
            output.sync_data()?;
            index += 1;
        }
        let mut payload = payload_seed;
        payload.plain_size = total;
        write_manifest_sync(directory, &payload, keys.manifest_key.as_ref())?;
        sync_directory_sync(directory)?;
        Ok(total)
    }

    pub fn decrypt_file_to_writer_sync<W: Write>(
        &self,
        user_id: Uuid,
        file: &EncryptedFile,
        writer: &mut W,
    ) -> AppResult<()> {
        let keys = derive_keys(&self.config.master_key, user_id, &file.payload)?;
        for index in 0..file.block_count() {
            let encoded = std::fs::read(file.block_path(index))?;
            let expected = expected_block_plain_size(file, index)?;
            let plaintext = decrypt_block_bytes(
                keys.encryption_key.clone(),
                user_id,
                &file.payload,
                index,
                expected,
                encoded,
            )?;
            writer.write_all(&plaintext)?;
        }
        Ok(())
    }

    pub fn encrypted_reader_sync(&self, user_id: Uuid, file: EncryptedFile) -> EncryptedSeekReader {
        EncryptedSeekReader {
            storage: self.clone(),
            user_id,
            file,
            position: 0,
            cached: None,
        }
    }

    fn decrypt_block_sync(
        &self,
        user_id: Uuid,
        file: &EncryptedFile,
        index: u64,
    ) -> AppResult<Vec<u8>> {
        let encoded = std::fs::read(file.block_path(index))?;
        let expected = expected_block_plain_size(file, index)?;
        let keys = derive_keys(&self.config.master_key, user_id, &file.payload)?;
        decrypt_block_bytes(
            keys.encryption_key.clone(),
            user_id,
            &file.payload,
            index,
            expected,
            encoded,
        )
    }

    async fn run_crypto<T, F>(&self, operation: F) -> AppResult<T>
    where
        T: Send + 'static,
        F: FnOnce() -> AppResult<T> + Send + 'static,
    {
        let permit = self
            .crypto_slots
            .clone()
            .acquire_owned()
            .await
            .map_err(|error| AppError::Internal(error.into()))?;
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            operation()
        })
        .await
        .map_err(|error| AppError::Internal(error.into()))?
    }
}

pub struct EncryptedSeekReader {
    storage: Storage,
    user_id: Uuid,
    file: EncryptedFile,
    position: u64,
    cached: Option<(u64, Vec<u8>)>,
}

impl Read for EncryptedSeekReader {
    fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
        if output.is_empty() || self.position >= self.file.plain_size {
            return Ok(0);
        }
        let mut written = 0;
        while written < output.len() && self.position < self.file.plain_size {
            let index = self.position / self.file.block_size as u64;
            if self.cached.as_ref().map(|(cached, _)| *cached) != Some(index) {
                let plaintext = self
                    .storage
                    .decrypt_block_sync(self.user_id, &self.file, index)
                    .map_err(|error| std::io::Error::other(error.to_string()))?;
                self.cached = Some((index, plaintext));
            }
            let (_, block) = self.cached.as_ref().expect("encrypted block cache");
            let block_offset = (self.position % self.file.block_size as u64) as usize;
            let available = block.len() - block_offset;
            let count = available.min(output.len() - written);
            output[written..written + count]
                .copy_from_slice(&block[block_offset..block_offset + count]);
            written += count;
            self.position += count as u64;
        }
        Ok(written)
    }
}

impl Seek for EncryptedSeekReader {
    fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
        let target = match position {
            SeekFrom::Start(position) => i128::from(position),
            SeekFrom::End(delta) => i128::from(self.file.plain_size) + i128::from(delta),
            SeekFrom::Current(delta) => i128::from(self.position) + i128::from(delta),
        };
        if !(0..=i128::from(self.file.plain_size)).contains(&target) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "encrypted seek outside file",
            ));
        }
        self.position = target as u64;
        Ok(self.position)
    }
}

struct DerivedKeys {
    encryption_key: Zeroizing<[u8; KEY_BYTES]>,
    manifest_key: Zeroizing<[u8; KEY_BYTES]>,
}

fn derive_keys(
    master_key: &StorageMasterKey,
    user_id: Uuid,
    payload: &ManifestPayload,
) -> AppResult<DerivedKeys> {
    let salt = STANDARD
        .decode(&payload.salt_base64)
        .map_err(|_| corrupt("加密文件清单 salt 无效"))?;
    if salt.len() != SALT_BYTES {
        return Err(corrupt("加密文件清单 salt 长度无效"));
    }
    let hkdf = Hkdf::<Sha256>::new(Some(&salt), master_key.as_bytes());
    let mut context = Vec::with_capacity(64);
    context.extend_from_slice(b"NasServer/storage/v1/");
    context.extend_from_slice(user_id.as_bytes());
    context.extend_from_slice(payload.file_id.as_bytes());

    let mut encryption_key = Zeroizing::new([0_u8; KEY_BYTES]);
    let mut encryption_info = context.clone();
    encryption_info.extend_from_slice(b"/encryption");
    hkdf.expand(&encryption_info, encryption_key.as_mut())
        .map_err(|_| AppError::Internal(anyhow::anyhow!("无法派生文件加密密钥")))?;

    let mut manifest_key = Zeroizing::new([0_u8; KEY_BYTES]);
    context.extend_from_slice(b"/manifest-authentication");
    hkdf.expand(&context, manifest_key.as_mut())
        .map_err(|_| AppError::Internal(anyhow::anyhow!("无法派生清单认证密钥")))?;
    Ok(DerivedKeys {
        encryption_key,
        manifest_key,
    })
}

fn encrypt_block(
    encryption_key: Zeroizing<[u8; KEY_BYTES]>,
    user_id: Uuid,
    payload: &ManifestPayload,
    index: u64,
    mut plaintext: Vec<u8>,
) -> AppResult<Vec<u8>> {
    let cipher = Aes256Gcm::new_from_slice(encryption_key.as_ref())
        .map_err(|_| AppError::Internal(anyhow::anyhow!("AES-256-GCM 密钥长度无效")))?;
    let mut nonce_bytes = [0_u8; NONCE_BYTES];
    getrandom::fill(&mut nonce_bytes)
        .map_err(|error| AppError::Internal(anyhow::anyhow!("生成 AES-GCM nonce 失败：{error}")))?;
    let aad = block_aad(user_id, payload, index, plaintext.len());
    let nonce: &Nonce<Aes256Gcm> = nonce_bytes
        .as_slice()
        .try_into()
        .map_err(|_| AppError::Internal(anyhow::anyhow!("AES-GCM nonce 长度无效")))?;
    cipher
        .encrypt_in_place(nonce, &aad, &mut plaintext)
        .map_err(|_| AppError::Internal(anyhow::anyhow!("AES-256-GCM 加密失败")))?;
    let mut encoded = Vec::with_capacity(BLOCK_HEADER_BYTES + plaintext.len());
    encoded.extend_from_slice(BLOCK_MAGIC);
    encoded.extend_from_slice(&nonce_bytes);
    encoded.extend_from_slice(&plaintext);
    Ok(encoded)
}

fn decrypt_block_bytes(
    encryption_key: Zeroizing<[u8; KEY_BYTES]>,
    user_id: Uuid,
    payload: &ManifestPayload,
    index: u64,
    expected_plain_size: usize,
    encoded: Vec<u8>,
) -> AppResult<Vec<u8>> {
    let expected_encoded = BLOCK_HEADER_BYTES
        .checked_add(expected_plain_size)
        .and_then(|size| size.checked_add(TAG_BYTES))
        .ok_or_else(|| corrupt("加密块长度溢出"))?;
    if encoded.len() != expected_encoded || !encoded.starts_with(BLOCK_MAGIC) {
        return Err(corrupt("加密块格式或长度无效"));
    }
    let nonce = &encoded[BLOCK_MAGIC.len()..BLOCK_HEADER_BYTES];
    let mut ciphertext = encoded[BLOCK_HEADER_BYTES..].to_vec();
    let aad = block_aad(user_id, payload, index, expected_plain_size);
    let cipher = Aes256Gcm::new_from_slice(encryption_key.as_ref())
        .map_err(|_| AppError::Internal(anyhow::anyhow!("AES-256-GCM 密钥长度无效")))?;
    let nonce: &Nonce<Aes256Gcm> = nonce
        .try_into()
        .map_err(|_| corrupt("加密块 nonce 长度无效"))?;
    cipher
        .decrypt_in_place(nonce, &aad, &mut ciphertext)
        .map_err(|_| corrupt("加密块认证失败，文件可能已损坏或密钥不匹配"))?;
    if ciphertext.len() != expected_plain_size {
        return Err(corrupt("解密块长度与清单不一致"));
    }
    Ok(ciphertext)
}

fn block_aad(user_id: Uuid, payload: &ManifestPayload, index: u64, plain_size: usize) -> Vec<u8> {
    let mut aad = Vec::with_capacity(80);
    aad.extend_from_slice(b"NasServer/AES-256-GCM/block/v1\0");
    aad.extend_from_slice(user_id.as_bytes());
    aad.extend_from_slice(payload.file_id.as_bytes());
    aad.extend_from_slice(&index.to_be_bytes());
    aad.extend_from_slice(&payload.block_size.to_be_bytes());
    aad.extend_from_slice(&(plain_size as u64).to_be_bytes());
    aad
}

fn new_manifest_seed(block_size: usize, logical_name: &str) -> AppResult<ManifestPayload> {
    if logical_name.is_empty()
        || logical_name.contains(['/', '\\'])
        || logical_name.chars().any(char::is_control)
    {
        return Err(AppError::BadRequest("文件名无效".to_owned()));
    }
    let mut salt = [0_u8; SALT_BYTES];
    getrandom::fill(&mut salt)
        .map_err(|error| AppError::Internal(anyhow::anyhow!("生成文件 salt 失败：{error}")))?;
    Ok(ManifestPayload {
        format: FORMAT_NAME.to_owned(),
        version: FORMAT_VERSION,
        file_id: Uuid::new_v4(),
        plain_size: 0,
        block_size: block_size as u64,
        block_name: logical_name.to_owned(),
        salt_base64: STANDARD.encode(salt),
    })
}

fn manifest_bytes(payload: &ManifestPayload, manifest_key: &[u8]) -> AppResult<Vec<u8>> {
    let payload_bytes = serde_json::to_vec(payload)
        .map_err(|error| AppError::Internal(anyhow::anyhow!("序列化加密清单失败：{error}")))?;
    let mut mac = <Hmac<Sha256> as hmac::KeyInit>::new_from_slice(manifest_key)
        .map_err(|_| AppError::Internal(anyhow::anyhow!("清单 HMAC 密钥无效")))?;
    mac.update(&payload_bytes);
    let envelope = ManifestEnvelope {
        manifest: payload.clone(),
        mac_base64: STANDARD.encode(mac.finalize().into_bytes()),
    };
    serde_json::to_vec(&envelope)
        .map_err(|error| AppError::Internal(anyhow::anyhow!("序列化加密清单失败：{error}")))
}

fn verify_manifest(
    master_key: &StorageMasterKey,
    user_id: Uuid,
    bytes: &[u8],
) -> AppResult<ManifestPayload> {
    let envelope: ManifestEnvelope =
        serde_json::from_slice(bytes).map_err(|_| corrupt("加密文件清单无效"))?;
    validate_manifest_payload(&envelope.manifest)?;
    let keys = derive_keys(master_key, user_id, &envelope.manifest)?;
    let payload_bytes = serde_json::to_vec(&envelope.manifest)
        .map_err(|error| AppError::Internal(anyhow::anyhow!("序列化加密清单失败：{error}")))?;
    let expected_mac = STANDARD
        .decode(&envelope.mac_base64)
        .map_err(|_| corrupt("加密文件清单 MAC 无效"))?;
    let mut mac = <Hmac<Sha256> as hmac::KeyInit>::new_from_slice(keys.manifest_key.as_ref())
        .map_err(|_| AppError::Internal(anyhow::anyhow!("清单 HMAC 密钥无效")))?;
    mac.update(&payload_bytes);
    mac.verify_slice(&expected_mac)
        .map_err(|_| corrupt("加密文件清单认证失败，文件可能已损坏或密钥不匹配"))?;
    Ok(envelope.manifest)
}

fn validate_manifest_payload(payload: &ManifestPayload) -> AppResult<()> {
    if payload.format != FORMAT_NAME
        || payload.version != FORMAT_VERSION
        || payload.block_size == 0
        || payload.block_size > 16_u64 << 20
        || !payload.block_size.is_power_of_two()
        || payload.block_name.is_empty()
        || payload.block_name.contains(['/', '\\'])
        || payload.block_name.chars().any(char::is_control)
    {
        return Err(corrupt("不支持或损坏的加密文件清单"));
    }
    Ok(())
}

fn encrypted_file(container: PathBuf, payload: ManifestPayload) -> AppResult<EncryptedFile> {
    let block_size =
        usize::try_from(payload.block_size).map_err(|_| corrupt("加密文件块大小超出平台限制"))?;
    Ok(EncryptedFile {
        container,
        logical_name: payload.block_name.clone(),
        plain_size: payload.plain_size,
        block_size,
        payload,
    })
}

async fn validate_manifest_files(
    container: &Path,
    logical_name: &str,
    payload: &ManifestPayload,
) -> AppResult<()> {
    let block_size = payload.block_size;
    let count = payload.plain_size.div_ceil(block_size);
    if count > 0 {
        let last = container.join(format!("{logical_name}.block{count}"));
        let metadata = fs::metadata(last)
            .await
            .map_err(|_| corrupt("加密文件缺少数据块"))?;
        if !metadata.is_file() {
            return Err(corrupt("加密数据块不是普通文件"));
        }
    }
    Ok(())
}

fn validate_manifest_files_sync(
    container: &Path,
    logical_name: &str,
    payload: &ManifestPayload,
) -> AppResult<()> {
    let count = payload.plain_size.div_ceil(payload.block_size);
    if count > 0 {
        let metadata = std::fs::metadata(container.join(format!("{logical_name}.block{count}")))
            .map_err(|_| corrupt("加密文件缺少数据块"))?;
        if !metadata.is_file() {
            return Err(corrupt("加密数据块不是普通文件"));
        }
    }
    Ok(())
}

fn expected_block_plain_size(file: &EncryptedFile, index: u64) -> AppResult<usize> {
    if index >= file.block_count() {
        return Err(corrupt("加密块索引越界"));
    }
    let start = index
        .checked_mul(file.block_size as u64)
        .ok_or_else(|| corrupt("加密块偏移溢出"))?;
    usize::try_from((file.plain_size - start).min(file.block_size as u64))
        .map_err(|error| AppError::Internal(error.into()))
}

async fn write_new_block(
    directory: &Path,
    logical_name: &str,
    index: u64,
    bytes: &[u8],
) -> AppResult<()> {
    let path = directory.join(format!("{logical_name}.block{}", index + 1));
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .await?;
    file.write_all(bytes).await?;
    file.flush().await?;
    file.sync_data().await?;
    Ok(())
}

async fn write_manifest(
    directory: &Path,
    payload: &ManifestPayload,
    manifest_key: &[u8],
) -> AppResult<()> {
    let bytes = manifest_bytes(payload, manifest_key)?;
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(directory.join(MANIFEST_NAME))
        .await?;
    file.write_all(&bytes).await?;
    file.flush().await?;
    file.sync_data().await?;
    Ok(())
}

fn write_manifest_sync(
    directory: &Path,
    payload: &ManifestPayload,
    manifest_key: &[u8],
) -> AppResult<()> {
    let bytes = manifest_bytes(payload, manifest_key)?;
    let mut file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(directory.join(MANIFEST_NAME))?;
    file.write_all(&bytes)?;
    file.sync_data()?;
    Ok(())
}

async fn read_small_file(path: &Path) -> AppResult<Vec<u8>> {
    let mut file = OpenOptions::new().read(true).open(path).await?;
    if file.metadata().await?.len() > MANIFEST_LIMIT {
        return Err(corrupt("加密文件清单过大"));
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).await?;
    Ok(bytes)
}

async fn read_chunk<R: AsyncRead + Unpin>(reader: &mut R, buffer: &mut [u8]) -> AppResult<usize> {
    let mut filled = 0;
    while filled < buffer.len() {
        let read = reader.read(&mut buffer[filled..]).await?;
        if read == 0 {
            break;
        }
        filled += read;
    }
    Ok(filled)
}

fn read_chunk_sync<R: Read>(reader: &mut R, buffer: &mut [u8]) -> AppResult<usize> {
    let mut filled = 0;
    while filled < buffer.len() {
        let read = reader.read(&mut buffer[filled..])?;
        if read == 0 {
            break;
        }
        filled += read;
    }
    Ok(filled)
}

async fn sync_directory(path: &Path) -> AppResult<()> {
    let path = path.to_path_buf();
    tokio::task::spawn_blocking(move || sync_directory_sync(&path))
        .await
        .map_err(|error| AppError::Internal(error.into()))?
}

fn sync_directory_sync(path: &Path) -> AppResult<()> {
    std::fs::File::open(path)?.sync_all()?;
    Ok(())
}

fn logical_file_name(path: &Path) -> AppResult<&str> {
    path.file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| AppError::BadRequest("文件名无效".to_owned()))
}

fn corrupt(message: &'static str) -> AppError {
    AppError::Internal(anyhow::anyhow!(message))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::StorageConfig;

    fn test_key() -> StorageMasterKey {
        StorageMasterKey::from_bytes([7_u8; 32])
    }

    fn test_storage(root: PathBuf, block_size: usize) -> Storage {
        Storage::new(StorageConfig {
            root,
            max_upload_bytes: 16 * 1024 * 1024,
            max_zip_entries: 100,
            max_relative_path_chars: 2048,
            max_text_edit_bytes: 1024 * 1024,
            block_size,
            crypto_parallelism: 2,
            master_key: test_key(),
        })
        .unwrap()
    }

    #[test]
    fn block_authentication_rejects_tampering_and_wrong_user() {
        let user = Uuid::new_v4();
        let other_user = Uuid::new_v4();
        let payload = new_manifest_seed(4 << 20, "test.bin").unwrap();
        let keys = derive_keys(&test_key(), user, &payload).unwrap();
        let original = b"authenticated payload".to_vec();
        let mut encoded = encrypt_block(
            keys.encryption_key.clone(),
            user,
            &payload,
            0,
            original.clone(),
        )
        .unwrap();
        let decoded = decrypt_block_bytes(
            keys.encryption_key.clone(),
            user,
            &payload,
            0,
            original.len(),
            encoded.clone(),
        )
        .unwrap();
        assert_eq!(decoded, original);

        let last = encoded.len() - 1;
        encoded[last] ^= 1;
        assert!(
            decrypt_block_bytes(
                keys.encryption_key.clone(),
                user,
                &payload,
                0,
                original.len(),
                encoded,
            )
            .is_err()
        );
        let other_keys = derive_keys(&test_key(), other_user, &payload).unwrap();
        let encoded = encrypt_block(
            keys.encryption_key.clone(),
            user,
            &payload,
            0,
            original.clone(),
        )
        .unwrap();
        assert!(
            decrypt_block_bytes(
                other_keys.encryption_key.clone(),
                other_user,
                &payload,
                0,
                original.len(),
                encoded,
            )
            .is_err()
        );
    }

    #[test]
    fn manifest_authentication_rejects_modified_size() {
        let user = Uuid::new_v4();
        let payload = new_manifest_seed(4 << 20, "test.bin").unwrap();
        let keys = derive_keys(&test_key(), user, &payload).unwrap();
        let bytes = manifest_bytes(&payload, keys.manifest_key.as_ref()).unwrap();
        let mut envelope: ManifestEnvelope = serde_json::from_slice(&bytes).unwrap();
        envelope.manifest.plain_size = 1;
        let tampered = serde_json::to_vec(&envelope).unwrap();
        assert!(verify_manifest(&test_key(), user, &tampered).is_err());
    }

    #[tokio::test]
    async fn encrypted_file_round_trips_ranges_seek_and_equal_length_edit() {
        let directory = tempfile::tempdir().unwrap();
        let storage = test_storage(directory.path().to_path_buf(), 1024);
        let user = Uuid::new_v4();
        let user_root = storage.user_root(user);
        fs::create_dir_all(&user_root).await.unwrap();
        let logical_path = user_root.join("track.aif");
        let staged = user_root.join(".nas-upload-test.encrypted");
        let original: Vec<u8> = (0..2500).map(|value| (value % 251) as u8).collect();
        let mut input = original.as_slice();
        let size = storage
            .write_encrypted_stream_to_new_directory(user, "track.aif", &mut input, &staged, 10_000)
            .await
            .unwrap();
        assert_eq!(size, original.len() as u64);
        let container = storage.encrypted_container_path(&logical_path).unwrap();
        fs::rename(&staged, &container).await.unwrap();

        assert!(!logical_path.exists());
        assert!(container.join("track.aif.block1").is_file());
        assert!(container.join("track.aif.block3").is_file());
        let file = storage
            .load_encrypted_file(user, &logical_path)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(file.plain_size, original.len() as u64);
        assert_eq!(
            storage
                .read_encrypted_range(user, &file, 900, 500)
                .await
                .unwrap(),
            original[900..1400]
        );

        let mut reader = storage.encrypted_reader_sync(user, file.clone());
        reader.seek(SeekFrom::Start(1010)).unwrap();
        let mut across_boundary = [0_u8; 40];
        reader.read_exact(&mut across_boundary).unwrap();
        assert_eq!(across_boundary, original[1010..1050]);

        let block_path = file.block_path(1);
        let before = fs::read(&block_path).await.unwrap();
        let mut block = storage.decrypt_block(user, &file, 1).await.unwrap();
        block[20..24].copy_from_slice(b"EDIT");
        storage
            .replace_encrypted_block(user, &file, 1, block)
            .await
            .unwrap();
        let after = fs::read(&block_path).await.unwrap();
        assert_ne!(
            &before[BLOCK_MAGIC.len()..BLOCK_HEADER_BYTES],
            &after[BLOCK_MAGIC.len()..BLOCK_HEADER_BYTES]
        );
        assert_eq!(
            storage
                .read_encrypted_range(user, &file, 1024 + 20, 4)
                .await
                .unwrap(),
            b"EDIT"
        );
    }
}
