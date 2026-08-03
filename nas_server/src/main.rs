#![forbid(unsafe_code)]

//! NasServer 进程入口。
//!
//! 本模块只负责组装配置、数据库连接池、存储边界、邮件发送器和 HTTP
//! 中间件。认证与文件端点分别位于 `auth` 和 `files`，避免在进程入口中混入业务逻辑。

mod auth;
mod config;
mod db;
mod error;
mod files;
mod mailer;
mod models;
mod storage;
mod verification;

use std::{sync::Arc, time::Duration};

use anyhow::Context;
use axum::{
    Router,
    extract::DefaultBodyLimit,
    http::{
        HeaderName, HeaderValue,
        header::{AUTHORIZATION, CONTENT_TYPE},
    },
};
use sqlx::postgres::PgPoolOptions;
use tokio::net::TcpListener;
use tower::ServiceBuilder;
use tower_http::{
    catch_panic::CatchPanicLayer,
    cors::{Any, CorsLayer},
    request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer},
    sensitive_headers::SetSensitiveRequestHeadersLayer,
    set_header::SetResponseHeaderLayer,
    trace::TraceLayer,
};
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;

use crate::{
    auth::AuthRateLimiter,
    config::Config,
    storage::{AccessLocks, PathLocks, Storage},
};

#[derive(Clone)]
/// 每个请求共享的只读服务依赖和并发控制器。
///
/// `Storage` 负责用户路径隔离，`PathLocks` 负责同一用户内变更操作的串行化；
/// 将二者放入状态而不是在处理器中临时创建，是保证跨请求约束生效的关键。
pub struct AppState {
    pub config: Arc<Config>,
    pub db: sqlx::PgPool,
    pub storage: Storage,
    pub path_locks: PathLocks,
    pub access_locks: AccessLocks,
    pub auth_limiter: AuthRateLimiter,
    pub mailer: mailer::Mailer,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    init_tracing();

    let config = Arc::new(Config::load().context("加载配置失败")?);
    config.validate().context("配置安全检查失败")?;

    let db = PgPoolOptions::new()
        .max_connections(config.database.max_connections)
        .min_connections(config.database.min_connections)
        .acquire_timeout(Duration::from_secs(10))
        .idle_timeout(Some(Duration::from_secs(600)))
        .max_lifetime(Some(Duration::from_secs(1800)))
        .connect(&config.database.url)
        .await
        .context("连接 PostgreSQL 失败")?;

    let storage = Storage::new(config.storage.clone()).context("初始化存储路径失败")?;
    let mailer = mailer::Mailer::new(&config.email).context("初始化 SMTP 邮件服务失败")?;
    if let Err(error) = tokio::fs::create_dir_all(storage.root()).await {
        warn!(path = %storage.root().display(), %error, "无法在启动时创建存储根目录");
    }

    let state = AppState {
        config: Arc::clone(&config),
        db,
        storage,
        path_locks: PathLocks::default(),
        access_locks: AccessLocks::default(),
        auth_limiter: AuthRateLimiter::default(),
        mailer,
    };

    let mut app = Router::new()
        .merge(auth::routes())
        .merge(files::routes())
        .with_state(state)
        // 上传端点自行以流式计数实施限制，不能使用 Axum 默认的 2 MiB 限制。
        .layer(DefaultBodyLimit::disable())
        .layer(
            ServiceBuilder::new()
                .layer(SetSensitiveRequestHeadersLayer::new([AUTHORIZATION]))
                .layer(SetRequestIdLayer::new(
                    HeaderName::from_static("x-request-id"),
                    MakeRequestUuid,
                ))
                .layer(PropagateRequestIdLayer::new(HeaderName::from_static(
                    "x-request-id",
                )))
                .layer(SetResponseHeaderLayer::if_not_present(
                    HeaderName::from_static("x-content-type-options"),
                    HeaderValue::from_static("nosniff"),
                ))
                .layer(SetResponseHeaderLayer::if_not_present(
                    HeaderName::from_static("referrer-policy"),
                    HeaderValue::from_static("no-referrer"),
                ))
                .layer(SetResponseHeaderLayer::if_not_present(
                    HeaderName::from_static("permissions-policy"),
                    HeaderValue::from_static(
                        "camera=(), microphone=(), geolocation=(), payment=()",
                    ),
                ))
                .layer(CatchPanicLayer::new())
                .layer(TraceLayer::new_for_http()),
        );

    if config.server.development_cors {
        app = app.layer(
            CorsLayer::new()
                .allow_origin(Any)
                .allow_methods(Any)
                .allow_headers([AUTHORIZATION, CONTENT_TYPE]),
        );
    }

    let listener = TcpListener::bind(config.server.listen)
        .await
        .with_context(|| format!("监听 {} 失败", config.server.listen))?;
    info!(listen = %config.server.listen, "nas_server 已启动");

    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await
    .context("HTTP 服务异常退出")
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("nas_server=info,tower_http=info"));
    tracing_subscriber::fmt().with_env_filter(filter).init();
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("无法安装 Ctrl+C 信号处理器");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("无法安装 SIGTERM 信号处理器")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
}
