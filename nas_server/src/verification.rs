//! 一次性邮箱验证码的签发、校验与消费。
//!
//! 数据库只保存 `HMAC-SHA-256(pepper, challenge metadata + code)`，不保存明文验证码。
//! 错误尝试必须提交计数；成功消费必须与注册、重置密码或修改邮箱处于同一事务。

use chrono::{DateTime, Utc};
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    AppState, db,
    error::{AppError, AppResult},
};

const CODE_SPACE: u32 = 1_000_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VerificationPurpose {
    Register,
    Login,
    PasswordReset,
    EmailChange,
}

impl VerificationPurpose {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Register => "register",
            Self::Login => "login",
            Self::PasswordReset => "password_reset",
            Self::EmailChange => "email_change",
        }
    }

    pub const fn email_action(self) -> &'static str {
        match self {
            Self::Register => "注册邮箱验证",
            Self::Login => "登录二次验证",
            Self::PasswordReset => "重置密码",
            Self::EmailChange => "修改邮箱",
        }
    }
}

pub struct IssuedChallenge {
    pub id: Uuid,
    pub expires_at: DateTime<Utc>,
}

pub enum ChallengeDecision {
    Valid(db::VerificationChallenge),
    Rejected(AppError),
}

pub async fn issue(
    state: &AppState,
    email: &str,
    purpose: VerificationPurpose,
    user_id: Option<Uuid>,
) -> AppResult<IssuedChallenge> {
    let now = Utc::now();
    let id = Uuid::new_v4();
    let code = Zeroizing::new(generate_code()?);
    let code_mac = code_mac(
        state.config.email.code_pepper.as_bytes(),
        id,
        purpose,
        email,
        &code,
    )?;
    let expires_at = now + chrono::Duration::minutes(state.config.email.code_ttl_minutes);

    let mut transaction = state.db.begin().await?;
    db::cleanup_verification_challenges(&mut transaction, now).await?;
    db::lock_verification_key(&mut transaction, purpose.as_str(), email).await?;
    if let Some(last_sent_at) =
        db::latest_verification_sent_at(&mut transaction, purpose.as_str(), email).await?
    {
        let retry_at = last_sent_at + chrono::Duration::seconds(state.config.email.resend_seconds);
        if retry_at > now {
            return Err(AppError::TooManyRequests(format!(
                "请在 {} 秒后重新发送",
                (retry_at - now).num_seconds().max(1)
            )));
        }
    }
    let sent_last_hour =
        db::verification_send_count(&mut transaction, purpose.as_str(), email, now).await?;
    if sent_last_hour >= state.config.email.max_sends_per_hour {
        return Err(AppError::TooManyRequests(
            "验证码发送过于频繁，请稍后再试".to_owned(),
        ));
    }
    db::invalidate_verification_challenges(&mut transaction, purpose.as_str(), email, now).await?;
    db::insert_verification_challenge(
        &mut transaction,
        id,
        purpose.as_str(),
        email,
        user_id,
        &code_mac,
        expires_at,
        now,
    )
    .await?;
    transaction.commit().await?;

    if let Err(error) = state
        .mailer
        .send_verification_code(email, purpose, &code, state.config.email.code_ttl_minutes)
        .await
    {
        db::delete_verification_challenge(&state.db, id).await?;
        return Err(AppError::Internal(error));
    }

    Ok(IssuedChallenge { id, expires_at })
}

