//! 大文件与目录 ZIP 的流式 HTTP 响应。
//!
//! 普通文件支持单段 Range；目录压缩在阻塞线程中生成并通过有界 duplex 流发送，
//! 从而施加背压且不把整个文件或 ZIP 保存在内存中。

use std::path::{Path, PathBuf};

use axum::{
    body::Body,
    http::{
        HeaderMap, HeaderValue, StatusCode,
        header::{
            ACCEPT_RANGES, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, RANGE,
        },
    },
    response::Response,
};
use percent_encoding::{AsciiSet, CONTROLS, utf8_percent_encode};
use tokio::{
    io::AsyncWriteExt,
    sync::{OwnedRwLockReadGuard, OwnedRwLockWriteGuard},
};
use tokio_util::io::{ReaderStream, SyncIoBridge};

use crate::{
    error::{AppError, AppResult},
    storage::{EncryptedFile, Storage, mime::safe_inline_content_type_from_bytes},
};
use uuid::Uuid;

const FILE_CHUNK_SIZE: usize = 1024 * 1024;
const FILE_NAME_ENCODE_SET: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'%')
    .add(b'\'')
    .add(b'(')
    .add(b')')
    .add(b'*')
    .add(b',')
    .add(b';')
    .add(b'\\');

pub async fn stream_encrypted_file(
    storage: Storage,
    user_id: Uuid,
    file: EncryptedFile,
    file_name: &str,
    headers: &HeaderMap,
    inline: bool,
    access_guards: Vec<OwnedRwLockReadGuard<()>>,
) -> AppResult<Response> {
    let length = file.plain_size;
    let range = headers.get(RANGE).and_then(|value| value.to_str().ok());
    let parsed = match range {
        Some(value) if value.starts_with("bytes=") => match parse_single_range(value, length) {
            Some(range) => Some(range),
            None => {
                return Response::builder()
                    .status(StatusCode::RANGE_NOT_SATISFIABLE)
                    .header(CONTENT_RANGE, format!("bytes */{length}"))
                    .body(Body::empty())
                    .map_err(|error| AppError::Internal(error.into()));
            }
        },
        _ => None,
    };
    let (status, start, count) = if let Some((start, end)) = parsed {
        (StatusCode::PARTIAL_CONTENT, start, end - start + 1)
    } else {
        (StatusCode::OK, 0, length)
    };

    let content_type = if inline {
        let sniff = storage
            .read_encrypted_range(user_id, &file, 0, 8192)
            .await?;
        safe_inline_content_type_from_bytes(&sniff, Path::new(file_name))
    } else {
        "application/octet-stream"
    };

    let (mut writer, reader) = tokio::io::duplex(FILE_CHUNK_SIZE * 2);
    let producer_storage = storage.clone();
    tokio::spawn(async move {
        let _access_guards = access_guards;
        let result = async {
            if count == 0 {
                return Ok::<(), AppError>(());
            }
            let end = start + count;
            let first_block = start / file.block_size as u64;
            let last_block = (end - 1) / file.block_size as u64;
            for index in first_block..=last_block {
                let plaintext = producer_storage
                    .decrypt_block(user_id, &file, index)
                    .await?;
                let block_start = index * file.block_size as u64;
                let from = start.saturating_sub(block_start) as usize;
                let to = usize::try_from((end - block_start).min(plaintext.len() as u64))
                    .map_err(|error| AppError::Internal(error.into()))?;
                writer.write_all(&plaintext[from..to]).await?;
            }
            writer.shutdown().await?;
            Ok(())
        }
        .await;
        if let Err(error) = result {
            tracing::error!(?error, "加密文件流式解密失败");
        }
    });

    let stream = ReaderStream::with_capacity(reader, FILE_CHUNK_SIZE);
    let mut response = Response::builder()
        .status(status)
        .header(ACCEPT_RANGES, "bytes")
        .header(CONTENT_LENGTH, count)
        .header(CONTENT_TYPE, content_type)
        .header(CONTENT_DISPOSITION, content_disposition(file_name, inline)?);
    if status == StatusCode::PARTIAL_CONTENT {
        response = response.header(
            CONTENT_RANGE,
            format!("bytes {start}-{}/{length}", start + count - 1),
        );
    }
    response
        .body(Body::from_stream(stream))
        .map_err(|error| AppError::Internal(error.into()))
}

pub async fn stream_directory_zip(
    storage: Storage,
    user_id: Uuid,
    root: PathBuf,
    download_name: String,
    hierarchy_guard: OwnedRwLockReadGuard<()>,
    snapshot_guard: OwnedRwLockWriteGuard<()>,
) -> AppResult<Response> {
    let (writer, reader) = tokio::io::duplex(FILE_CHUNK_SIZE * 2);
    let crypto_permit = storage.crypto_permit().await?;
    tokio::task::spawn_blocking(move || {
        let _crypto_permit = crypto_permit;
        let _hierarchy_guard = hierarchy_guard;
        let _snapshot_guard = snapshot_guard;
        if let Err(error) = write_directory_zip(&storage, user_id, root, writer) {
            tracing::error!(%error, "目录 ZIP 流生成失败");
        }
    });
    let stream = ReaderStream::with_capacity(reader, FILE_CHUNK_SIZE);
    Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, "application/zip")
        .header(
            CONTENT_DISPOSITION,
            content_disposition(&format!("{download_name}.zip"), false)?,
        )
        .body(Body::from_stream(stream))
        .map_err(|error| AppError::Internal(error.into()))
}

