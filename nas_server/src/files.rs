//! 文件 API：浏览、原子写入、复制移动、ZIP 解压、文本编辑和流式下载。
//!
//! 所有外部路径都必须先经过 `Storage::resolve`，随后在真正访问磁盘前执行符号链接
//! 检查。变更端点还会获取用户级锁，防止同一用户的覆盖、移动和解压彼此竞争。

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use axum::{
    Json, Router,
    body::Body,
    extract::{Query, State},
    http::{HeaderMap, header::CONTENT_LENGTH},
    response::Response,
    routing::{delete, get, post, put},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use chrono::{DateTime, Utc};
use futures_util::TryStreamExt;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::fs;
use tokio::sync::{OwnedRwLockReadGuard, OwnedRwLockWriteGuard};
use tokio_util::io::StreamReader;
use uuid::Uuid;

use crate::{
    AppState,
    auth::{self, CurrentUser},
    db,
    error::{AppError, AppResult},
    models::{
        BinaryChunkResponse, DownloadTicketResponse, FileEntry, FileListResponse, MessageResponse,
        PathRequest, SaveBinaryChunkRequest, SaveTextRequest, TextContentResponse, TransferRequest,
        UploadResponse, UploadZipResponse,
    },
    storage::{
        CONTAINER_SUFFIX, EncryptedFile, MANIFEST_NAME, ResolvedPath, Storage, TempPathGuard,
        copy_file_atomic, stream_directory_zip, stream_encrypted_file, temp_path,
    },
};

const JSON_BODY_LIMIT: usize = 6 * 1024 * 1024;
const MAX_ZIP_COMPRESSION_RATIO: u64 = 1000;
const DEFAULT_BINARY_CHUNK_BYTES: usize = 4 * 1024;
const MAX_BINARY_CHUNK_BYTES: usize = 64 * 1024;

#[derive(Debug, Default, Deserialize)]
struct PathQuery {
    path: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct UploadQuery {
    path: Option<String>,
    #[serde(default)]
    overwrite: bool,
}

#[derive(Debug, Default, Deserialize)]
struct DownloadTicketQuery {
    path: Option<String>,
    #[serde(default)]
    inline: bool,
}

#[derive(Debug, Default, Deserialize)]
struct TicketQuery {
    ticket: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct DeleteQuery {
    path: Option<String>,
    #[serde(default)]
    recursive: bool,
}

#[derive(Debug, Default, Deserialize)]
struct BinaryChunkQuery {
    path: Option<String>,
    #[serde(default)]
    offset: u64,
    length: Option<usize>,
}

pub fn routes() -> Router<AppState> {
    let json_routes = Router::new()
        .route("/api/files/mkdir", post(create_directory))
        .route("/api/files/new-file", post(create_file))
        .route("/api/files/move", post(move_entry))
        .route("/api/files/copy", post(copy_entry))
        .route("/api/files/text", post(save_text))
        .route("/api/files/binary", post(save_binary_chunk))
        .layer(axum::extract::DefaultBodyLimit::max(JSON_BODY_LIMIT));

    Router::new()
        .route("/api/files/list", get(list))
        .route("/api/files/upload", put(upload))
        .route("/api/files/upload-zip", post(upload_zip))
        .route("/api/files/download", get(download))
        .route("/api/files/download-ticket", post(download_ticket))
        .route("/api/files/download-by-ticket", get(download_by_ticket))
        .route("/api/files/delete", delete(delete_entry))
        .route("/api/files/text", get(read_text))
        .route("/api/files/binary", get(read_binary_chunk))
        .merge(json_routes)
}

async fn list(
    State(state): State<AppState>,
    CurrentUser(user_id): CurrentUser,
    Query(query): Query<PathQuery>,
) -> AppResult<Json<FileListResponse>> {
    let _access = state
        .access_locks
        .read(state.storage.user_root(user_id))
        .await?;
    let resolved = state
        .storage
        .resolve(user_id, query.path.as_deref(), true)?;
    if resolved.normalized.is_empty() {
        match fs::symlink_metadata(&resolved.full).await {
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let _permit = mutation_lock(&state, user_id).await?;
                state
                    .storage
                    .ensure_no_symlinks(&resolved.full, true)
                    .await?;
                fs::create_dir_all(&resolved.full).await?;
            }
            Err(error) => return Err(error.into()),
        }
    }
    state
        .storage
        .ensure_no_symlinks(&resolved.full, false)
        .await?;
    let metadata = fs::metadata(&resolved.full).await?;
    if !metadata.is_dir() || resolved.full.join(MANIFEST_NAME).is_file() {
        return Err(AppError::BadRequest("目标不是目录".to_owned()));
    }

    let mut entries = Vec::new();
    let mut logical_names = HashSet::new();
    let mut directory = fs::read_dir(&resolved.full).await?;
    while let Some(entry) = directory.next_entry().await? {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with(".nas-upload-") {
            continue;
        }
        let metadata = entry.metadata().await?;
        let file_type = entry.file_type().await?;
        if file_type.is_symlink() {
            continue;
        }
        let mut logical_name = name.clone();
        let mut is_directory = metadata.is_dir();
        let mut size = if is_directory { 0 } else { metadata.len() };
        if is_directory && name.ends_with(CONTAINER_SUFFIX) {
            let candidate_name = name.strip_suffix(CONTAINER_SUFFIX).unwrap_or(&name);
            if !candidate_name.is_empty() {
                let logical_path = resolved.full.join(candidate_name);
                if let Some(encrypted) = state
                    .storage
                    .load_encrypted_file(user_id, &logical_path)
                    .await?
                {
                    logical_name = candidate_name.to_owned();
                    is_directory = false;
                    size = encrypted.plain_size;
                }
            }
        }
        // Ordinary files belong to the retired plaintext format. Keep them untouched on disk but
        // never expose them through the logical API namespace.
        if !is_directory && logical_name == name {
            continue;
        }
        if !logical_names.insert(logical_name.clone()) {
            return Err(AppError::Conflict(format!(
                "存储中存在冲突的逻辑名称：{logical_name}"
            )));
        }
        let path = if resolved.normalized.is_empty() {
            logical_name.clone()
        } else {
            format!("{}/{}", resolved.normalized, logical_name)
        };
        let modified_at_utc = metadata
            .modified()
            .map(DateTime::<Utc>::from)
            .unwrap_or_else(|_| Utc::now());
        entries.push(FileEntry {
            name: logical_name,
            path,
            is_directory,
            size,
            modified_at_utc,
        });
    }
    entries.sort_by(|left, right| {
        right
            .is_directory
            .cmp(&left.is_directory)
            .then_with(|| left.name.cmp(&right.name))
    });
    Ok(Json(FileListResponse {
        path: resolved.normalized,
        entries,
    }))
}

async fn create_directory(
    State(state): State<AppState>,
    CurrentUser(user_id): CurrentUser,
    Json(request): Json<PathRequest>,
) -> AppResult<Json<MessageResponse>> {
    let resolved = state.storage.resolve(user_id, Some(&request.path), false)?;
    let _permit = mutation_lock(&state, user_id).await?;
    let _access = state
        .access_locks
        .write(state.storage.user_root(user_id))
        .await?;
    state
        .storage
        .ensure_no_symlinks(&resolved.full, true)
        .await?;
    if locate_logical(&state.storage, user_id, &resolved)
        .await?
        .is_some()
    {
        return Err(AppError::Conflict("同名文件或目录已存在".to_owned()));
    }
    fs::create_dir_all(&resolved.full).await?;
    Ok(message(format!("目录已创建：{}", resolved.normalized)))
}

async fn create_file(
    State(state): State<AppState>,
    CurrentUser(user_id): CurrentUser,
    Json(request): Json<PathRequest>,
) -> AppResult<Json<MessageResponse>> {
    let resolved = state.storage.resolve(user_id, Some(&request.path), false)?;
    let _permit = mutation_lock(&state, user_id).await?;
    let _access = file_write_guards(&state, user_id, [resolved.full.clone()]).await?;
    state
        .storage
        .ensure_no_symlinks(&resolved.full, true)
        .await?;
    let parent = parent(&resolved.full)?;
    fs::create_dir_all(parent).await?;
    let temporary = temp_path(parent, "encrypted");
    let mut temporary_guard = TempPathGuard::new_directory(temporary);
    let logical_name = resolved
        .full
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| AppError::BadRequest("文件名无效".to_owned()))?;
    let mut empty: &[u8] = &[];
    state
        .storage
        .write_encrypted_stream_to_new_directory(
            user_id,
            logical_name,
            &mut empty,
            temporary_guard.path(),
            0,
        )
        .await?;
    commit_encrypted_directory(
        &state.storage,
        user_id,
        &resolved,
        temporary_guard.path(),
        false,
    )
    .await?;
    temporary_guard.disarm();
    Ok(message(format!("文件已创建：{}", resolved.normalized)))
}

async fn upload(
    State(state): State<AppState>,
    CurrentUser(user_id): CurrentUser,
    Query(query): Query<UploadQuery>,
    headers: HeaderMap,
    body: Body,
) -> AppResult<Json<UploadResponse>> {
    reject_declared_too_large(&headers, state.storage.config.max_upload_bytes)?;
    let resolved = state
        .storage
        .resolve(user_id, query.path.as_deref(), false)?;
    let user_root = prepare_upload_staging(&state, user_id).await?;
    let temporary = temp_path(&user_root, "encrypted");
    let mut temporary_guard = TempPathGuard::new_directory(temporary);
    let stream = body
        .into_data_stream()
        .map_err(|error| std::io::Error::other(error.to_string()));
    let mut reader = StreamReader::new(stream);
    let logical_name = resolved
        .full
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| AppError::BadRequest("文件名无效".to_owned()))?;
    let size = state
        .storage
        .write_encrypted_stream_to_new_directory(
            user_id,
            logical_name,
            &mut reader,
            temporary_guard.path(),
            state.storage.config.max_upload_bytes,
        )
        .await?;

    // 网络接收和磁盘暂存不占用户级锁；只有路径复查与原子提交需要串行。
    // 因此不同文件可并行上传，同时移动、覆盖和删除仍不能与最终提交竞争。
    let _permit = mutation_lock(&state, user_id).await?;
    let _access = file_write_guards(&state, user_id, [resolved.full.clone()]).await?;
    state
        .storage
        .ensure_no_symlinks(&resolved.full, true)
        .await?;
    commit_encrypted_directory(
        &state.storage,
        user_id,
        &resolved,
        temporary_guard.path(),
        query.overwrite,
    )
    .await?;
    temporary_guard.disarm();
    Ok(Json(UploadResponse {
        path: resolved.normalized,
        size,
    }))
}

