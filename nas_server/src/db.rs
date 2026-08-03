//! PostgreSQL 数据访问层。
//!
//! 涉及令牌轮换和验证码消费的查询提供事务版本，并使用 `FOR UPDATE` 锁住单行；
//! 调用方必须在同一事务内完成校验、状态变更和提交，避免并发重放。

use chrono::{DateTime, Utc};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::models::User;

#[derive(sqlx::FromRow)]
pub struct StoredRefreshToken {
    pub token_id: Uuid,
    pub user_id: Uuid,
    pub expires_at: DateTime<Utc>,
    pub is_revoked: bool,
    pub issued_token_version: i32,
    pub email: String,
    pub password_hash: Vec<u8>,
    pub full_name: Option<String>,
    pub current_token_version: i32,
    pub user_created_at: DateTime<Utc>,
}

impl StoredRefreshToken {
    pub fn into_user(self) -> User {
        User {
            id: self.user_id,
            email: self.email,
            password_hash: self.password_hash,
            full_name: self.full_name,
            token_version: self.current_token_version,
            created_at: self.user_created_at,
        }
    }
}

#[derive(sqlx::FromRow)]
pub struct VerificationChallenge {
    pub id: Uuid,
    pub email: String,
    pub user_id: Option<Uuid>,
    pub code_mac: Vec<u8>,
    pub expires_at: DateTime<Utc>,
    pub attempt_count: i32,
    pub consumed_at: Option<DateTime<Utc>>,
}

pub async fn email_exists(pool: &PgPool, email: &str) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar::<_, bool>(r#"SELECT EXISTS(SELECT 1 FROM "Users" WHERE "Email" = $1)"#)
        .bind(email)
        .fetch_one(pool)
        .await
}

pub async fn find_user_by_email(pool: &PgPool, email: &str) -> Result<Option<User>, sqlx::Error> {
    sqlx::query_as::<_, User>(
        r#"SELECT "Id" AS id,
                  "Email" AS email,
                  "PasswordHash" AS password_hash,
                  "FullName" AS full_name,
                  "TokenVersion" AS token_version,
                  "CreatedAt" AS created_at
           FROM "Users"
           WHERE "Email" = $1
           LIMIT 1"#,
    )
    .bind(email)
    .fetch_optional(pool)
    .await
}

pub async fn find_user_by_id(pool: &PgPool, user_id: Uuid) -> Result<Option<User>, sqlx::Error> {
    sqlx::query_as::<_, User>(
        r#"SELECT "Id" AS id,
                  "Email" AS email,
                  "PasswordHash" AS password_hash,
                  "FullName" AS full_name,
                  "TokenVersion" AS token_version,
                  "CreatedAt" AS created_at
           FROM "Users"
           WHERE "Id" = $1
           LIMIT 1"#,
    )
    .bind(user_id)
    .fetch_optional(pool)
    .await
}

pub async fn find_user_by_id_in_transaction(
    transaction: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
) -> Result<Option<User>, sqlx::Error> {
    sqlx::query_as::<_, User>(
        r#"SELECT "Id" AS id,
                  "Email" AS email,
                  "PasswordHash" AS password_hash,
                  "FullName" AS full_name,
                  "TokenVersion" AS token_version,
                  "CreatedAt" AS created_at
           FROM "Users"
           WHERE "Id" = $1
           LIMIT 1"#,
    )
    .bind(user_id)
    .fetch_optional(&mut **transaction)
    .await
}

pub async fn lock_user_by_id(
    transaction: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
) -> Result<Option<User>, sqlx::Error> {
    sqlx::query_as::<_, User>(
        r#"SELECT "Id" AS id,
                  "Email" AS email,
                  "PasswordHash" AS password_hash,
                  "FullName" AS full_name,
                  "TokenVersion" AS token_version,
                  "CreatedAt" AS created_at
           FROM "Users"
           WHERE "Id" = $1
           LIMIT 1
           FOR UPDATE"#,
    )
    .bind(user_id)
    .fetch_optional(&mut **transaction)
    .await
}

