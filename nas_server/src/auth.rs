//! 认证、JWT、刷新令牌轮换和邮箱验证码流程。
//!
//! Access Token 使用短有效期 HMAC JWT；Refresh Token 仅以 SHA-256 摘要入库并在每次
//! 刷新时轮换。所有签发会话的入口最终汇入 `issue_auth_response`，以保持撤销语义一致。

use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{
    Json, Router,
    extract::{ConnectInfo, FromRequestParts, State},
    http::{header::AUTHORIZATION, request::Parts},
    routing::{delete, post},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use chrono::{Duration as ChronoDuration, Utc};
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    AppState, db,
    error::{AppError, AppResult},
    models::{
        AuthResponse, ChallengeResponse, ChangeEmailRequest, DeleteAccountRequest, LoginRequest,
        LogoutRequest, MessageResponse, RefreshRequest, RegisterRequest, RequestEmailChangeCode,
        RequestEmailCode, ResetPasswordRequest, User, VerifyLoginRequest,
    },
    verification::{self, ChallengeDecision, VerificationPurpose},
};

const BCRYPT_COST: u32 = 12;
const MIN_PASSWORD_BYTES: usize = 8;
const MAX_PASSWORD_BYTES: usize = 72;
const MAX_EMAIL_LENGTH: usize = 254;
const MAX_FULL_NAME_LENGTH: usize = 50;
const DOWNLOAD_AUDIENCE: &str = "download";
// 固定 dummy 口令的 cost=12 BCrypt 哈希；只用于不存在用户的等时校验。
const DUMMY_HASH: &str = "$2b$12$N9qo8uLOickgx2ZMRZoMyeIjZAgcfl7p92ldGxad68LJZdL17lhWy";

#[derive(Clone, Default)]
pub struct AuthRateLimiter {
    windows: Arc<Mutex<HashMap<IpAddr, RateWindow>>>,
}

#[derive(Clone, Copy)]
struct RateWindow {
    started: Instant,
    count: u32,
}