async fn upload_zip(
    State(state): State<AppState>,
    CurrentUser(user_id): CurrentUser,
    Query(query): Query<UploadQuery>,
    headers: HeaderMap,
    body: Body,
) -> AppResult<Json<UploadZipResponse>> {
    reject_declared_too_large(&headers, state.storage.config.max_upload_bytes)?;
    let target = state
        .storage
        .resolve(user_id, query.path.as_deref(), true)?;
    let user_root = prepare_upload_staging(&state, user_id).await?;
    let zip_path = temp_path(&user_root, "zip-encrypted");
    let zip_guard = TempPathGuard::new_directory(zip_path);
    let stream = body
        .into_data_stream()
        .map_err(|error| std::io::Error::other(error.to_string()));
    let mut reader = StreamReader::new(stream);
    state
        .storage
        .write_encrypted_stream_to_new_directory(
            user_id,
            "upload.zip",
            &mut reader,
            zip_guard.path(),
            state.storage.config.max_upload_bytes,
        )
        .await?;
    let encrypted_zip = state
        .storage
        .load_encrypted_container(user_id, zip_guard.path().to_path_buf())
        .await?
        .ok_or_else(|| AppError::Internal(anyhow::anyhow!("无法读取加密 ZIP 暂存文件")))?;

    let _permit = mutation_lock(&state, user_id).await?;
    let _access = state
        .access_locks
        .write(state.storage.user_root(user_id))
        .await?;
    state.storage.ensure_no_symlinks(&target.full, true).await?;
    if fs::metadata(&target.full)
        .await
        .is_ok_and(|metadata| metadata.is_file())
    {
        return Err(AppError::Conflict("目标路径是一个文件".to_owned()));
    }
    fs::create_dir_all(&target.full).await?;

    let storage = state.storage.clone();
    let overwrite = query.overwrite;
    let crypto_permit = state.storage.crypto_permit().await?;
    let result = tokio::task::spawn_blocking(move || {
        let _crypto_permit = crypto_permit;
        let _zip_guard = zip_guard;
        extract_zip_inner(&storage, user_id, encrypted_zip, &target, overwrite)
    })
    .await;
    let result = result.map_err(|error| AppError::Internal(error.into()))?;
    result.map(Json)
}