pub async fn delete_user(
    transaction: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(r#"DELETE FROM "Users" WHERE "Id" = $1"#)
        .bind(user_id)
        .execute(&mut **transaction)
        .await?;
    Ok(result.rows_affected() == 1)
}

pub async fn insert_user(
    transaction: &mut Transaction<'_, Postgres>,
    user: &User,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"INSERT INTO "Users"
           ("Id", "Email", "PasswordHash", "FullName", "EmailVerifiedAt", "TokenVersion", "CreatedAt")
           VALUES ($1, $2, $3, $4, now(), $5, $6)"#,
    )
    .bind(user.id)
    .bind(&user.email)
    .bind(&user.password_hash)
    .bind(&user.full_name)
    .bind(user.token_version)
    .bind(user.created_at)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

pub async fn insert_refresh_token(
    transaction: &mut Transaction<'_, Postgres>,
    id: Uuid,
    token_hash: &str,
    user_id: Uuid,
    token_version: i32,
    expires_at: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"INSERT INTO "RefreshTokens"
           ("Id", "TokenHash", "UserId", "TokenVersion", "ExpiresAt", "IsRevoked", "CreatedAt")
           VALUES ($1, $2, $3, $4, $5, FALSE, now())"#,
    )
    .bind(id)
    .bind(token_hash)
    .bind(user_id)
    .bind(token_version)
    .bind(expires_at)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

pub async fn lock_refresh_token(
    transaction: &mut Transaction<'_, Postgres>,
    token_hash: &str,
) -> Result<Option<StoredRefreshToken>, sqlx::Error> {
    sqlx::query_as::<_, StoredRefreshToken>(
        r#"SELECT r."Id" AS token_id,
                  r."UserId" AS user_id,
                  r."ExpiresAt" AS expires_at,
                  r."IsRevoked" AS is_revoked,
                  r."TokenVersion" AS issued_token_version,
                  u."Email" AS email,
                  u."PasswordHash" AS password_hash,
                  u."FullName" AS full_name,
                  u."TokenVersion" AS current_token_version,
                  u."CreatedAt" AS user_created_at
           FROM "RefreshTokens" r
           JOIN "Users" u ON u."Id" = r."UserId"
           WHERE r."TokenHash" = $1
           LIMIT 1
           FOR UPDATE OF r"#,
    )
    .bind(token_hash)
    .fetch_optional(&mut **transaction)
    .await
}

pub async fn revoke_token(
    transaction: &mut Transaction<'_, Postgres>,
    token_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(r#"UPDATE "RefreshTokens" SET "IsRevoked" = TRUE WHERE "Id" = $1"#)
        .bind(token_id)
        .execute(&mut **transaction)
        .await?;
    Ok(())
}

pub async fn revoke_all_tokens(
    transaction: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"UPDATE "RefreshTokens"
           SET "IsRevoked" = TRUE
           WHERE "UserId" = $1 AND "IsRevoked" = FALSE"#,
    )
    .bind(user_id)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

pub async fn revoke_owned_token(
    pool: &PgPool,
    user_id: Uuid,
    token_hash: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"UPDATE "RefreshTokens"
           SET "IsRevoked" = TRUE
           WHERE "UserId" = $1 AND "TokenHash" = $2 AND "IsRevoked" = FALSE"#,
    )
    .bind(user_id)
    .bind(token_hash)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn token_version_matches(
    pool: &PgPool,
    user_id: Uuid,
    token_version: i32,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1 FROM "Users"
               WHERE "Id" = $1 AND "TokenVersion" = $2
           )"#,
    )
    .bind(user_id)
    .bind(token_version)
    .fetch_one(pool)
    .await
}

pub async fn cleanup_verification_challenges(
    transaction: &mut Transaction<'_, Postgres>,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"DELETE FROM "EmailVerificationChallenges"
           WHERE "ExpiresAt" < $1 - INTERVAL '1 day'"#,
    )
    .bind(now)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

pub async fn bump_token_version(
    transaction: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
) -> Result<i32, sqlx::Error> {
    sqlx::query_scalar(
        r#"UPDATE "Users"
           SET "TokenVersion" = "TokenVersion" + 1
           WHERE "Id" = $1
           RETURNING "TokenVersion""#,
    )
    .bind(user_id)
    .fetch_one(&mut **transaction)
    .await
}

pub async fn update_password(
    transaction: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    password_hash: &[u8],
) -> Result<i32, sqlx::Error> {
    sqlx::query_scalar(
        r#"UPDATE "Users"
           SET "PasswordHash" = $2,
               "TokenVersion" = "TokenVersion" + 1
           WHERE "Id" = $1
           RETURNING "TokenVersion""#,
    )
    .bind(user_id)
    .bind(password_hash)
    .fetch_one(&mut **transaction)
    .await
}

pub async fn update_email(
    transaction: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    email: &str,
) -> Result<i32, sqlx::Error> {
    sqlx::query_scalar(
        r#"UPDATE "Users"
           SET "Email" = $2,
               "EmailVerifiedAt" = now(),
               "TokenVersion" = "TokenVersion" + 1
           WHERE "Id" = $1
           RETURNING "TokenVersion""#,
    )
    .bind(user_id)
    .bind(email)
    .fetch_one(&mut **transaction)
    .await
}