pub async fn check(
    transaction: &mut Transaction<'_, Postgres>,
    state: &AppState,
    challenge_id: Uuid,
    purpose: VerificationPurpose,
    code: &str,
) -> AppResult<ChallengeDecision> {
    if code.len() != 6 || !code.bytes().all(|byte| byte.is_ascii_digit()) {
        return Ok(ChallengeDecision::Rejected(invalid_code()));
    }
    let Some(challenge) =
        db::lock_verification_challenge(transaction, challenge_id, purpose.as_str()).await?
    else {
        return Ok(ChallengeDecision::Rejected(invalid_code()));
    };
    if challenge.consumed_at.is_some()
        || challenge.expires_at <= Utc::now()
        || challenge.attempt_count >= state.config.email.max_attempts
    {
        return Ok(ChallengeDecision::Rejected(invalid_code()));
    }

    let valid = verify_code_mac(
        state.config.email.code_pepper.as_bytes(),
        &challenge,
        purpose,
        code,
    )?;
    if !valid {
        db::increment_verification_attempts(transaction, challenge.id).await?;
        return Ok(ChallengeDecision::Rejected(invalid_code()));
    }
    Ok(ChallengeDecision::Valid(challenge))
}

pub async fn consume(
    transaction: &mut Transaction<'_, Postgres>,
    challenge_id: Uuid,
) -> AppResult<()> {
    db::consume_verification_challenge(transaction, challenge_id, Utc::now()).await?;
    Ok(())
}

fn generate_code() -> AppResult<String> {
    let acceptance_limit = u32::MAX - (u32::MAX % CODE_SPACE);
    loop {
        let mut bytes = [0_u8; 4];
        getrandom::fill(&mut bytes).map_err(|error| AppError::Internal(anyhow::anyhow!(error)))?;
        let value = u32::from_le_bytes(bytes);
        if value < acceptance_limit {
            return Ok(format!("{:06}", value % CODE_SPACE));
        }
    }
}

fn code_mac(
    pepper: &[u8],
    id: Uuid,
    purpose: VerificationPurpose,
    email: &str,
    code: &str,
) -> AppResult<Vec<u8>> {
    let mut mac = Hmac::<Sha256>::new_from_slice(pepper)
        .map_err(|error| AppError::Internal(anyhow::anyhow!("验证码 HMAC 初始化失败：{error}")))?;
    mac.update(id.as_bytes());
    mac.update(&[0]);
    mac.update(purpose.as_str().as_bytes());
    mac.update(&[0]);
    mac.update(email.as_bytes());
    mac.update(&[0]);
    mac.update(code.as_bytes());
    Ok(mac.finalize().into_bytes().to_vec())
}

fn verify_code_mac(
    pepper: &[u8],
    challenge: &db::VerificationChallenge,
    purpose: VerificationPurpose,
    code: &str,
) -> AppResult<bool> {
    let mut mac = Hmac::<Sha256>::new_from_slice(pepper)
        .map_err(|error| AppError::Internal(anyhow::anyhow!("验证码 HMAC 初始化失败：{error}")))?;
    mac.update(challenge.id.as_bytes());
    mac.update(&[0]);
    mac.update(purpose.as_str().as_bytes());
    mac.update(&[0]);
    mac.update(challenge.email.as_bytes());
    mac.update(&[0]);
    mac.update(code.as_bytes());
    Ok(mac.verify_slice(&challenge.code_mac).is_ok())
}

fn invalid_code() -> AppError {
    AppError::BadRequest("验证码无效或已过期".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_codes_are_six_ascii_digits() {
        for _ in 0..100 {
            let code = generate_code().unwrap();
            assert_eq!(code.len(), 6);
            assert!(code.bytes().all(|byte| byte.is_ascii_digit()));
        }
    }

    #[test]
    fn mac_is_bound_to_challenge_and_purpose() {
        let pepper = b"01234567890123456789012345678901";
        let first = Uuid::new_v4();
        let second = Uuid::new_v4();
        let a = code_mac(
            pepper,
            first,
            VerificationPurpose::Login,
            "u@example.com",
            "123456",
        )
        .unwrap();
        let b = code_mac(
            pepper,
            second,
            VerificationPurpose::Login,
            "u@example.com",
            "123456",
        )
        .unwrap();
        let c = code_mac(
            pepper,
            first,
            VerificationPurpose::Register,
            "u@example.com",
            "123456",
        )
        .unwrap();
        assert_ne!(a, b);
        assert_ne!(a, c);
    }
}