async fn move_entry(
    State(state): State<AppState>,
    CurrentUser(user_id): CurrentUser,
    Json(request): Json<TransferRequest>,
) -> AppResult<Json<MessageResponse>> {
    let source = state
        .storage
        .resolve(user_id, Some(&request.source), false)?;
    let destination = state.storage.resolve(user_id, Some(&request.dest), false)?;
    reject_same_or_descendant(&source, &destination)?;
    let _permit = mutation_lock(&state, user_id).await?;
    state.storage.ensure_no_symlinks(&source.full, true).await?;
    state
        .storage
        .ensure_no_symlinks(&destination.full, true)
        .await?;
    let source_node = locate_logical(&state.storage, user_id, &source)
        .await?
        .ok_or_else(|| AppError::NotFound("源文件或目录不存在".to_owned()))?;
    let source_is_directory = source_node.is_directory();
    let _access_hierarchy;
    let _access_files;
    let _access_directory;
    if source_is_directory {
        _access_directory = Some(
            state
                .access_locks
                .write(state.storage.user_root(user_id))
                .await?,
        );
        _access_hierarchy = None;
        _access_files = Vec::new();
    } else {
        let (hierarchy, files) = file_write_guards(
            &state,
            user_id,
            [source.full.clone(), destination.full.clone()],
        )
        .await?;
        _access_directory = None;
        _access_hierarchy = Some(hierarchy);
        _access_files = files;
    }
    let destination_node = locate_logical(&state.storage, user_id, &destination).await?;
    if let Some(node) = &destination_node {
        if !request.overwrite {
            return Err(AppError::Conflict("目标已存在（可覆盖）".to_owned()));
        }
        if source_node.is_directory() || node.is_directory() {
            return Err(AppError::Conflict(
                "目标已存在且涉及目录，无法覆盖".to_owned(),
            ));
        }
    }
    if source_is_directory {
        fs::create_dir_all(parent(&destination.full)?).await?;
        fs::rename(source_node.physical_path(), &destination.full).await?;
    } else if let LogicalNode::Encrypted(file) = &source_node {
        // The manifest stores the original block basename, so a logical rename only needs one
        // directory rename and never decrypts/re-encrypts large content.
        commit_encrypted_directory(
            &state.storage,
            user_id,
            &destination,
            &file.container,
            request.overwrite,
        )
        .await?;
    } else {
        unreachable!("non-directory logical nodes are always encrypted")
    }
    Ok(message(if source_is_directory {
        format!(
            "目录已移动：{} → {}",
            source.normalized, destination.normalized
        )
    } else {
        format!(
            "文件已移动：{} → {}",
            source.normalized, destination.normalized
        )
    }))
}

async fn copy_entry(
    State(state): State<AppState>,
    CurrentUser(user_id): CurrentUser,
    Json(request): Json<TransferRequest>,
) -> AppResult<Json<MessageResponse>> {
    let source = state
        .storage
        .resolve(user_id, Some(&request.source), false)?;
    let destination = state.storage.resolve(user_id, Some(&request.dest), false)?;
    reject_same_or_descendant(&source, &destination)?;
    let _permit = mutation_lock(&state, user_id).await?;
    state.storage.ensure_no_symlinks(&source.full, true).await?;
    state
        .storage
        .ensure_no_symlinks(&destination.full, true)
        .await?;
    let source_node = locate_logical(&state.storage, user_id, &source)
        .await?
        .ok_or_else(|| AppError::NotFound("源文件或目录不存在".to_owned()))?;
    let source_is_directory = source_node.is_directory();
    let _access_hierarchy;
    let _access_files;
    let _access_directory;
    if source_is_directory {
        _access_directory = Some(
            state
                .access_locks
                .write(state.storage.user_root(user_id))
                .await?,
        );
        _access_hierarchy = None;
        _access_files = Vec::new();
    } else {
        let (hierarchy, files) =
            file_write_guards(&state, user_id, [destination.full.clone()]).await?;
        _access_directory = None;
        _access_hierarchy = Some(hierarchy);
        _access_files = files;
    }
    if source_is_directory {
        if locate_logical(&state.storage, user_id, &destination)
            .await?
            .is_some_and(|node| !node.is_directory())
        {
            return Err(AppError::Conflict("目标是一个已存在的文件".to_owned()));
        }
        copy_logical_directory(
            &state.storage,
            user_id,
            &source,
            &destination,
            request.overwrite,
        )
        .await?;
        Ok(message(format!(
            "目录已复制：{} → {}",
            source.normalized, destination.normalized
        )))
    } else {
        let destination_parent = parent(&destination.full)?;
        fs::create_dir_all(destination_parent).await?;
        let temporary = temp_path(destination_parent, "encrypted");
        let mut temporary_guard = TempPathGuard::new_directory(temporary);
        let LogicalNode::Encrypted(file) = source_node else {
            unreachable!("non-directory logical nodes are always encrypted")
        };
        copy_physical_directory(&file.container, temporary_guard.path(), false).await?;
        commit_encrypted_directory(
            &state.storage,
            user_id,
            &destination,
            temporary_guard.path(),
            request.overwrite,
        )
        .await?;
        temporary_guard.disarm();
        Ok(message(format!(
            "文件已复制：{} → {}",
            source.normalized, destination.normalized
        )))
    }
}

async fn delete_entry(
    State(state): State<AppState>,
    CurrentUser(user_id): CurrentUser,
    Query(query): Query<DeleteQuery>,
) -> AppResult<Json<MessageResponse>> {
    let resolved = state
        .storage
        .resolve(user_id, query.path.as_deref(), false)?;
    let _permit = mutation_lock(&state, user_id).await?;
    state
        .storage
        .ensure_no_symlinks(&resolved.full, true)
        .await?;
    let node = locate_logical(&state.storage, user_id, &resolved)
        .await?
        .ok_or_else(|| AppError::NotFound("文件或目录不存在".to_owned()))?;
    let physical = node.physical_path().to_path_buf();
    let _access_hierarchy;
    let _access_files;
    let _access_directory;
    if node.is_directory() {
        _access_directory = Some(
            state
                .access_locks
                .write(state.storage.user_root(user_id))
                .await?,
        );
        _access_hierarchy = None;
        _access_files = Vec::new();
    } else {
        let (hierarchy, files) =
            file_write_guards(&state, user_id, [resolved.full.clone()]).await?;
        _access_directory = None;
        _access_hierarchy = Some(hierarchy);
        _access_files = files;
    }
    if node.is_directory() {
        if query.recursive {
            fs::remove_dir_all(&physical).await?;
        } else {
            match fs::remove_dir(&physical).await {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::DirectoryNotEmpty => {
                    return Err(AppError::Conflict(
                        "目录非空（可加 recursive=true 递归删除）".to_owned(),
                    ));
                }
                Err(error) => return Err(error.into()),
            }
        }
        Ok(message(format!("目录已删除：{}", resolved.normalized)))
    } else {
        fs::remove_dir_all(&physical).await?;
        Ok(message(format!("文件已删除：{}", resolved.normalized)))
    }
}

