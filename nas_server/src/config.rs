//! 环境变量配置加载与启动前安全校验。
//!
//! 服务不会隐式读取 `.env`；部署脚本必须先把配置导入进程环境。秘密字段不实现
//! `Debug`，避免错误日志意外输出 JWT、SMTP 密码或验证码 Pepper。

use std::{
    env, fmt,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::PathBuf,
    sync::Arc,
};

use anyhow::{Context, bail};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use zeroize::{Zeroize, Zeroizing};

const DEVELOPMENT_JWT_KEY: &str = "c6fI5W+biTatixoLny7+PZi3ECEiqJis2Ro4BPQ2i2U=";

#[derive(Clone)]
pub struct Config {
    pub server: ServerConfig,
    pub database: DatabaseConfig,
    pub jwt: JwtConfig,
    pub email: EmailConfig,
    pub storage: StorageConfig,
}

#[derive(Clone, Debug)]
pub struct ServerConfig {
    pub listen: SocketAddr,
    pub development_cors: bool,
}

#[derive(Clone, Debug)]
pub struct DatabaseConfig {
    pub url: String,
    pub min_connections: u32,
    pub max_connections: u32,
}

#[derive(Clone)]
pub struct JwtConfig {
    pub key: String,
    pub issuer: String,
    pub audience: String,
    pub access_token_minutes: i64,
    pub refresh_token_days: i64,
    pub download_ticket_seconds: i64,
}

#[derive(Clone)]
pub struct EmailConfig {
    pub smtp_host: String,
    pub smtp_port: u16,
    pub smtp_tls_mode: SmtpTlsMode,
    pub smtp_username: String,
    pub smtp_password: String,
    pub smtp_from: String,
    pub application_name: String,
    pub code_pepper: String,
    pub code_ttl_minutes: i64,
    pub resend_seconds: i64,
    pub max_attempts: i32,
    pub max_sends_per_hour: i64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SmtpTlsMode {
    Implicit,
    StartTls,
}

impl std::str::FromStr for SmtpTlsMode {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "implicit" | "smtps" => Ok(Self::Implicit),
            "starttls" => Ok(Self::StartTls),
            _ => Err("仅支持 implicit/smtps 或 starttls"),
        }
    }
}

#[derive(Clone)]
pub struct StorageConfig {
    // There is intentionally no plaintext compatibility switch. Since 2.0.1, ordinary files are
    // outside the logical API namespace; a runtime bypass here would weaken that invariant.
    pub root: PathBuf,
    pub max_upload_bytes: u64,
    pub max_zip_entries: usize,
    pub max_relative_path_chars: usize,
    pub max_text_edit_bytes: u64,
    pub block_size: usize,
    pub crypto_parallelism: usize,
    pub master_key: StorageMasterKey,
}

#[derive(Clone)]
pub struct StorageMasterKey(Arc<Zeroizing<[u8; 32]>>);

impl StorageMasterKey {
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        let mut source = bytes;
        let key = Self(Arc::new(Zeroizing::new(source)));
        source.zeroize();
        key
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        self.0.as_ref()
    }
}

impl fmt::Debug for StorageMasterKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("StorageMasterKey([REDACTED])")
    }
}

impl fmt::Debug for StorageConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("StorageConfig")
            .field("root", &self.root)
            .field("max_upload_bytes", &self.max_upload_bytes)
            .field("max_zip_entries", &self.max_zip_entries)
            .field("max_relative_path_chars", &self.max_relative_path_chars)
            .field("max_text_edit_bytes", &self.max_text_edit_bytes)
            .field("block_size", &self.block_size)
            .field("crypto_parallelism", &self.crypto_parallelism)
            .field("master_key", &self.master_key)
            .finish()
    }
}