fn write_directory_zip(
    storage: &Storage,
    user_id: Uuid,
    root: PathBuf,
    writer: tokio::io::DuplexStream,
) -> anyhow::Result<()> {
    let bridge = SyncIoBridge::new(writer);
    write_directory_zip_to_writer(storage, user_id, root, bridge)?;
    Ok(())
}

fn write_directory_zip_to_writer<W: std::io::Write>(
    storage: &Storage,
    user_id: Uuid,
    root: PathBuf,
    writer: W,
) -> anyhow::Result<W> {
    let mut archive = zip::ZipWriter::new_stream(writer);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .compression_level(Some(1));
    let mut pending = vec![(root.clone(), String::new())];
    while let Some((directory, relative)) = pending.pop() {
        let mut has_visible_children = false;
        for entry in std::fs::read_dir(&directory)? {
            let entry = entry?;
            let metadata = entry.file_type()?;
            if metadata.is_symlink() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(".nas-upload-") {
                continue;
            }
            if metadata.is_dir() && name.ends_with(super::CONTAINER_SUFFIX) {
                let logical_name = name.strip_suffix(super::CONTAINER_SUFFIX).unwrap_or(&name);
                if !logical_name.is_empty() {
                    let logical_path = directory.join(logical_name);
                    if let Some(file) = storage.load_encrypted_file_sync(user_id, &logical_path)? {
                        let child_relative = if relative.is_empty() {
                            logical_name.to_owned()
                        } else {
                            format!("{relative}/{logical_name}")
                        };
                        has_visible_children = true;
                        archive.start_file(&child_relative, options)?;
                        storage.decrypt_file_to_writer_sync(user_id, &file, &mut archive)?;
                        continue;
                    }
                }
            }
            let child_relative = if relative.is_empty() {
                name
            } else {
                format!("{relative}/{name}")
            };
            if metadata.is_dir() {
                has_visible_children = true;
                pending.push((entry.path(), child_relative));
            }
        }
        if !has_visible_children && !relative.is_empty() {
            archive.add_directory(format!("{relative}/"), options)?;
        }
    }
    Ok(archive.finish()?.into_inner())
}

fn parse_single_range(header: &str, length: u64) -> Option<(u64, u64)> {
    if length == 0 {
        return None;
    }
    let spec = header.strip_prefix("bytes=")?.trim();
    if spec.contains(',') {
        return None;
    }
    let (start, end) = spec.split_once('-')?;
    if start.trim().is_empty() {
        let suffix = end.trim().parse::<u64>().ok()?;
        if suffix == 0 {
            return None;
        }
        return Some((length.saturating_sub(suffix), length - 1));
    }
    let start = start.trim().parse::<u64>().ok()?;
    if start >= length {
        return None;
    }
    let end = if end.trim().is_empty() {
        length - 1
    } else {
        end.trim().parse::<u64>().ok()?.min(length - 1)
    };
    (end >= start).then_some((start, end))
}

fn content_disposition(file_name: &str, inline: bool) -> AppResult<HeaderValue> {
    let fallback: String = file_name
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .collect();
    let encoded = utf8_percent_encode(file_name, FILE_NAME_ENCODE_SET);
    let value = format!(
        "{}; filename=\"{}\"; filename*=UTF-8''{}",
        if inline { "inline" } else { "attachment" },
        fallback,
        encoded
    );
    HeaderValue::from_str(&value)
        .map_err(|error| AppError::Internal(anyhow::anyhow!("非法下载文件名：{error}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{StorageConfig, StorageMasterKey};
    use std::io::{Cursor, Read};

    #[test]
    fn parses_http_ranges() {
        assert_eq!(parse_single_range("bytes=0-9", 100), Some((0, 9)));
        assert_eq!(parse_single_range("bytes=90-", 100), Some((90, 99)));
        assert_eq!(parse_single_range("bytes=-10", 100), Some((90, 99)));
        assert_eq!(parse_single_range("bytes=100-", 100), None);
        assert_eq!(parse_single_range("bytes=0-1,4-5", 100), None);
    }

    #[test]
    fn directory_zip_omits_plaintext_but_preserves_its_empty_directory() {
        let temporary_root = tempfile::tempdir().unwrap();
        let storage = Storage::new(StorageConfig {
            root: temporary_root.path().to_path_buf(),
            max_upload_bytes: 1024,
            max_zip_entries: 10,
            max_relative_path_chars: 2048,
            max_text_edit_bytes: 512,
            block_size: 1024 * 1024,
            crypto_parallelism: 2,
            master_key: StorageMasterKey::from_bytes([11_u8; 32]),
        })
        .unwrap();
        let user_id = Uuid::new_v4();
        let root = storage.user_root(user_id);
        let legacy_directory = root.join("legacy-only");
        std::fs::create_dir_all(&legacy_directory).unwrap();
        std::fs::write(legacy_directory.join("hidden.txt"), b"must not be archived").unwrap();

        let archive =
            write_directory_zip_to_writer(&storage, user_id, root, Cursor::new(Vec::new()))
                .unwrap()
                .into_inner();
        let mut zip = zip::ZipArchive::new(Cursor::new(archive)).unwrap();
        assert_eq!(zip.len(), 1);
        let mut entry = zip.by_index(0).unwrap();
        assert_eq!(entry.name(), "legacy-only/");
        let mut contents = Vec::new();
        entry.read_to_end(&mut contents).unwrap();
        assert!(contents.is_empty());
    }
}
