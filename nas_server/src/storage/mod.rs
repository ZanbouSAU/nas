//! 存储层公共入口、加密块存储与取消安全的原子写入。
//!
//! 上传内容先写入目标目录中的独占临时文件，完成限额检查和 `sync_data` 后再改名。
//! `TempPathGuard` 确保 Future 被取消或任务异常退出时尽力清理残留文件。

mod encrypted;
mod mime;
mod paths;
mod transfer;

pub use encrypted::{CONTAINER_SUFFIX, EncryptedFile, MANIFEST_NAME};
pub use paths::{AccessLocks, PathLocks, ResolvedPath, Storage};
pub use transfer::{stream_directory_zip, stream_encrypted_file};

use std::path::{Path, PathBuf};

use tokio::fs::{self, OpenOptions};
use uuid::Uuid;

use crate::error::{AppError, AppResult};

const TEMP_PREFIX: &str = ".nas-upload-";

pub async fn copy_file_atomic(source: &Path, destination: &Path) -> AppResult<u64> {
    let parent = destination
        .parent()
        .ok_or_else(|| AppError::BadRequest("目标路径没有父目录".to_owned()))?;
    fs::create_dir_all(parent).await?;
    let temporary = temp_path(parent, "copy");
    let mut guard = TempPathGuard::new(temporary);
    let copied = fs::copy(source, guard.path()).await?;
    let file = OpenOptions::new().write(true).open(guard.path()).await?;
    file.sync_data().await?;
    replace_atomically(guard.path(), destination).await?;
    guard.disarm();
    Ok(copied)
}

pub async fn replace_atomically(source: &Path, destination: &Path) -> AppResult<()> {
    fs::rename(source, destination).await.map_err(|error| {
        AppError::Internal(anyhow::anyhow!(
            "原子改名 {} -> {} 失败：{error}",
            source.display(),
            destination.display()
        ))
    })
}

pub fn parent_path(path: &Path) -> AppResult<&Path> {
    path.parent()
        .ok_or_else(|| AppError::BadRequest("目标路径没有父目录".to_owned()))
}

pub fn temp_path(parent: &Path, suffix: &str) -> PathBuf {
    parent.join(format!(
        "{TEMP_PREFIX}{}.{}",
        Uuid::new_v4().simple(),
        suffix
    ))
}

/// 取消安全的临时文件守卫。Future 被丢弃或线程 panic 时仍会尽力清理。
pub struct TempPathGuard {
    path: PathBuf,
    armed: bool,
    directory: bool,
}

impl TempPathGuard {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            armed: true,
            directory: false,
        }
    }

    pub fn new_directory(path: PathBuf) -> Self {
        Self {
            path,
            armed: true,
            directory: true,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for TempPathGuard {
    fn drop(&mut self) {
        if self.armed {
            if self.directory
                && let Ok(runtime) = tokio::runtime::Handle::try_current()
            {
                let path = self.path.clone();
                runtime.spawn(async move {
                    match tokio::fs::remove_dir_all(&path).await {
                        Ok(()) => {}
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                        Err(error) => {
                            tracing::warn!(path = %path.display(), %error, "清理临时目录失败");
                        }
                    }
                });
                return;
            }
            let result = if self.directory {
                std::fs::remove_dir_all(&self.path)
            } else {
                std::fs::remove_file(&self.path)
            };
            match result {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    tracing::warn!(path = %self.path.display(), %error, "清理临时文件失败");
                }
            }
        }
    }
}