impl AuthRateLimiter {
    fn check(&self, ip: IpAddr) -> AppResult<()> {
        let now = Instant::now();
        let mut windows = self
            .windows
            .lock()
            .map_err(|_| AppError::Internal(anyhow::anyhow!("认证限流器互斥锁已损坏")))?;
        if windows.len() > 4096 {
            windows
                .retain(|_, window| now.duration_since(window.started) < Duration::from_secs(60));
        }

        let window = windows.entry(ip).or_insert(RateWindow {
            started: now,
            count: 0,
        });
        if now.duration_since(window.started) >= Duration::from_secs(60) {
            *window = RateWindow {
                started: now,
                count: 0,
            };
        }
        if window.count >= 10 {
            return Err(AppError::TooManyRequests(
                "请求过于频繁，请稍后再试".to_owned(),
            ));
        }
        window.count += 1;
        Ok(())
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct AccessClaims {
    sub: Uuid,
    email: String,
    name: String,
    jti: Uuid,
    iss: String,
    aud: String,
    iat: i64,
    nbf: i64,
    exp: i64,
    ver: i32,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DownloadClaims {
    pub sub: Uuid,
    pub fp: String,
    pub dp: String,
    pub ver: i32,
    iss: String,
    aud: String,
    iat: i64,
    nbf: i64,
    exp: i64,
}

#[derive(Clone, Copy, Debug)]
pub struct CurrentUser(pub Uuid);

impl FromRequestParts<AppState> for CurrentUser {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let value = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .ok_or_else(|| AppError::Unauthorized("未认证".to_owned()))?;

        let mut validation = Validation::new(Algorithm::HS256);
        validation.set_issuer(&[&state.config.jwt.issuer]);
        validation.set_audience(&[&state.config.jwt.audience]);
        validation.leeway = 0;
        let token = decode::<AccessClaims>(
            value,
            &DecodingKey::from_secret(state.config.jwt.key.as_bytes()),
            &validation,
        )
        .map_err(|_| AppError::Unauthorized("未认证".to_owned()))?;
        if !db::token_version_matches(&state.db, token.claims.sub, token.claims.ver).await? {
            return Err(AppError::Unauthorized("登录已失效，请重新登录".to_owned()));
        }
        Ok(Self(token.claims.sub))
    }
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/auth/register/code", post(request_register_code))
        .route("/api/auth/register", post(register))
        .route("/api/auth/login", post(login))
        .route("/api/auth/login/verify", post(verify_login))
        .route("/api/auth/password/forgot", post(request_password_reset))
        .route("/api/auth/password/reset", post(reset_password))
        .route("/api/auth/email/change/code", post(request_email_change))
        .route("/api/auth/email/change", post(change_email))
        .route("/api/auth/refresh", post(refresh))
        .route("/api/auth/logout", post(logout))
        .route("/api/auth/logout-all", post(logout_all))
        .route("/api/auth/account", delete(delete_account))
        .layer(axum::extract::DefaultBodyLimit::max(32 * 1024))
}

async fn request_register_code(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Json(request): Json<RequestEmailCode>,
) -> AppResult<Json<ChallengeResponse>> {
    state.auth_limiter.check(peer.ip())?;
    let email = normalize_and_validate_email(&request.email)?;
    let user_id = db::find_user_by_email(&state.db, &email)
        .await?
        .map(|user| user.id);
    let issued =
        verification::issue(&state, &email, VerificationPurpose::Register, user_id).await?;
    Ok(Json(challenge_response(&state, issued, "验证码已发送")))
}

async fn register(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Json(mut request): Json<RegisterRequest>,
) -> AppResult<Json<AuthResponse>> {
    state.auth_limiter.check(peer.ip())?;
    let email = normalize_and_validate_email(&request.email)?;
    validate_password(&request.password)?;
    if !constant_time_eq::constant_time_eq(
        request.password.as_bytes(),
        request.confirm_password.as_bytes(),
    ) {
        return Err(AppError::BadRequest("两次密码不一致".to_owned()));
    }

    let full_name = request
        .full_name
        .take()
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty());
    if full_name
        .as_ref()
        .is_some_and(|name| name.chars().count() > MAX_FULL_NAME_LENGTH)
    {
        return Err(AppError::BadRequest(format!(
            "姓名长度不能超过 {MAX_FULL_NAME_LENGTH} 个字符"
        )));
    }
    let (mut transaction, challenge) = begin_verified_challenge(
        &state,
        request.challenge_id,
        VerificationPurpose::Register,
        &request.verification_code,
    )
    .await?;
    if challenge.email != email || challenge.user_id.is_some() {
        transaction.commit().await?;
        return Err(invalid_verification());
    }

    let password_hash = hash_password(std::mem::take(&mut request.password)).await?;

    let user = User {
        id: Uuid::new_v4(),
        email,
        password_hash,
        full_name,
        token_version: 0,
        created_at: Utc::now(),
    };
    if let Err(error) = db::insert_user(&mut transaction, &user).await {
        if error
            .as_database_error()
            .and_then(|error| error.code())
            .is_some_and(|code| code == "23505")
        {
            return Err(AppError::Conflict("该邮箱已被注册".to_owned()));
        }
        return Err(error.into());
    }
    verification::consume(&mut transaction, challenge.id).await?;
    let response = issue_auth_response(&state, &mut transaction, &user).await?;
    transaction.commit().await?;
    Ok(Json(response))
}

async fn login(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Json(mut request): Json<LoginRequest>,
) -> AppResult<Json<ChallengeResponse>> {
    state.auth_limiter.check(peer.ip())?;
    let email = request.email.trim().to_lowercase();
    let user = if email.is_empty() {
        None
    } else {
        db::find_user_by_email(&state.db, &email).await?
    };
    let hash = user
        .as_ref()
        .map(|user| String::from_utf8_lossy(&user.password_hash).into_owned())
        .unwrap_or_else(|| DUMMY_HASH.to_owned());
    let valid = verify_password(std::mem::take(&mut request.password), hash).await?;
    let user = user
        .filter(|_| valid)
        .ok_or_else(|| AppError::Unauthorized("邮箱或密码错误".to_owned()))?;

    let issued = verification::issue(
        &state,
        &user.email,
        VerificationPurpose::Login,
        Some(user.id),
    )
    .await?;
    Ok(Json(challenge_response(&state, issued, "登录验证码已发送")))
}

async fn verify_login(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Json(request): Json<VerifyLoginRequest>,
) -> AppResult<Json<AuthResponse>> {
    state.auth_limiter.check(peer.ip())?;
    let (mut transaction, challenge) = begin_verified_challenge(
        &state,
        request.challenge_id,
        VerificationPurpose::Login,
        &request.verification_code,
    )
    .await?;
    let user_id = challenge.user_id.ok_or_else(invalid_verification)?;
    let user = db::find_user_by_id_in_transaction(&mut transaction, user_id)
        .await?
        .ok_or_else(invalid_verification)?;
    verification::consume(&mut transaction, challenge.id).await?;
    let response = issue_auth_response(&state, &mut transaction, &user).await?;
    transaction.commit().await?;
    Ok(Json(response))
}

async fn request_password_reset(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Json(request): Json<RequestEmailCode>,
) -> AppResult<Json<ChallengeResponse>> {
    state.auth_limiter.check(peer.ip())?;
    let email = normalize_and_validate_email(&request.email)?;
    let user_id = db::find_user_by_email(&state.db, &email)
        .await?
        .map(|user| user.id);
    let issued =
        verification::issue(&state, &email, VerificationPurpose::PasswordReset, user_id).await?;
    Ok(Json(challenge_response(
        &state,
        issued,
        "如果该邮箱可用于重置密码，验证码已发送",
    )))
}

async fn reset_password(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Json(mut request): Json<ResetPasswordRequest>,
) -> AppResult<Json<MessageResponse>> {
    state.auth_limiter.check(peer.ip())?;
    validate_password(&request.new_password)?;
    if !constant_time_eq::constant_time_eq(
        request.new_password.as_bytes(),
        request.confirm_password.as_bytes(),
    ) {
        return Err(AppError::BadRequest("两次密码不一致".to_owned()));
    }

    let (mut transaction, challenge) = begin_verified_challenge(
        &state,
        request.challenge_id,
        VerificationPurpose::PasswordReset,
        &request.verification_code,
    )
    .await?;
    if let Some(user_id) = challenge.user_id {
        let password_hash = hash_password(std::mem::take(&mut request.new_password)).await?;
        db::update_password(&mut transaction, user_id, &password_hash).await?;
        db::revoke_all_tokens(&mut transaction, user_id).await?;
        db::invalidate_user_verification_challenges(&mut transaction, user_id, Utc::now()).await?;
    }
    verification::consume(&mut transaction, challenge.id).await?;
    transaction.commit().await?;
    Ok(Json(MessageResponse {
        message: "密码已重置，请重新登录".to_owned(),
    }))
}

async fn request_email_change(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    CurrentUser(user_id): CurrentUser,
    Json(mut request): Json<RequestEmailChangeCode>,
) -> AppResult<Json<ChallengeResponse>> {
    state.auth_limiter.check(peer.ip())?;
    let new_email = normalize_and_validate_email(&request.new_email)?;
    let user = db::find_user_by_id(&state.db, user_id)
        .await?
        .ok_or_else(|| AppError::Unauthorized("未认证".to_owned()))?;
    if user.email == new_email {
        return Err(AppError::BadRequest("新邮箱不能与当前邮箱相同".to_owned()));
    }
    if db::email_exists(&state.db, &new_email).await? {
        return Err(AppError::Conflict("该邮箱已被使用".to_owned()));
    }
    let hash = String::from_utf8_lossy(&user.password_hash).into_owned();
    if !verify_password(std::mem::take(&mut request.current_password), hash).await? {
        return Err(AppError::BadRequest("当前密码错误".to_owned()));
    }
    let issued = verification::issue(
        &state,
        &new_email,
        VerificationPurpose::EmailChange,
        Some(user_id),
    )
    .await?;
    Ok(Json(challenge_response(
        &state,
        issued,
        "新邮箱验证码已发送",
    )))
}

async fn change_email(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    CurrentUser(user_id): CurrentUser,
    Json(request): Json<ChangeEmailRequest>,
) -> AppResult<Json<AuthResponse>> {
    state.auth_limiter.check(peer.ip())?;
    let (mut transaction, challenge) = begin_verified_challenge(
        &state,
        request.challenge_id,
        VerificationPurpose::EmailChange,
        &request.verification_code,
    )
    .await?;
    if challenge.user_id != Some(user_id) {
        transaction.commit().await?;
        return Err(invalid_verification());
    }
    let mut user = db::find_user_by_id_in_transaction(&mut transaction, user_id)
        .await?
        .ok_or_else(|| AppError::Unauthorized("未认证".to_owned()))?;
    match db::update_email(&mut transaction, user_id, &challenge.email).await {
        Ok(token_version) => user.token_version = token_version,
        Err(error)
            if error
                .as_database_error()
                .and_then(|error| error.code())
                .is_some_and(|code| code == "23505") =>
        {
            return Err(AppError::Conflict("该邮箱已被使用".to_owned()));
        }
        Err(error) => return Err(error.into()),
    }
    user.email = challenge.email;
    db::revoke_all_tokens(&mut transaction, user_id).await?;
    db::invalidate_user_verification_challenges(&mut transaction, user_id, Utc::now()).await?;
    verification::consume(&mut transaction, challenge.id).await?;
    let response = issue_auth_response(&state, &mut transaction, &user).await?;
    transaction.commit().await?;
    Ok(Json(response))
}

async fn refresh(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Json(request): Json<RefreshRequest>,
) -> AppResult<Json<AuthResponse>> {
    state.auth_limiter.check(peer.ip())?;
    if request.refresh_token.trim().is_empty() {
        return Err(invalid_refresh());
    }

    let hash = hash_refresh_token(&request.refresh_token);
    let mut transaction = state.db.begin().await?;
    let stored = db::lock_refresh_token(&mut transaction, &hash)
        .await?
        .ok_or_else(invalid_refresh)?;
    if stored.expires_at <= Utc::now() {
        transaction.rollback().await?;
        return Err(invalid_refresh());
    }
    if stored.is_revoked || stored.issued_token_version != stored.current_token_version {
        db::revoke_all_tokens(&mut transaction, stored.user_id).await?;
        db::bump_token_version(&mut transaction, stored.user_id).await?;
        db::invalidate_user_verification_challenges(&mut transaction, stored.user_id, Utc::now())
            .await?;
        transaction.commit().await?;
        return Err(invalid_refresh());
    }

    let token_id = stored.token_id;
    let user = stored.into_user();
    db::revoke_token(&mut transaction, token_id).await?;
    let response = issue_auth_response(&state, &mut transaction, &user).await?;
    transaction.commit().await?;
    Ok(Json(response))
}

async fn logout(
    State(state): State<AppState>,
    CurrentUser(user_id): CurrentUser,
    Json(request): Json<LogoutRequest>,
) -> AppResult<Json<MessageResponse>> {
    if !request.refresh_token.trim().is_empty() {
        db::revoke_owned_token(
            &state.db,
            user_id,
            &hash_refresh_token(&request.refresh_token),
        )
        .await?;
    }
    Ok(Json(MessageResponse {
        message: "已登出".to_owned(),
    }))
}

async fn logout_all(
    State(state): State<AppState>,
    CurrentUser(user_id): CurrentUser,
) -> AppResult<Json<MessageResponse>> {
    let mut transaction = state.db.begin().await?;
    db::revoke_all_tokens(&mut transaction, user_id).await?;
    db::bump_token_version(&mut transaction, user_id).await?;
    db::invalidate_user_verification_challenges(&mut transaction, user_id, Utc::now()).await?;
    transaction.commit().await?;
    Ok(Json(MessageResponse {
        message: "已登出所有设备".to_owned(),
    }))
}

/// 永久删除当前账户。路径锁阻止写操作在删除期间提交；数据库行锁则使密码校验、
/// 级联删除令牌/挑战和账户删除处于同一事务。磁盘数据先同步删除，任何失败都会保留
/// 数据库账户以便用户重试，而不会出现账户已消失但文件仍可寻址的状态。
async fn delete_account(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    CurrentUser(user_id): CurrentUser,
    Json(mut request): Json<DeleteAccountRequest>,
) -> AppResult<Json<MessageResponse>> {
    state.auth_limiter.check(peer.ip())?;
    let user_root = state.storage.user_root(user_id);
    let _permit = state.path_locks.acquire(user_root.clone()).await?;
    let _access = state.access_locks.write(user_root.clone()).await?;
    let mut transaction = state.db.begin().await?;
    let user = db::lock_user_by_id(&mut transaction, user_id)
        .await?
        .ok_or_else(|| AppError::Unauthorized("未认证".to_owned()))?;
    let hash = String::from_utf8_lossy(&user.password_hash).into_owned();
    if !verify_password(std::mem::take(&mut request.current_password), hash).await? {
        transaction.rollback().await?;
        return Err(AppError::BadRequest("当前密码错误".to_owned()));
    }

    state.storage.ensure_no_symlinks(&user_root, true).await?;
    match tokio::fs::symlink_metadata(&user_root).await {
        Ok(metadata) if metadata.is_dir() => tokio::fs::remove_dir_all(&user_root).await?,
        Ok(_) => {
            transaction.rollback().await?;
            return Err(AppError::Conflict(
                "用户存储根不是目录，已拒绝删除".to_owned(),
            ));
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }

    if !db::delete_user(&mut transaction, user_id).await? {
        transaction.rollback().await?;
        return Err(AppError::Unauthorized("未认证".to_owned()));
    }
    transaction.commit().await?;
    Ok(Json(MessageResponse {
        message: "账户及其全部数据已永久删除".to_owned(),
    }))
}

async fn issue_auth_response(
    state: &AppState,
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user: &User,
) -> AppResult<AuthResponse> {
    let now = Utc::now();
    let expires_at = now + ChronoDuration::minutes(state.config.jwt.access_token_minutes);
    let claims = AccessClaims {
        sub: user.id,
        email: user.email.clone(),
        name: user.full_name.clone().unwrap_or_default(),
        jti: Uuid::new_v4(),
        iss: state.config.jwt.issuer.clone(),
        aud: state.config.jwt.audience.clone(),
        iat: now.timestamp(),
        nbf: now.timestamp(),
        exp: expires_at.timestamp(),
        ver: user.token_version,
    };
    let access_token = encode_jwt(state, &claims)?;

    let refresh_token = generate_refresh_token()?;
    db::insert_refresh_token(
        transaction,
        Uuid::new_v4(),
        &hash_refresh_token(&refresh_token),
        user.id,
        user.token_version,
        now + ChronoDuration::days(state.config.jwt.refresh_token_days),
    )
    .await?;

    Ok(AuthResponse {
        access_token,
        refresh_token,
        expires_at,
        email: user.email.clone(),
    })
}

pub async fn issue_download_ticket(
    state: &AppState,
    user_id: Uuid,
    path: String,
    inline: bool,
) -> AppResult<String> {
    let now = Utc::now();
    let user = db::find_user_by_id(&state.db, user_id)
        .await?
        .ok_or_else(|| AppError::Unauthorized("未认证".to_owned()))?;
    let claims = DownloadClaims {
        sub: user_id,
        fp: path,
        dp: if inline { "inline" } else { "attachment" }.to_owned(),
        ver: user.token_version,
        iss: state.config.jwt.issuer.clone(),
        aud: DOWNLOAD_AUDIENCE.to_owned(),
        iat: now.timestamp(),
        nbf: now.timestamp(),
        exp: (now + ChronoDuration::seconds(state.config.jwt.download_ticket_seconds)).timestamp(),
    };
    encode_jwt(state, &claims)
}

pub fn validate_download_ticket(state: &AppState, ticket: &str) -> AppResult<DownloadClaims> {
    let mut validation = Validation::new(Algorithm::HS256);
    validation.set_issuer(&[&state.config.jwt.issuer]);
    validation.set_audience(&[DOWNLOAD_AUDIENCE]);
    validation.leeway = 0;
    decode::<DownloadClaims>(
        ticket,
        &DecodingKey::from_secret(state.config.jwt.key.as_bytes()),
        &validation,
    )
    .map(|token| token.claims)
    .map_err(|_| AppError::Unauthorized("下载票据无效或已过期".to_owned()))
}

fn generate_refresh_token() -> AppResult<String> {
    let mut bytes = [0_u8; 64];
    getrandom::fill(&mut bytes).map_err(|error| AppError::Internal(anyhow::anyhow!(error)))?;
    Ok(STANDARD.encode(bytes))
}

async fn begin_verified_challenge(
    state: &AppState,
    challenge_id: Uuid,
    purpose: VerificationPurpose,
    code: &str,
) -> AppResult<(
    sqlx::Transaction<'static, sqlx::Postgres>,
    db::VerificationChallenge,
)> {
    let mut transaction = state.db.begin().await?;
    match verification::check(&mut transaction, state, challenge_id, purpose, code).await? {
        ChallengeDecision::Valid(challenge) => Ok((transaction, challenge)),
        ChallengeDecision::Rejected(error) => {
            // 错误验证码会增加尝试次数，必须提交而不是依赖 Drop 回滚。
            transaction.commit().await?;
            Err(error)
        }
    }
}

fn encode_jwt<T: Serialize>(state: &AppState, claims: &T) -> AppResult<String> {
    encode(
        &Header::new(Algorithm::HS256),
        claims,
        &EncodingKey::from_secret(state.config.jwt.key.as_bytes()),
    )
    .map_err(|error| AppError::Internal(error.into()))
}

fn hash_refresh_token(token: &str) -> String {
    STANDARD.encode(Sha256::digest(token.as_bytes()))
}

fn challenge_response(
    state: &AppState,
    issued: verification::IssuedChallenge,
    message: &str,
) -> ChallengeResponse {
    ChallengeResponse {
        challenge_id: issued.id,
        expires_at: issued.expires_at,
        resend_after_seconds: state.config.email.resend_seconds,
        message: message.to_owned(),
    }
}

async fn hash_password(password: String) -> AppResult<Vec<u8>> {
    let password = Zeroizing::new(password);
    tokio::task::spawn_blocking(move || bcrypt::hash(&*password, BCRYPT_COST))
        .await
        .map_err(|error| AppError::Internal(error.into()))?
        .map(|hash| hash.into_bytes())
        .map_err(|error| AppError::Internal(error.into()))
}

async fn verify_password(password: String, hash: String) -> AppResult<bool> {
    let password = Zeroizing::new(password);
    tokio::task::spawn_blocking(move || bcrypt::verify(&*password, &hash))
        .await
        .map_err(|error| AppError::Internal(error.into()))?
        .map_err(|error| AppError::Internal(error.into()))
}

fn normalize_and_validate_email(email: &str) -> AppResult<String> {
    let email = email.trim().to_lowercase();
    if email.is_empty() || email.len() > MAX_EMAIL_LENGTH || email.chars().any(char::is_whitespace)
    {
        return Err(AppError::BadRequest("邮箱格式不正确".to_owned()));
    }
    let mut split = email.split('@');
    let local = split.next().unwrap_or_default();
    let domain = split.next().unwrap_or_default();
    if local.is_empty()
        || domain.is_empty()
        || split.next().is_some()
        || !domain.contains('.')
        || domain.starts_with('.')
        || domain.ends_with('.')
        || email.chars().any(char::is_control)
        || email.parse::<lettre::Address>().is_err()
    {
        return Err(AppError::BadRequest("邮箱格式不正确".to_owned()));
    }
    Ok(email)
}

fn validate_password(password: &str) -> AppResult<()> {
    match password.len() {
        0..MIN_PASSWORD_BYTES => Err(AppError::BadRequest(format!(
            "密码长度不能少于 {MIN_PASSWORD_BYTES} 个 UTF-8 字节"
        ))),
        bytes if bytes > MAX_PASSWORD_BYTES => Err(AppError::BadRequest(format!(
            "密码长度不能超过 {MAX_PASSWORD_BYTES} 个 UTF-8 字节"
        ))),
        _ => Ok(()),
    }
}

fn invalid_refresh() -> AppError {
    AppError::Unauthorized("无效或已过期的 Refresh Token".to_owned())
}

fn invalid_verification() -> AppError {
    AppError::BadRequest("验证码无效或已过期".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_email_shape() {
        assert_eq!(
            normalize_and_validate_email(" User@Example.COM ").unwrap(),
            "user@example.com"
        );
        assert!(normalize_and_validate_email("a@@example.com").is_err());
        assert!(normalize_and_validate_email("a@example").is_err());
    }

    #[test]
    fn bcrypt_limit_is_enforced_in_bytes() {
        assert!(validate_password("12345678").is_ok());
        assert!(validate_password("短密").is_err());
        assert!(validate_password(&"x".repeat(73)).is_err());
        assert!(bcrypt::verify("definitely-not-the-password", DUMMY_HASH).is_ok());
    }
}
