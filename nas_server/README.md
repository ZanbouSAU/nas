# nas_server

Rust 1.97.1、Axum、Tokio 和 SQLx/PostgreSQL。

## 文档导航

- [HTTP API 契约](docs/API.md)
- [架构、安全边界与请求生命周期](docs/ARCHITECTURE.md)
- [环境变量、SMTP、数据库和存储配置](docs/CONFIGURATION.md)
- [AES-256-GCM 加密块格式、密钥和兼容策略](docs/ENCRYPTED_STORAGE.md)

主要源码边界：

```text
src/
├── auth.rs          JWT、刷新令牌、认证限流和邮箱验证工作流
├── verification.rs  验证码 HMAC、次数限制和事务消费
├── db.rs            PostgreSQL 查询与行锁
├── files.rs         文件 HTTP 端点和 ZIP 安全策略
├── storage/         路径隔离、原子写入、MIME 与流式响应
├── mailer.rs        强制 TLS 的 SMTP 适配器
├── config.rs        环境变量加载和启动前校验
└── error.rs         对外安全错误映射
```

## 配置

服务只从环境变量读取秘密，参见 `.env.example`。必须设置：

- `DATABASE_URL`：SQLx/PostgreSQL URI，例如
  `postgres://userdata:password@127.0.0.1:5432/UserData`。
- `JWT_KEY`：至少 32 字节的随机 HMAC 密钥。
- `EMAIL_CODE_PEPPER`：至少 32 字节、且不能与 `JWT_KEY` 相同的随机验证码 HMAC
  Pepper。
- `STORAGE_MASTER_KEY`：Base64 编码的独立 32 字节存储主密钥，不能与 JWT 或验证码
  密钥复用；丢失后加密文件不可恢复。
- `SMTP_HOST`、`SMTP_PORT`、`SMTP_TLS_MODE`、`SMTP_FROM`：SMTP 中继配置。
  认证中继还需设置 `SMTP_USERNAME` 和 `SMTP_PASSWORD`。

可以分别生成两个秘密：

```sh
openssl rand -base64 48
openssl rand -base64 48
openssl rand -base64 32
```

复制 `.env.example` 为 `.env`，替换所有示例值后，可在当前 shell 中加载：

```sh
set -a
source .env
set +a
```

`.env` 及其变体已被 Git 忽略（仅保留 `.env.example`），不要把 SMTP 应用密码或密钥写入
源码、提交记录或客户端。

`SMTP_TLS_MODE=implicit` 使用 SMTPS（通常为 465）；`starttls` 使用强制 STARTTLS
（通常为 587）。服务不支持机会式 TLS 或明文远程 SMTP，避免凭据和验证码被降级窃取。

默认仅监听 `127.0.0.1:6182`。生产环境应由反向代理终止 TLS；服务不会信任客户端提供的
`X-Forwarded-For`，认证限流始终使用 TCP 对端地址。若代理后的真实 IP 限流是硬性要求，
应只在可信代理边界内增加专门的 forwarded-header 配置。

初始化数据库：

```sh
psql "$DATABASE_URL" -f schema.sql
```

当前 schema 包含用户、带签发版本的刷新令牌与邮箱验证挑战。若此前已使用旧版 schema，
因为新增了 `EmailVerifiedAt` 和多个 `TokenVersion` 非空字段，请先备份后执行正式迁移；
对于尚无数据的开发数据库，直接重建并重新导入 `schema.sql` 最简单。

启动：

```sh
cargo run --release
```

服务不会自动读取 `.env`。看到“environment variable not found”时，应先 `source .env`
或使用部署目录中的 `run.sh`，而不是直接执行 `target/release/nas_server`。

## 安全和性能约束

- 所有客户端路径逐段校验，并拒绝路径穿越、控制字符、跨平台保留名与符号链接。
- 新文件以 4 MiB AES-256-GCM 认证块写入 `.dir` 容器；每个文件使用 HKDF-SHA-256
  独立派生密钥，每块使用独立随机 nonce，清单另有 HMAC 完整性保护。
- 2.0.1 只向 API 暴露通过认证的加密容器；遗留明文保留在磁盘但不可直接列表、读取、
  编辑、复制、删除或加入目录 ZIP，重新上传同名文件不会覆盖旧明文。用户明确删除整个
  上级目录或账户时，递归删除仍会清理该范围内的全部数据。
- 上传不会把明文写入临时文件；加密块同步完成后才提交容器，中断时清理临时目录。
- 普通上传先并行流式写入用户根下的独占暂存文件；仅路径复查与原子提交持有用户级变更锁。
  移动、覆盖、删除与 ZIP 解压仍串行，既避免目录竞态，也不会让慢速网络请求阻塞其他上传。
- 上传全程流式计数；ZIP 同时限制压缩包、真实解压总量、条目数和异常压缩比。
- 文件复制使用 Tokio `fs::copy`，由操作系统选择可用的内核复制优化。
- 下载和 Range 响应只解密覆盖请求范围的块，使用 1 MiB 流式缓冲，不把大文件读入内存。
- 内联预览以内容魔数和严格 UTF-8 判断类型；HTML、SVG、XML 等主动内容降级为
  `text/plain`，所有响应带 `X-Content-Type-Options: nosniff`。
- 注册、登录二次验证、密码重置和修改邮箱共用单次邮箱挑战：6 位 CSPRNG 验证码只以
  HMAC-SHA-256 保存，默认 10 分钟过期、最多尝试 5 次、60 秒发送冷却、每邮箱每用途
  每小时最多 5 封。
- 修改邮箱必须再次验证当前密码；密码重置、修改邮箱和“退出所有设备”会提升用户令牌
  版本并撤销刷新令牌，因此旧 Access Token 与 Refresh Token 都会立即失效。
- 已撤销 Refresh Token 再次被使用时按令牌重放处理：撤销该用户全部会话、提升令牌
  版本并废弃尚未使用的邮箱挑战。
- 永久删除账户要求再次验证当前密码，并在用户级写锁中先同步删除存储目录、再删除数据库
  账户；排队中的写操作会在提交前复查账户，不能在删除后重新生成用户目录。
- 任意文件可按页读取和等长十六进制编辑；每页保存使用 SHA-256 乐观并发校验，单次最多
  64 KiB，不随文件总大小增加内存占用。
- 登录密码正确后只返回邮箱挑战，不会提前签发或保存 JWT；验证码成功后才创建会话。

服务器的存储根目录应只允许服务账号写入。逐段符号链接检查能阻止常规逃逸，但在可被其他
本地进程并发写入的目录上，便携式路径 API 无法完全消除检查与打开之间的 TOCTOU 窗口。

## 验证

```sh
cargo fmt --all -- --check
cargo test
cargo clippy --all-targets --all-features -- -D warnings
cargo build --release
```

数据库查询当前使用运行时 SQLx API，不要求构建机器设置 `DATABASE_URL`；集成环境仍应
用实际 PostgreSQL 导入 `schema.sql` 后执行认证和文件端到端测试。