async fn read_text(
    State(state): State<AppState>,
    CurrentUser(user_id): CurrentUser,
    Query(query): Query<PathQuery>,
) -> AppResult<Json<TextContentResponse>> {
    let resolved = state
        .storage
        .resolve(user_id, query.path.as_deref(), false)?;
    let _hierarchy = state
        .access_locks
        .read(state.storage.user_root(user_id))
        .await?;
    let _file_access = state.access_locks.read(resolved.full.clone()).await?;
    state
        .storage
        .ensure_no_symlinks(&resolved.full, true)
        .await?;
    let node = locate_logical(&state.storage, user_id, &resolved)
        .await?
        .ok_or_else(|| AppError::NotFound("文件不存在".to_owned()))?;
    if node.is_directory() {
        return Err(AppError::Conflict("目标是一个目录".to_owned()));
    }
    let size = node.plain_size();
    if size > state.storage.config.max_text_edit_bytes {
        return Err(AppError::PayloadTooLarge(
            "文件过大，无法在线打开（请下载后查看）".to_owned(),
        ));
    }
    let LogicalNode::Encrypted(file) = node else {
        unreachable!("non-directory logical nodes are always encrypted")
    };
    let bytes = state
        .storage
        .read_encrypted_range(user_id, &file, 0, size as usize)
        .await?;
    let content = String::from_utf8(bytes)
        .map_err(|_| AppError::UnsupportedMedia("不是有效的 UTF-8 文本文件".to_owned()))?;
    Ok(Json(TextContentResponse {
        path: resolved.normalized,
        size,
        content,
    }))
}

async fn save_text(
    State(state): State<AppState>,
    CurrentUser(user_id): CurrentUser,
    Json(request): Json<SaveTextRequest>,
) -> AppResult<Json<UploadResponse>> {
    if request.content.len() as u64 > state.storage.config.max_text_edit_bytes {
        return Err(AppError::PayloadTooLarge("内容过大".to_owned()));
    }
    let resolved = state.storage.resolve(user_id, Some(&request.path), false)?;
    let _permit = mutation_lock(&state, user_id).await?;
    let _access = file_write_guards(&state, user_id, [resolved.full.clone()]).await?;
    state
        .storage
        .ensure_no_symlinks(&resolved.full, true)
        .await?;
    let parent = parent(&resolved.full)?;
    fs::create_dir_all(parent).await?;
    let temporary = temp_path(parent, "encrypted");
    let mut temporary_guard = TempPathGuard::new_directory(temporary);
    let logical_name = resolved
        .full
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| AppError::BadRequest("文件名无效".to_owned()))?;
    let mut bytes = request.content.as_bytes();
    let size = state
        .storage
        .write_encrypted_stream_to_new_directory(
            user_id,
            logical_name,
            &mut bytes,
            temporary_guard.path(),
            state.storage.config.max_text_edit_bytes,
        )
        .await?;
    commit_encrypted_directory(
        &state.storage,
        user_id,
        &resolved,
        temporary_guard.path(),
        true,
    )
    .await?;
    temporary_guard.disarm();
    Ok(Json(UploadResponse {
        path: resolved.normalized,
        size,
    }))
}

async fn read_binary_chunk(
    State(state): State<AppState>,
    CurrentUser(user_id): CurrentUser,
    Query(query): Query<BinaryChunkQuery>,
) -> AppResult<Json<BinaryChunkResponse>> {
    let length = query.length.unwrap_or(DEFAULT_BINARY_CHUNK_BYTES);
    if !(1..=MAX_BINARY_CHUNK_BYTES).contains(&length) {
        return Err(AppError::BadRequest(format!(
            "二进制分页大小必须为 1–{MAX_BINARY_CHUNK_BYTES} 字节"
        )));
    }
    let resolved = state
        .storage
        .resolve(user_id, query.path.as_deref(), false)?;
    let _hierarchy = state
        .access_locks
        .read(state.storage.user_root(user_id))
        .await?;
    let _file_access = state.access_locks.read(resolved.full.clone()).await?;
    state
        .storage
        .ensure_no_symlinks(&resolved.full, true)
        .await?;
    let node = locate_logical(&state.storage, user_id, &resolved)
        .await?
        .ok_or_else(|| AppError::NotFound("文件不存在".to_owned()))?;
    if node.is_directory() {
        return Err(AppError::Conflict("目标不是文件".to_owned()));
    }
    let file_size = node.plain_size();
    if query.offset > file_size {
        return Err(AppError::BadRequest(
            "二进制分页偏移超过文件末尾".to_owned(),
        ));
    }
    let remaining = file_size - query.offset;
    let read_length = usize::try_from(remaining.min(length as u64))
        .map_err(|error| AppError::Internal(error.into()))?;
    let LogicalNode::Encrypted(file) = node else {
        unreachable!("non-directory logical nodes are always encrypted")
    };
    let bytes = state
        .storage
        .read_encrypted_range(user_id, &file, query.offset, read_length)
        .await?;
    Ok(Json(binary_chunk_response(
        resolved.normalized,
        query.offset,
        file_size,
        &bytes,
    )))
}

async fn save_binary_chunk(
    State(state): State<AppState>,
    CurrentUser(user_id): CurrentUser,
    Json(request): Json<SaveBinaryChunkRequest>,
) -> AppResult<Json<BinaryChunkResponse>> {
    if request.expected_sha256.len() != 64
        || !request
            .expected_sha256
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(AppError::BadRequest("二进制分页校验值无效".to_owned()));
    }
    let bytes = STANDARD
        .decode(&request.data_base64)
        .map_err(|_| AppError::BadRequest("二进制分页数据不是有效 Base64".to_owned()))?;
    if bytes.is_empty() || bytes.len() > MAX_BINARY_CHUNK_BYTES {
        return Err(AppError::BadRequest(format!(
            "每次必须保存 1–{MAX_BINARY_CHUNK_BYTES} 字节"
        )));
    }
    let end = request
        .offset
        .checked_add(bytes.len() as u64)
        .ok_or_else(|| AppError::BadRequest("二进制分页范围溢出".to_owned()))?;
    let resolved = state.storage.resolve(user_id, Some(&request.path), false)?;
    let _permit = mutation_lock(&state, user_id).await?;
    let _access = file_write_guards(&state, user_id, [resolved.full.clone()]).await?;
    state
        .storage
        .ensure_no_symlinks(&resolved.full, true)
        .await?;
    let node = locate_logical(&state.storage, user_id, &resolved)
        .await?
        .ok_or_else(|| AppError::NotFound("文件不存在".to_owned()))?;
    if node.is_directory() {
        return Err(AppError::Conflict("目标不是文件".to_owned()));
    }
    let file_size = node.plain_size();
    if end > file_size {
        return Err(AppError::Conflict(
            "文件大小已变化，请重新载入分页".to_owned(),
        ));
    }

    let LogicalNode::Encrypted(file) = &node else {
        unreachable!("non-directory logical nodes are always encrypted")
    };
    let current = state
        .storage
        .read_encrypted_range(user_id, file, request.offset, bytes.len())
        .await?;
    let current_sha256 = sha256_hex(&current);
    if !constant_time_eq::constant_time_eq(
        current_sha256.as_bytes(),
        request.expected_sha256.to_ascii_lowercase().as_bytes(),
    ) {
        return Err(AppError::Conflict(
            "该分页已被其他设备修改，请重新载入后再编辑".to_owned(),
        ));
    }

    let LogicalNode::Encrypted(file) = node else {
        unreachable!("non-directory logical nodes are always encrypted")
    };
    let block_index = request.offset / file.block_size as u64;
    let block_offset = (request.offset % file.block_size as u64) as usize;
    if block_offset + bytes.len() > file.block_size {
        return Err(AppError::BadRequest(
            "一次二进制编辑不能跨越加密块边界，请缩小分页".to_owned(),
        ));
    }
    let mut plaintext = state
        .storage
        .decrypt_block(user_id, &file, block_index)
        .await?;
    plaintext[block_offset..block_offset + bytes.len()].copy_from_slice(&bytes);
    state
        .storage
        .replace_encrypted_block(user_id, &file, block_index, plaintext)
        .await?;
    Ok(Json(binary_chunk_response(
        resolved.normalized,
        request.offset,
        file_size,
        &bytes,
    )))
}

