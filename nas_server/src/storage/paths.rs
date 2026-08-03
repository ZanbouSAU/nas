//! 用户存储根、相对路径规范化、符号链接防护和用户级变更锁。
//!
//! `ResolvedPath` 同时保存规范化 API 路径与绝对磁盘路径。调用方不得自行把客户端
//! 字符串拼接到文件系统路径上。

use std::{
    collections::HashMap,
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex, Weak},
};

use anyhow::{Context, bail};
use tokio::sync::{
    OwnedRwLockReadGuard, OwnedRwLockWriteGuard, OwnedSemaphorePermit, RwLock, Semaphore,
};
use uuid::Uuid;

use crate::{
    config::StorageConfig,
    error::{AppError, AppResult},
};

use super::encrypted::MANIFEST_NAME;

#[derive(Clone, Debug)]
pub struct Storage {
    root: Arc<PathBuf>,
    pub config: StorageConfig,
    pub(super) crypto_slots: Arc<Semaphore>,
}

#[derive(Clone, Debug)]
pub struct ResolvedPath {
    pub full: PathBuf,
    pub normalized: String,
}

impl Storage {
    pub fn new(config: StorageConfig) -> anyhow::Result<Self> {
        let root = if config.root.is_absolute() {
            config.root.clone()
        } else {
            std::env::current_dir()
                .context("无法取得当前目录")?
                .join(&config.root)
        };
        let root = normalize_absolute(&root)?;
        Ok(Self {
            root: Arc::new(root),
            crypto_slots: Arc::new(Semaphore::new(config.crypto_parallelism)),
            config,
        })
    }

    pub fn root(&self) -> &Path {
        self.root.as_path()
    }

    pub fn user_root(&self, user_id: Uuid) -> PathBuf {
        self.root.join(user_id.hyphenated().to_string())
    }

    /// In-memory lock key used to keep a directory ZIP snapshot stable while allowing unrelated
    /// file downloads to continue. The path is never created on disk and is outside user roots,
    /// so it cannot collide with a client-controlled logical file name.
    pub fn user_snapshot_lock_key(&self, user_id: Uuid) -> PathBuf {
        self.root
            .join(".nas-snapshot-locks")
            .join(user_id.hyphenated().to_string())
    }

    pub fn resolve(
        &self,
        user_id: Uuid,
        relative: Option<&str>,
        allow_root: bool,
    ) -> AppResult<ResolvedPath> {
        let raw = relative.unwrap_or_default();
        if raw.chars().count() > self.config.max_relative_path_chars {
            return Err(AppError::BadRequest("路径过长".to_owned()));
        }
        let candidate = raw.trim().replace('\\', "/");
        let candidate = candidate.trim_matches('/');
        if candidate.is_empty() {
            if !allow_root {
                return Err(AppError::BadRequest("非法路径".to_owned()));
            }
            return Ok(ResolvedPath {
                full: self.user_root(user_id),
                normalized: String::new(),
            });
        }

        let mut segments = Vec::new();
        for segment in candidate.split('/') {
            validate_segment(segment)?;
            segments.push(segment);
        }
        let normalized = segments.join("/");
        let mut full = self.user_root(user_id);
        for segment in segments {
            full.push(segment);
        }
        Ok(ResolvedPath { full, normalized })
    }

    pub async fn ensure_no_symlinks(&self, path: &Path, allow_missing: bool) -> AppResult<()> {
        let relative = self.checked_relative(path)?;
        let mut current = self.root().to_path_buf();
        let components: Vec<_> = relative.components().collect();
        for (index, component) in components.iter().copied().enumerate() {
            push_normal_component(&mut current, component)?;
            if should_stop_symlink_walk(tokio::fs::symlink_metadata(&current).await, allow_missing)?
            {
                break;
            }
            if index + 1 < components.len()
                && tokio::fs::symlink_metadata(current.join(MANIFEST_NAME))
                    .await
                    .is_ok()
            {
                return Err(AppError::NotFound("文件或目录不存在".to_owned()));
            }
        }
        Ok(())
    }