pub async fn lock_verification_key(
    transaction: &mut Transaction<'_, Postgres>,
    purpose: &str,
    email: &str,
) -> Result<(), sqlx::Error> {
    // PostgreSQL TEXT 不允许 NUL；使用双 int4 advisory lock 可保留用途与邮箱的边界，
    // 哈希碰撞最多只会造成额外串行化，不会绕过发送限流。
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1), hashtext($2))")
        .bind(purpose)
        .bind(email)
        .execute(&mut **transaction)
        .await?;
    Ok(())
}

pub async fn latest_verification_sent_at(
    transaction: &mut Transaction<'_, Postgres>,
    purpose: &str,
    email: &str,
) -> Result<Option<DateTime<Utc>>, sqlx::Error> {
    sqlx::query_scalar(
        r#"SELECT "CreatedAt"
           FROM "EmailVerificationChallenges"
           WHERE "Purpose" = $1 AND "Email" = $2
           ORDER BY "CreatedAt" DESC
           LIMIT 1"#,
    )
    .bind(purpose)
    .bind(email)
    .fetch_optional(&mut **transaction)
    .await
}

pub async fn verification_send_count(
    transaction: &mut Transaction<'_, Postgres>,
    purpose: &str,
    email: &str,
    now: DateTime<Utc>,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        r#"SELECT COUNT(*)
           FROM "EmailVerificationChallenges"
           WHERE "Purpose" = $1
             AND "Email" = $2
             AND "CreatedAt" >= $3 - INTERVAL '1 hour'"#,
    )
    .bind(purpose)
    .bind(email)
    .bind(now)
    .fetch_one(&mut **transaction)
    .await
}

pub async fn invalidate_verification_challenges(
    transaction: &mut Transaction<'_, Postgres>,
    purpose: &str,
    email: &str,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"UPDATE "EmailVerificationChallenges"
           SET "ConsumedAt" = $3
           WHERE "Purpose" = $1
             AND "Email" = $2
             AND "ConsumedAt" IS NULL"#,
    )
    .bind(purpose)
    .bind(email)
    .bind(now)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

pub async fn invalidate_user_verification_challenges(
    transaction: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"UPDATE "EmailVerificationChallenges"
           SET "ConsumedAt" = $2
           WHERE "UserId" = $1
             AND "ConsumedAt" IS NULL"#,
    )
    .bind(user_id)
    .bind(now)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub async fn insert_verification_challenge(
    transaction: &mut Transaction<'_, Postgres>,
    id: Uuid,
    purpose: &str,
    email: &str,
    user_id: Option<Uuid>,
    code_mac: &[u8],
    expires_at: DateTime<Utc>,
    created_at: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"INSERT INTO "EmailVerificationChallenges"
           ("Id", "Purpose", "Email", "UserId", "CodeMac", "ExpiresAt",
            "AttemptCount", "ConsumedAt", "CreatedAt")
           VALUES ($1, $2, $3, $4, $5, $6, 0, NULL, $7)"#,
    )
    .bind(id)
    .bind(purpose)
    .bind(email)
    .bind(user_id)
    .bind(code_mac)
    .bind(expires_at)
    .bind(created_at)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

pub async fn delete_verification_challenge(pool: &PgPool, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query(r#"DELETE FROM "EmailVerificationChallenges" WHERE "Id" = $1"#)
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn lock_verification_challenge(
    transaction: &mut Transaction<'_, Postgres>,
    id: Uuid,
    purpose: &str,
) -> Result<Option<VerificationChallenge>, sqlx::Error> {
    sqlx::query_as(
        r#"SELECT "Id" AS id,
                  "Email" AS email,
                  "UserId" AS user_id,
                  "CodeMac" AS code_mac,
                  "ExpiresAt" AS expires_at,
                  "AttemptCount" AS attempt_count,
                  "ConsumedAt" AS consumed_at
           FROM "EmailVerificationChallenges"
           WHERE "Id" = $1 AND "Purpose" = $2
           LIMIT 1
           FOR UPDATE"#,
    )
    .bind(id)
    .bind(purpose)
    .fetch_optional(&mut **transaction)
    .await
}

pub async fn increment_verification_attempts(
    transaction: &mut Transaction<'_, Postgres>,
    id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"UPDATE "EmailVerificationChallenges"
           SET "AttemptCount" = "AttemptCount" + 1
           WHERE "Id" = $1"#,
    )
    .bind(id)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

pub async fn consume_verification_challenge(
    transaction: &mut Transaction<'_, Postgres>,
    id: Uuid,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"UPDATE "EmailVerificationChallenges"
           SET "ConsumedAt" = $2
           WHERE "Id" = $1 AND "ConsumedAt" IS NULL"#,
    )
    .bind(id)
    .bind(now)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}