impl Config {
    pub fn load() -> anyhow::Result<Self> {
        let environment = env_string("NAS_ENV", "Production");
        let development = environment.eq_ignore_ascii_case("development");

        Ok(Self {
            server: ServerConfig {
                listen: env_parse(
                    "NAS_LISTEN",
                    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 6182),
                )?,
                development_cors: env_parse("NAS_DEVELOPMENT_CORS", development)?,
            },
            database: DatabaseConfig {
                url: env::var("DATABASE_URL")
                    .context("必须设置 SQLx PostgreSQL URI 格式的 DATABASE_URL")?,
                min_connections: env_parse("DATABASE_MIN_CONNECTIONS", 1)?,
                max_connections: env_parse("DATABASE_MAX_CONNECTIONS", 32)?,
            },
            jwt: JwtConfig {
                key: env::var("JWT_KEY")
                    .or_else(|_| env::var("Jwt__Key"))
                    .context("必须设置 JWT_KEY 或 Jwt__Key")?,
                issuer: env::var("JWT_ISSUER")
                    .or_else(|_| env::var("Jwt__Issuer"))
                    .unwrap_or_else(|_| "Server".to_owned()),
                audience: env::var("JWT_AUDIENCE")
                    .or_else(|_| env::var("Jwt__Audience"))
                    .unwrap_or_else(|_| "Client".to_owned()),
                access_token_minutes: env_parse("JWT_ACCESS_TOKEN_MINUTES", 15)?,
                refresh_token_days: env_parse("JWT_REFRESH_TOKEN_DAYS", 7)?,
                download_ticket_seconds: env_parse("JWT_DOWNLOAD_TICKET_SECONDS", 120)?,
            },
            email: EmailConfig {
                smtp_host: env::var("SMTP_HOST").context("必须设置 SMTP_HOST")?,
                smtp_port: env_parse("SMTP_PORT", 465)?,
                smtp_tls_mode: env_parse("SMTP_TLS_MODE", SmtpTlsMode::Implicit)?,
                smtp_username: env_string("SMTP_USERNAME", ""),
                smtp_password: env_string("SMTP_PASSWORD", ""),
                smtp_from: env::var("SMTP_FROM").context("必须设置 SMTP_FROM")?,
                application_name: env_string("EMAIL_APPLICATION_NAME", "Nas Server"),
                code_pepper: env::var("EMAIL_CODE_PEPPER").context("必须设置 EMAIL_CODE_PEPPER")?,
                code_ttl_minutes: env_parse("EMAIL_CODE_TTL_MINUTES", 10)?,
                resend_seconds: env_parse("EMAIL_RESEND_SECONDS", 60)?,
                max_attempts: env_parse("EMAIL_MAX_ATTEMPTS", 5)?,
                max_sends_per_hour: env_parse("EMAIL_MAX_SENDS_PER_HOUR", 5)?,
            },
            storage: StorageConfig {
                root: PathBuf::from(env_string("STORAGE_ROOT", "/var/opt/cloudstorage/users")),
                max_upload_bytes: env_parse("STORAGE_MAX_UPLOAD_BYTES", 16_u64 << 30)?,
                max_zip_entries: env_parse("STORAGE_MAX_ZIP_ENTRIES", 10_000)?,
                max_relative_path_chars: env_parse("STORAGE_MAX_RELATIVE_PATH_CHARS", 2048)?,
                max_text_edit_bytes: env_parse("STORAGE_MAX_TEXT_EDIT_BYTES", 5_u64 << 20)?,
                block_size: env_parse("STORAGE_ENCRYPTED_BLOCK_BYTES", 4_usize << 20)?,
                crypto_parallelism: env_parse(
                    "STORAGE_CRYPTO_PARALLELISM",
                    std::thread::available_parallelism()
                        .map(|count| (count.get() / 2).clamp(2, 8))
                        .unwrap_or(2),
                )?,
                master_key: decode_storage_master_key()?,
            },
        })
    }

    pub fn validate(&self) -> anyhow::Result<()> {
        if self.jwt.key.len() < 32 {
            bail!("JWT HMAC 密钥必须至少 32 字节");
        }
        if self.email.code_pepper.len() < 32 {
            bail!("邮箱验证码 HMAC Pepper 必须至少 32 字节");
        }
        if self.email.code_pepper == self.jwt.key {
            bail!("EMAIL_CODE_PEPPER 不能复用 JWT_KEY");
        }
        if self.email.smtp_host.trim().is_empty() || self.email.smtp_from.trim().is_empty() {
            bail!("SMTP_HOST 和 SMTP_FROM 不能为空");
        }
        if self.email.smtp_username.is_empty() != self.email.smtp_password.is_empty() {
            bail!("SMTP_USERNAME 与 SMTP_PASSWORD 必须同时设置或同时留空");
        }
        if self.email.code_ttl_minutes <= 0
            || self.email.resend_seconds <= 0
            || !(1..=10).contains(&self.email.max_attempts)
            || self.email.max_sends_per_hour <= 0
        {
            bail!("邮箱验证码安全参数无效");
        }
        if !self.server.development_cors && self.jwt.key == DEVELOPMENT_JWT_KEY {
            bail!("生产环境拒绝使用 NasServer 的公开开发 JWT 密钥");
        }
        if self.database.min_connections > self.database.max_connections
            || self.database.max_connections == 0
        {
            bail!("数据库连接池大小无效");
        }
        if self.jwt.access_token_minutes <= 0
            || self.jwt.refresh_token_days <= 0
            || self.jwt.download_ticket_seconds <= 0
        {
            bail!("令牌有效期必须为正数");
        }
        if self.storage.max_upload_bytes == 0
            || self.storage.max_text_edit_bytes == 0
            || self.storage.max_text_edit_bytes > self.storage.max_upload_bytes
            || self.storage.max_zip_entries == 0
        {
            bail!("存储限制配置无效");
        }
        if !((1_usize << 20)..=(16_usize << 20)).contains(&self.storage.block_size)
            || !self.storage.block_size.is_power_of_two()
            || !(1..=32).contains(&self.storage.crypto_parallelism)
        {
            bail!("加密块大小或加密并行度配置无效");
        }
        Ok(())
    }
}

fn decode_storage_master_key() -> anyhow::Result<StorageMasterKey> {
    let encoded = Zeroizing::new(
        env::var("STORAGE_MASTER_KEY")
            .context("必须设置 Base64 编码的 32 字节 STORAGE_MASTER_KEY")?,
    );
    let decoded = Zeroizing::new(
        STANDARD
            .decode(encoded.trim())
            .context("STORAGE_MASTER_KEY 必须是有效 Base64")?,
    );
    let mut bytes: [u8; 32] = decoded
        .as_slice()
        .try_into()
        .map_err(|_| anyhow::anyhow!("STORAGE_MASTER_KEY 解码后必须恰好为 32 字节"))?;
    let key = StorageMasterKey::from_bytes(bytes);
    bytes.zeroize();
    Ok(key)
}

fn env_string(name: &str, default: &str) -> String {
    env::var(name).unwrap_or_else(|_| default.to_owned())
}

fn env_parse<T>(name: &str, default: T) -> anyhow::Result<T>
where
    T: std::str::FromStr,
    T::Err: std::fmt::Display,
{
    match env::var(name) {
        Ok(value) => value
            .parse()
            .map_err(|error| anyhow::anyhow!("{name}={value:?} 无效：{error}")),
        Err(_) => Ok(default),
    }
}