fn binary_chunk_response(
    path: String,
    offset: u64,
    file_size: u64,
    bytes: &[u8],
) -> BinaryChunkResponse {
    BinaryChunkResponse {
        path,
        offset,
        file_size,
        sha256: sha256_hex(bytes),
        data_base64: STANDARD.encode(bytes),
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let digest = Sha256::digest(bytes);
    let mut encoded = String::with_capacity(digest.len() * 2);
    for byte in digest {
        encoded.push(HEX[(byte >> 4) as usize] as char);
        encoded.push(HEX[(byte & 0x0f) as usize] as char);
    }
    encoded
}

async fn download(
    State(state): State<AppState>,
    CurrentUser(user_id): CurrentUser,
    Query(query): Query<PathQuery>,
    headers: HeaderMap,
) -> AppResult<Response> {
    serve(&state, user_id, query.path.as_deref(), false, &headers).await
}

async fn download_ticket(
    State(state): State<AppState>,
    CurrentUser(user_id): CurrentUser,
    Query(query): Query<DownloadTicketQuery>,
) -> AppResult<Json<DownloadTicketResponse>> {
    let target =
        resolve_download(&state.storage, user_id, query.path.as_deref(), query.inline).await?;
    let ticket =
        auth::issue_download_ticket(&state, user_id, target.resolved.normalized, query.inline)
            .await?;
    Ok(Json(DownloadTicketResponse { ticket }))
}

async fn download_by_ticket(
    State(state): State<AppState>,
    Query(query): Query<TicketQuery>,
    headers: HeaderMap,
) -> AppResult<Response> {
    let ticket = query
        .ticket
        .as_deref()
        .ok_or_else(|| AppError::Unauthorized("下载票据无效或已过期".to_owned()))?;
    let claims = auth::validate_download_ticket(&state, ticket)?;
    if !db::token_version_matches(&state.db, claims.sub, claims.ver).await? {
        return Err(AppError::Unauthorized("下载票据无效或已过期".to_owned()));
    }
    serve(
        &state,
        claims.sub,
        Some(&claims.fp),
        claims.dp == "inline",
        &headers,
    )
    .await
}

async fn serve(
    state: &AppState,
    user_id: Uuid,
    path: Option<&str>,
    inline: bool,
    headers: &HeaderMap,
) -> AppResult<Response> {
    let hierarchy_guard = state
        .access_locks
        .read(state.storage.user_root(user_id))
        .await?;
    let target = resolve_download(&state.storage, user_id, path, false).await?;
    if target.node.is_directory() {
        let name = if target.resolved.normalized.is_empty() {
            "root".to_owned()
        } else {
            target
                .resolved
                .full
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("directory")
                .to_owned()
        };
        stream_directory_zip(
            state.storage.clone(),
            user_id,
            target.resolved.full,
            name,
            hierarchy_guard,
            state
                .access_locks
                .write(state.storage.user_snapshot_lock_key(user_id))
                .await?,
        )
        .await
    } else {
        let name = target
            .resolved
            .full
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("download")
            .to_owned();
        let LogicalNode::Encrypted(file) = target.node else {
            unreachable!("non-directory logical nodes are always encrypted")
        };
        let file_guard = state
            .access_locks
            .read(target.resolved.full.clone())
            .await?;
        stream_encrypted_file(
            state.storage.clone(),
            user_id,
            file,
            &name,
            headers,
            inline,
            vec![hierarchy_guard, file_guard],
        )
        .await
    }
}

struct DownloadTarget {
    resolved: ResolvedPath,
    node: LogicalNode,
}

async fn resolve_download(
    storage: &Storage,
    user_id: Uuid,
    path: Option<&str>,
    require_file: bool,
) -> AppResult<DownloadTarget> {
    let resolved = storage.resolve(user_id, path, true)?;
    storage.ensure_no_symlinks(&resolved.full, true).await?;
    let node = locate_logical(storage, user_id, &resolved)
        .await?
        .ok_or_else(|| {
            AppError::NotFound(if require_file {
                "文件不存在".to_owned()
            } else {
                "文件或目录不存在".to_owned()
            })
        })?;
    if require_file && node.is_directory() {
        return Err(AppError::NotFound("文件不存在".to_owned()));
    }
    Ok(DownloadTarget { resolved, node })
}

/// Copy one encrypted container without interpreting its physical block layout.
async fn copy_physical_directory(
    source: &Path,
    destination: &Path,
    overwrite: bool,
) -> AppResult<()> {
    fs::create_dir_all(destination).await?;
    let mut pending = vec![(source.to_path_buf(), destination.to_path_buf())];
    while let Some((source_dir, destination_dir)) = pending.pop() {
        let mut directory = fs::read_dir(source_dir).await?;
        while let Some(entry) = directory.next_entry().await? {
            let file_type = entry.file_type().await?;
            if file_type.is_symlink() {
                continue;
            }
            let target = destination_dir.join(entry.file_name());
            if file_type.is_dir() {
                fs::create_dir_all(&target).await?;
                pending.push((entry.path(), target));
            } else if file_type.is_file() {
                ensure_file_destination(&target, overwrite).await?;
                copy_file_atomic(&entry.path(), &target).await?;
            }
        }
    }
    Ok(())
}

/// Copy a user-visible directory while preserving the logical storage abstraction.
///
/// Encrypted files keep their authenticated physical containers. Ordinary files from the retired
/// plaintext format are deliberately ignored and remain untouched at the source.
async fn copy_logical_directory(
    storage: &Storage,
    user_id: Uuid,
    source: &ResolvedPath,
    destination: &ResolvedPath,
    overwrite: bool,
) -> AppResult<()> {
    fs::create_dir_all(&destination.full).await?;
    let mut pending = vec![(
        source.full.clone(),
        destination.full.clone(),
        destination.normalized.clone(),
    )];

    while let Some((source_dir, destination_dir, destination_normalized)) = pending.pop() {
        let mut directory = fs::read_dir(&source_dir).await?;
        while let Some(entry) = directory.next_entry().await? {
            let file_type = entry.file_type().await?;
            if file_type.is_symlink() {
                continue;
            }
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| AppError::BadRequest("目录包含非 UTF-8 文件名".to_owned()))?;
            if name.starts_with(".nas-upload-") {
                continue;
            }

            if file_type.is_dir()
                && name.ends_with(CONTAINER_SUFFIX)
                && let Some(logical_name) = name.strip_suffix(CONTAINER_SUFFIX)
                && !logical_name.is_empty()
                && let Some(encrypted) = storage
                    .load_encrypted_file(user_id, &source_dir.join(logical_name))
                    .await?
            {
                let resolved =
                    resolve_child(storage, user_id, &destination_normalized, logical_name)?;
                let temporary = temp_path(&destination_dir, "encrypted-copy");
                let mut temporary_guard = TempPathGuard::new_directory(temporary);
                copy_physical_directory(&encrypted.container, temporary_guard.path(), false)
                    .await?;
                commit_encrypted_directory(
                    storage,
                    user_id,
                    &resolved,
                    temporary_guard.path(),
                    overwrite,
                )
                .await?;
                temporary_guard.disarm();
                continue;
            }

            if file_type.is_file() {
                continue;
            }
            if file_type.is_dir() {
                let resolved = resolve_child(storage, user_id, &destination_normalized, &name)?;
                if locate_logical(storage, user_id, &resolved)
                    .await?
                    .is_some_and(|node| !node.is_directory())
                {
                    return Err(AppError::Conflict("复制目录与目标文件同名".to_owned()));
                }
                fs::create_dir_all(&resolved.full).await?;
                pending.push((entry.path(), resolved.full, resolved.normalized));
            }
        }
    }
    Ok(())
}