    pub fn ensure_no_symlinks_sync(&self, path: &Path, allow_missing: bool) -> AppResult<()> {
        let relative = self.checked_relative(path)?;
        let mut current = self.root().to_path_buf();
        let components: Vec<_> = relative.components().collect();
        for (index, component) in components.iter().copied().enumerate() {
            push_normal_component(&mut current, component)?;
            if should_stop_symlink_walk(std::fs::symlink_metadata(&current), allow_missing)? {
                break;
            }
            if index + 1 < components.len()
                && std::fs::symlink_metadata(current.join(MANIFEST_NAME)).is_ok()
            {
                return Err(AppError::NotFound("文件或目录不存在".to_owned()));
            }
        }
        Ok(())
    }

    fn checked_relative<'a>(&self, path: &'a Path) -> AppResult<&'a Path> {
        if !path.starts_with(self.root()) {
            return Err(AppError::BadRequest("路径越界".to_owned()));
        }
        path.strip_prefix(self.root())
            .map_err(|_| AppError::BadRequest("路径越界".to_owned()))
    }
}

fn push_normal_component(target: &mut PathBuf, component: Component<'_>) -> AppResult<()> {
    let Component::Normal(segment) = component else {
        return Err(AppError::BadRequest("非法路径".to_owned()));
    };
    target.push(segment);
    Ok(())
}

fn should_stop_symlink_walk(
    result: std::io::Result<std::fs::Metadata>,
    allow_missing: bool,
) -> AppResult<bool> {
    match result {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            Err(AppError::NotFound("文件或目录不存在".to_owned()))
        }
        Ok(_) => Ok(false),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && allow_missing => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Err(AppError::NotFound("文件或目录不存在".to_owned()))
        }
        Err(error) => Err(error.into()),
    }
}

fn normalize_absolute(path: &Path) -> anyhow::Result<PathBuf> {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => normalized.push(prefix.as_os_str()),
            Component::RootDir => normalized.push(Path::new("/")),
            Component::CurDir => {}
            Component::ParentDir => {
                if !normalized.pop() {
                    bail!("存储根目录越界");
                }
            }
            Component::Normal(value) => normalized.push(value),
        }
    }
    if !normalized.is_absolute() {
        bail!("存储根目录必须可解析为绝对路径");
    }
    Ok(normalized)
}

fn validate_segment(segment: &str) -> AppResult<()> {
    if segment.is_empty()
        || segment == "."
        || segment == ".."
        || segment.eq_ignore_ascii_case(MANIFEST_NAME)
        || segment.len() > 255
        || segment.ends_with(['.', ' '])
        || segment.chars().any(|character| {
            character.is_control()
                || matches!(
                    character,
                    '<' | '>' | ':' | '"' | '|' | '?' | '*' | '\\' | '/'
                )
        })
    {
        return Err(AppError::BadRequest("非法路径".to_owned()));
    }

    let stem = segment.split('.').next().unwrap_or_default();
    if matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    ) {
        return Err(AppError::BadRequest("非法路径".to_owned()));
    }
    Ok(())
}

#[derive(Clone, Default)]
pub struct PathLocks {
    locks: Arc<Mutex<HashMap<PathBuf, Weak<Semaphore>>>>,
}

#[derive(Clone, Default)]
pub struct AccessLocks {
    locks: Arc<Mutex<HashMap<PathBuf, Weak<RwLock<()>>>>>,
}

impl AccessLocks {
    pub async fn read(&self, key: PathBuf) -> AppResult<OwnedRwLockReadGuard<()>> {
        Ok(self.lock(key).read_owned().await)
    }

    pub async fn write(&self, key: PathBuf) -> AppResult<OwnedRwLockWriteGuard<()>> {
        Ok(self.lock(key).write_owned().await)
    }

    fn lock(&self, key: PathBuf) -> Arc<RwLock<()>> {
        let mut locks = self
            .locks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        locks.retain(|_, lock| lock.strong_count() > 0);
        locks.get(&key).and_then(Weak::upgrade).unwrap_or_else(|| {
            let lock = Arc::new(RwLock::new(()));
            locks.insert(key, Arc::downgrade(&lock));
            lock
        })
    }
}