fn resolve_child(
    storage: &Storage,
    user_id: Uuid,
    parent_normalized: &str,
    name: &str,
) -> AppResult<ResolvedPath> {
    let combined = if parent_normalized.is_empty() {
        name.to_owned()
    } else {
        format!("{parent_normalized}/{name}")
    };
    storage.resolve(user_id, Some(&combined), false)
}

async fn ensure_file_destination(path: &Path, overwrite: bool) -> AppResult<()> {
    if let Ok(metadata) = fs::metadata(path).await {
        if metadata.is_dir() {
            return Err(AppError::Conflict("目标是一个已存在的目录".to_owned()));
        }
        if !overwrite {
            return Err(AppError::Conflict("目标文件已存在（可覆盖）".to_owned()));
        }
    }
    Ok(())
}

fn extract_zip_inner(
    storage: &Storage,
    user_id: Uuid,
    encrypted_zip: EncryptedFile,
    target: &ResolvedPath,
    overwrite: bool,
) -> AppResult<UploadZipResponse> {
    let reader = storage.encrypted_reader_sync(user_id, encrypted_zip);
    let mut archive = zip::ZipArchive::new(reader)
        .map_err(|_| AppError::BadRequest("无效或损坏的 ZIP 压缩包".to_owned()))?;
    if archive.len() > storage.config.max_zip_entries {
        return Err(AppError::BadRequest("压缩包条目数超过上限".to_owned()));
    }

    let mut files = 0;
    let mut directories = 0;
    let mut total_bytes = 0_u64;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|_| AppError::BadRequest("无法读取 ZIP 条目".to_owned()))?;
        if entry
            .unix_mode()
            .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            return Err(AppError::BadRequest("ZIP 中不允许符号链接".to_owned()));
        }
        if entry.compressed_size() > 0
            && entry.size() / entry.compressed_size().max(1) > MAX_ZIP_COMPRESSION_RATIO
        {
            return Err(AppError::BadRequest("ZIP 条目压缩比异常".to_owned()));
        }
        let enclosed = entry
            .enclosed_name()
            .ok_or_else(|| AppError::BadRequest("压缩包内含非法路径".to_owned()))?;
        let entry_relative = enclosed
            .to_string_lossy()
            .replace('\\', "/")
            .trim_matches('/')
            .to_owned();
        if entry_relative.is_empty() {
            continue;
        }
        let combined = if target.normalized.is_empty() {
            entry_relative
        } else {
            format!("{}/{}", target.normalized, entry_relative)
        };
        let resolved = storage.resolve(user_id, Some(&combined), false)?;
        storage.ensure_no_symlinks_sync(&resolved.full, true)?;
        let is_directory = entry.is_dir();
        if is_directory {
            if locate_logical_sync(storage, user_id, &resolved)?
                .is_some_and(|node| !node.is_directory())
            {
                return Err(AppError::Conflict("ZIP 目录与已有文件同名".to_owned()));
            }
            std::fs::create_dir_all(&resolved.full)?;
            directories += 1;
            continue;
        }
        let projected_total = total_bytes
            .checked_add(entry.size())
            .ok_or_else(|| AppError::PayloadTooLarge("解压数据过大".to_owned()))?;
        if projected_total > storage.config.max_upload_bytes {
            return Err(AppError::PayloadTooLarge(
                "解压后总大小超过允许上限".to_owned(),
            ));
        }
        let destination_parent = parent(&resolved.full)?;
        std::fs::create_dir_all(destination_parent)?;
        let temporary = temp_path(destination_parent, "unzip-encrypted");
        let mut temporary_guard = TempPathGuard::new_directory(temporary);
        let logical_name = resolved
            .full
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| AppError::BadRequest("ZIP 文件名无效".to_owned()))?;
        let written = storage.write_encrypted_reader_to_new_directory_sync(
            user_id,
            logical_name,
            &mut entry,
            temporary_guard.path(),
            storage.config.max_upload_bytes - total_bytes,
        )?;
        commit_encrypted_directory_sync(
            storage,
            user_id,
            &resolved,
            temporary_guard.path(),
            overwrite,
        )?;
        temporary_guard.disarm();
        total_bytes = total_bytes
            .checked_add(written)
            .ok_or_else(|| AppError::PayloadTooLarge("解压数据过大".to_owned()))?;
        files += 1;
    }
    Ok(UploadZipResponse {
        path: target.normalized.clone(),
        files,
        directories,
        total_bytes,
    })
}

/// A node that is addressable through the public file API.
///
/// Ordinary on-disk files are deliberately absent: retaining them on disk is a data-preservation
/// policy, not a readable compatibility format. Async and sync lookup must keep identical
/// precedence rules.
enum LogicalNode {
    Directory { physical: PathBuf },
    Encrypted(EncryptedFile),
}

impl LogicalNode {
    fn is_directory(&self) -> bool {
        matches!(self, Self::Directory { .. })
    }

    fn plain_size(&self) -> u64 {
        match self {
            Self::Directory { .. } => 0,
            Self::Encrypted(file) => file.plain_size,
        }
    }

    fn physical_path(&self) -> &Path {
        match self {
            Self::Directory { physical, .. } => physical,
            Self::Encrypted(file) => &file.container,
        }
    }
}

async fn locate_logical(
    storage: &Storage,
    user_id: Uuid,
    resolved: &ResolvedPath,
) -> AppResult<Option<LogicalNode>> {
    let encrypted = storage.load_encrypted_file(user_id, &resolved.full).await?;
    let direct = match fs::symlink_metadata(&resolved.full).await {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            return Err(AppError::NotFound("文件或目录不存在".to_owned()));
        }
        Ok(metadata) => Some(metadata),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    if encrypted.is_some() && direct.as_ref().is_some_and(std::fs::Metadata::is_dir) {
        return Err(AppError::Conflict(format!(
            "存储中同时存在同名文件与目录：{}",
            resolved.normalized
        )));
    }
    if let Some(file) = encrypted {
        return Ok(Some(LogicalNode::Encrypted(file)));
    }
    let Some(metadata) = direct else {
        return Ok(None);
    };
    if metadata.is_dir() {
        // A valid encrypted container is an implementation detail and can only be addressed by
        // its logical name without `.dir`.
        if resolved.full.join(MANIFEST_NAME).exists() {
            return Err(AppError::NotFound("文件或目录不存在".to_owned()));
        }
        Ok(Some(LogicalNode::Directory {
            physical: resolved.full.clone(),
        }))
    } else {
        Ok(None)
    }
}

async fn commit_encrypted_directory(
    storage: &Storage,
    user_id: Uuid,
    resolved: &ResolvedPath,
    staged: &Path,
    overwrite: bool,
) -> AppResult<()> {
    let existing = locate_logical(storage, user_id, resolved).await?;
    if existing.as_ref().is_some_and(LogicalNode::is_directory) {
        return Err(AppError::Conflict("目标路径是一个目录".to_owned()));
    }
    if existing.is_some() && !overwrite {
        return Err(AppError::Conflict(
            "文件已存在（可加 overwrite=true 覆盖）".to_owned(),
        ));
    }
    let destination = storage.encrypted_container_path(&resolved.full)?;
    if existing.is_none() && fs::symlink_metadata(&destination).await.is_ok() {
        return Err(AppError::Conflict(
            "加密文件块目录与已有目录冲突".to_owned(),
        ));
    }
    fs::create_dir_all(parent(&destination)?).await?;

    let mut backup = None;
    if let Some(existing) = existing {
        let old_path = existing.physical_path().to_path_buf();
        let backup_path = temp_path(parent(&old_path)?, "replaced");
        let physical_is_directory = fs::metadata(&old_path).await?.is_dir();
        fs::rename(&old_path, &backup_path).await?;
        backup = Some((backup_path, old_path, physical_is_directory));
    }
    if let Err(error) = fs::rename(staged, &destination).await {
        if let Some((backup_path, old_path, _)) = &backup
            && let Err(rollback_error) = fs::rename(backup_path, old_path).await
        {
            tracing::error!(%rollback_error, "恢复被覆盖文件失败");
        }
        return Err(error.into());
    }
    if let Some((backup_path, _, physical_is_directory)) = backup {
        let cleanup = if physical_is_directory {
            fs::remove_dir_all(&backup_path).await
        } else {
            fs::remove_file(&backup_path).await
        };
        if let Err(error) = cleanup {
            tracing::warn!(path = %backup_path.display(), %error, "清理已替换文件失败");
        }
    }
    Ok(())
}

fn locate_logical_sync(
    storage: &Storage,
    user_id: Uuid,
    resolved: &ResolvedPath,
) -> AppResult<Option<LogicalNode>> {
    let encrypted = storage.load_encrypted_file_sync(user_id, &resolved.full)?;
    let direct = match std::fs::symlink_metadata(&resolved.full) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            return Err(AppError::NotFound("文件或目录不存在".to_owned()));
        }
        Ok(metadata) => Some(metadata),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    if encrypted.is_some() && direct.as_ref().is_some_and(std::fs::Metadata::is_dir) {
        return Err(AppError::Conflict(format!(
            "存储中同时存在同名文件与目录：{}",
            resolved.normalized
        )));
    }
    if let Some(file) = encrypted {
        return Ok(Some(LogicalNode::Encrypted(file)));
    }
    let Some(metadata) = direct else {
        return Ok(None);
    };
    if metadata.is_dir() {
        if resolved.full.join(MANIFEST_NAME).exists() {
            return Err(AppError::NotFound("文件或目录不存在".to_owned()));
        }
        Ok(Some(LogicalNode::Directory {
            physical: resolved.full.clone(),
        }))
    } else {
        Ok(None)
    }
}

fn commit_encrypted_directory_sync(
    storage: &Storage,
    user_id: Uuid,
    resolved: &ResolvedPath,
    staged: &Path,
    overwrite: bool,
) -> AppResult<()> {
    let existing = locate_logical_sync(storage, user_id, resolved)?;
    if existing.as_ref().is_some_and(LogicalNode::is_directory) {
        return Err(AppError::Conflict("目标路径是一个目录".to_owned()));
    }
    if existing.is_some() && !overwrite {
        return Err(AppError::Conflict(
            "文件已存在（可加 overwrite=true 覆盖）".to_owned(),
        ));
    }
    let destination = storage.encrypted_container_path(&resolved.full)?;
    if existing.is_none() && std::fs::symlink_metadata(&destination).is_ok() {
        return Err(AppError::Conflict(
            "加密文件块目录与已有目录冲突".to_owned(),
        ));
    }
    std::fs::create_dir_all(parent(&destination)?)?;
    let mut backup = None;
    if let Some(existing) = existing {
        let old_path = existing.physical_path().to_path_buf();
        let physical_is_directory = std::fs::metadata(&old_path)?.is_dir();
        let backup_path = temp_path(parent(&old_path)?, "replaced");
        std::fs::rename(&old_path, &backup_path)?;
        backup = Some((backup_path, old_path, physical_is_directory));
    }
    if let Err(error) = std::fs::rename(staged, &destination) {
        if let Some((backup_path, old_path, _)) = &backup
            && let Err(rollback_error) = std::fs::rename(backup_path, old_path)
        {
            tracing::error!(%rollback_error, "恢复被覆盖文件失败");
        }
        return Err(error.into());
    }
    if let Some((backup_path, _, physical_is_directory)) = backup {
        let cleanup = if physical_is_directory {
            std::fs::remove_dir_all(&backup_path)
        } else {
            std::fs::remove_file(&backup_path)
        };
        if let Err(error) = cleanup {
            tracing::warn!(path = %backup_path.display(), %error, "清理已替换文件失败");
        }
    }
    Ok(())
}

async fn mutation_lock(
    state: &AppState,
    user_id: Uuid,
) -> AppResult<tokio::sync::OwnedSemaphorePermit> {
    let permit = state
        .path_locks
        .acquire(state.storage.user_root(user_id))
        .await?;
    if db::find_user_by_id(&state.db, user_id).await?.is_none() {
        return Err(AppError::Unauthorized("账户已不存在".to_owned()));
    }
    Ok(permit)
}