impl PathLocks {
    pub async fn acquire(&self, key: PathBuf) -> AppResult<OwnedSemaphorePermit> {
        let semaphore = {
            let mut locks = self
                .locks
                .lock()
                .map_err(|_| AppError::Internal(anyhow::anyhow!("路径锁池已损坏")))?;
            locks.retain(|_, semaphore| semaphore.strong_count() > 0);
            locks.get(&key).and_then(Weak::upgrade).unwrap_or_else(|| {
                let semaphore = Arc::new(Semaphore::new(1));
                locks.insert(key, Arc::downgrade(&semaphore));
                semaphore
            })
        };
        semaphore
            .acquire_owned()
            .await
            .map_err(|error| AppError::Internal(error.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn storage() -> Storage {
        Storage::new(StorageConfig {
            root: PathBuf::from("/tmp/nas-test"),
            max_upload_bytes: 1024,
            max_zip_entries: 10,
            max_relative_path_chars: 2048,
            max_text_edit_bytes: 512,
            block_size: 1024 * 1024,
            crypto_parallelism: 2,
            master_key: crate::config::StorageMasterKey::from_bytes([7_u8; 32]),
        })
        .unwrap()
    }

    #[test]
    fn rejects_traversal_and_reserved_names() {
        let id = Uuid::nil();
        assert!(storage().resolve(id, Some("../secret"), false).is_err());
        assert!(storage().resolve(id, Some("a//b"), false).is_err());
        assert!(storage().resolve(id, Some("CON.txt"), false).is_err());
        assert!(
            storage()
                .resolve(id, Some("folder/.nas-file-v1.json"), false)
                .is_err()
        );
        assert!(storage().resolve(id, Some("good/文件.txt"), false).is_ok());
    }

    #[tokio::test]
    async fn rejects_paths_inside_an_encrypted_container() {
        let directory = tempfile::tempdir().unwrap();
        let configured = Storage::new(StorageConfig {
            root: directory.path().to_path_buf(),
            max_upload_bytes: 1024,
            max_zip_entries: 10,
            max_relative_path_chars: 2048,
            max_text_edit_bytes: 512,
            block_size: 1024 * 1024,
            crypto_parallelism: 2,
            master_key: crate::config::StorageMasterKey::from_bytes([7_u8; 32]),
        })
        .unwrap();
        let container = configured.user_root(Uuid::nil()).join("secret.bin.dir");
        tokio::fs::create_dir_all(&container).await.unwrap();
        tokio::fs::write(
            container.join(MANIFEST_NAME),
            b"authenticated manifest placeholder",
        )
        .await
        .unwrap();
        let internal_block = container.join("secret.bin.block1");

        assert!(matches!(
            configured.ensure_no_symlinks(&internal_block, true).await,
            Err(AppError::NotFound(_))
        ));
        assert!(matches!(
            configured.ensure_no_symlinks_sync(&internal_block, true),
            Err(AppError::NotFound(_))
        ));
        // Internal storage code may validate the container itself; only descendants are hidden.
        assert!(
            configured
                .ensure_no_symlinks(&container, false)
                .await
                .is_ok()
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn detects_symlink_in_existing_parent_chain() {
        use std::os::unix::fs::symlink;

        let directory = tempfile::tempdir().unwrap();
        let configured = Storage::new(StorageConfig {
            root: directory.path().to_path_buf(),
            max_upload_bytes: 1024,
            max_zip_entries: 10,
            max_relative_path_chars: 2048,
            max_text_edit_bytes: 512,
            block_size: 1024 * 1024,
            crypto_parallelism: 2,
            master_key: crate::config::StorageMasterKey::from_bytes([7_u8; 32]),
        })
        .unwrap();
        let user_root = configured.user_root(Uuid::nil());
        std::fs::create_dir_all(&user_root).unwrap();
        symlink("/tmp", user_root.join("escape")).unwrap();
        let resolved = configured
            .resolve(Uuid::nil(), Some("escape/secret"), false)
            .unwrap();

        assert!(
            configured
                .ensure_no_symlinks(&resolved.full, true)
                .await
                .is_err()
        );
        assert!(
            configured
                .ensure_no_symlinks_sync(&resolved.full, true)
                .is_err()
        );
    }
}