async fn file_write_guards(
    state: &AppState,
    user_id: Uuid,
    paths: impl IntoIterator<Item = PathBuf>,
) -> AppResult<(
    Vec<OwnedRwLockReadGuard<()>>,
    Vec<OwnedRwLockWriteGuard<()>>,
)> {
    let hierarchy = state
        .access_locks
        .read(state.storage.user_root(user_id))
        .await?;
    let snapshot = state
        .access_locks
        .read(state.storage.user_snapshot_lock_key(user_id))
        .await?;
    let mut paths: Vec<_> = paths.into_iter().collect();
    paths.sort();
    paths.dedup();
    let mut entries = Vec::with_capacity(paths.len());
    for path in paths {
        entries.push(state.access_locks.write(path).await?);
    }
    Ok((vec![hierarchy, snapshot], entries))
}

/// 在很短的锁区间内创建并复查用户暂存根，随后允许请求体并行写入该目录。
async fn prepare_upload_staging(state: &AppState, user_id: Uuid) -> AppResult<std::path::PathBuf> {
    let user_root = state.storage.user_root(user_id);
    let _permit = mutation_lock(state, user_id).await?;
    state.storage.ensure_no_symlinks(&user_root, true).await?;
    fs::create_dir_all(&user_root).await?;
    state.storage.ensure_no_symlinks(&user_root, false).await?;
    Ok(user_root)
}

fn reject_same_or_descendant(source: &ResolvedPath, destination: &ResolvedPath) -> AppResult<()> {
    if source.normalized == destination.normalized {
        return Err(AppError::BadRequest("源与目标相同".to_owned()));
    }
    if destination
        .normalized
        .strip_prefix(&source.normalized)
        .is_some_and(|suffix| suffix.starts_with('/'))
    {
        return Err(AppError::BadRequest(
            "不能把目录移动或复制到自身的子目录内".to_owned(),
        ));
    }
    Ok(())
}

fn reject_declared_too_large(headers: &HeaderMap, limit: u64) -> AppResult<()> {
    if headers
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .is_some_and(|length| length > limit)
    {
        return Err(AppError::PayloadTooLarge(
            "请求体超过允许的最大大小".to_owned(),
        ));
    }
    Ok(())
}

fn parent(path: &Path) -> AppResult<&Path> {
    path.parent()
        .ok_or_else(|| AppError::BadRequest("目标路径没有父目录".to_owned()))
}

fn message(message: String) -> Json<MessageResponse> {
    Json(MessageResponse { message })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{StorageConfig, StorageMasterKey};

    fn test_storage(root: PathBuf) -> Storage {
        Storage::new(StorageConfig {
            root,
            max_upload_bytes: 16 * 1024 * 1024,
            max_zip_entries: 100,
            max_relative_path_chars: 2048,
            max_text_edit_bytes: 1024 * 1024,
            block_size: 1024,
            crypto_parallelism: 2,
            master_key: StorageMasterKey::from_bytes([9_u8; 32]),
        })
        .unwrap()
    }

    #[test]
    fn binary_page_hash_uses_lowercase_sha256() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn binary_page_response_round_trips_base64() {
        let response =
            binary_chunk_response("sample.bin".to_owned(), 4096, 8192, &[0, 1, 254, 255]);
        assert_eq!(response.offset, 4096);
        assert_eq!(response.file_size, 8192);
        assert_eq!(
            STANDARD.decode(response.data_base64).unwrap(),
            [0, 1, 254, 255]
        );
    }

    #[tokio::test]
    async fn directory_copy_ignores_plaintext_without_modifying_sources() {
        let temporary_root = tempfile::tempdir().unwrap();
        let storage = test_storage(temporary_root.path().to_path_buf());
        let user_id = Uuid::new_v4();
        let source = storage.resolve(user_id, Some("source"), false).unwrap();
        let destination = storage
            .resolve(user_id, Some("destination"), false)
            .unwrap();
        fs::create_dir_all(&source.full).await.unwrap();

        let legacy_bytes = b"legacy plaintext remains untouched";
        let legacy_source = source.full.join("legacy.txt");
        fs::write(&legacy_source, legacy_bytes).await.unwrap();

        let encrypted_source = source.full.join("already.bin");
        let staged = source.full.join(".nas-upload-test.encrypted");
        let encrypted_bytes = b"already encrypted";
        let mut encrypted_input = encrypted_bytes.as_slice();
        storage
            .write_encrypted_stream_to_new_directory(
                user_id,
                "already.bin",
                &mut encrypted_input,
                &staged,
                1024,
            )
            .await
            .unwrap();
        fs::rename(
            &staged,
            storage.encrypted_container_path(&encrypted_source).unwrap(),
        )
        .await
        .unwrap();

        copy_logical_directory(&storage, user_id, &source, &destination, false)
            .await
            .unwrap();

        assert_eq!(fs::read(&legacy_source).await.unwrap(), legacy_bytes);
        assert!(!destination.full.join("legacy.txt").exists());
        assert!(
            storage
                .load_encrypted_file(user_id, &destination.full.join("legacy.txt"))
                .await
                .unwrap()
                .is_none()
        );

        let encrypted_copy = storage
            .load_encrypted_file(user_id, &destination.full.join("already.bin"))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            storage
                .read_encrypted_range(user_id, &encrypted_copy, 0, encrypted_bytes.len())
                .await
                .unwrap(),
            encrypted_bytes
        );
    }

    #[tokio::test]
    async fn plaintext_is_hidden_and_same_name_encrypted_file_wins_without_deletion() {
        let temporary_root = tempfile::tempdir().unwrap();
        let storage = test_storage(temporary_root.path().to_path_buf());
        let user_id = Uuid::new_v4();
        let resolved = storage
            .resolve(user_id, Some("same-name.bin"), false)
            .unwrap();
        fs::create_dir_all(storage.user_root(user_id))
            .await
            .unwrap();
        fs::write(&resolved.full, b"retained but hidden plaintext")
            .await
            .unwrap();
        assert!(
            locate_logical(&storage, user_id, &resolved)
                .await
                .unwrap()
                .is_none()
        );

        let staged = storage
            .user_root(user_id)
            .join(".nas-upload-test.encrypted");
        let mut encrypted_input = b"visible encrypted data".as_slice();
        storage
            .write_encrypted_stream_to_new_directory(
                user_id,
                "same-name.bin",
                &mut encrypted_input,
                &staged,
                1024,
            )
            .await
            .unwrap();
        fs::rename(
            &staged,
            storage.encrypted_container_path(&resolved.full).unwrap(),
        )
        .await
        .unwrap();

        assert!(matches!(
            locate_logical(&storage, user_id, &resolved).await.unwrap(),
            Some(LogicalNode::Encrypted(_))
        ));
        assert_eq!(
            fs::read(&resolved.full).await.unwrap(),
            b"retained but hidden plaintext"
        );
    }
}
