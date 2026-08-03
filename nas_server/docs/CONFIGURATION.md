# NasServer 配置参考

NasServer 只读取进程环境变量，不会自行加载 `.env`。开发时可以复制 `.env.example`
并在启动前执行：

```zsh
set -a
source .env
set +a
```

Ubuntu 生产部署使用 `/opt/nas-server/.env`，由 systemd 的 `EnvironmentFile=` 注入。
配置文件必须为 `root:root`、权限 `600`；服务进程以 `nas` 用户运行。不要提交真实密钥、
数据库密码或 SMTP 应用密码。

## 环境变量

| 名称 | 必填 | 默认值 | 说明 |
|---|---:|---|---|
| `NAS_ENV` | 否 | `Production` | `Development` 会默认启用开发 CORS |
| `NAS_LISTEN` | 否 | `127.0.0.1:6182` | 反向代理部署应保持回环监听 |
| `NAS_DEVELOPMENT_CORS` | 否 | 取决于环境 | 生产必须为 `false` |
| `DATABASE_URL` | 是 | 无 | SQLx PostgreSQL URI |
| `DATABASE_MIN_CONNECTIONS` | 否 | `1` | 连接池最小连接数 |
| `DATABASE_MAX_CONNECTIONS` | 否 | `32` | 连接池最大连接数 |
| `JWT_KEY` | 是 | 无 | 至少 32 字节的 HMAC 密钥 |
| `JWT_ISSUER` | 否 | `Server` | Access Token issuer |
| `JWT_AUDIENCE` | 否 | `Client` | Access Token audience |
| `JWT_ACCESS_TOKEN_MINUTES` | 否 | `15` | Access Token 有效期 |
| `JWT_REFRESH_TOKEN_DAYS` | 否 | `7` | Refresh Token 有效期 |
| `JWT_DOWNLOAD_TICKET_SECONDS` | 否 | `120` | 下载票据有效期 |
| `EMAIL_CODE_PEPPER` | 是 | 无 | 至少 32 字节且不能等于 `JWT_KEY` |
| `EMAIL_CODE_TTL_MINUTES` | 否 | `10` | 验证码有效期 |
| `EMAIL_RESEND_SECONDS` | 否 | `60` | 同邮箱同用途重发冷却 |
| `EMAIL_MAX_ATTEMPTS` | 否 | `5` | 单个挑战最大错误次数，范围 1–10 |
| `EMAIL_MAX_SENDS_PER_HOUR` | 否 | `5` | 同邮箱同用途每小时上限 |
| `EMAIL_APPLICATION_NAME` | 否 | `Nas Server` | 邮件显示的应用名称 |
| `SMTP_HOST` | 是 | 无 | SMTP 主机 |
| `SMTP_PORT` | 否 | `465` | 与 TLS 模式匹配 |
| `SMTP_TLS_MODE` | 否 | `implicit` | 只允许 `implicit`/`smtps` 或 `starttls` |
| `SMTP_USERNAME` | 条件 | 空 | 认证 SMTP 必须与密码同时设置 |
| `SMTP_PASSWORD` | 条件 | 空 | 应用专用密码或 SMTP 授权码 |
| `SMTP_FROM` | 是 | 无 | RFC 邮箱格式，例如 `Nas Server <a@b.com>` |
| `STORAGE_ROOT` | 否 | `/var/opt/cloudstorage/users` | 每个用户 UUID 目录的父目录 |
| `STORAGE_MAX_UPLOAD_BYTES` | 否 | `17179869184` | 单次请求与解压总量上限，默认 16 GiB |
| `STORAGE_MAX_ZIP_ENTRIES` | 否 | `10000` | ZIP 最大条目数 |
| `STORAGE_MAX_RELATIVE_PATH_CHARS` | 否 | `2048` | API 相对路径字符数上限 |
| `STORAGE_MAX_TEXT_EDIT_BYTES` | 否 | `5242880` | 在线文本编辑上限，默认 5 MiB |
| `STORAGE_MASTER_KEY` | 是 | 无 | Base64 编码的 32 字节 AES 存储主密钥 |
| `STORAGE_ENCRYPTED_BLOCK_BYTES` | 否 | `4194304` | 认证加密块大小；仅允许 1–16 MiB 的 2 次幂 |
| `STORAGE_CRYPTO_PARALLELISM` | 否 | CPU 线程数一半，2–8 | AES 阻塞任务并行上限；有效范围 1–32 |
| `RUST_LOG` | 否 | 内置过滤器 | 例如 `nas_server=debug,tower_http=info` |

为兼容旧 ASP.NET 配置迁移，代码仍接受 `Jwt__Key`、`Jwt__Issuer` 和 `Jwt__Audience`
别名；新部署统一使用表中的 `JWT_*` 名称，避免同一机器存在两套互相覆盖的值。

### 当前生产非秘密基线

截至 2026-08-02，生产配置使用以下非秘密参数。真实身份、密码、密钥和数据库 URI 不在
文档中记录：

| 名称 | 当前值 |
|---|---|
| `NAS_ENV` | `Production` |
| `NAS_LISTEN` | `127.0.0.1:6182` |
| `NAS_DEVELOPMENT_CORS` | `false` |
| `DATABASE_MIN_CONNECTIONS` / `DATABASE_MAX_CONNECTIONS` | `1` / `32` |
| `SMTP_HOST` / `SMTP_PORT` / `SMTP_TLS_MODE` | `smtp.gmail.com` / `465` / `implicit` |
| `EMAIL_CODE_TTL_MINUTES` | `10` |
| `EMAIL_RESEND_SECONDS` | `60` |
| `EMAIL_MAX_ATTEMPTS` / `EMAIL_MAX_SENDS_PER_HOUR` | `5` / `5` |
| `STORAGE_MAX_UPLOAD_BYTES` | `17179869184`（16 GiB） |
| `STORAGE_MAX_ZIP_ENTRIES` | `10000` |
| `STORAGE_MAX_RELATIVE_PATH_CHARS` | `2048` |
| `STORAGE_MAX_TEXT_EDIT_BYTES` | `5242880`（5 MiB） |
| `STORAGE_ENCRYPTED_BLOCK_BYTES` | `4194304`（4 MiB） |
| `STORAGE_CRYPTO_PARALLELISM` | `4` |

配置只在进程启动时读取；修改 `.env` 不会热加载。先保留受限权限的备份，再通过
`systemctl restart nas-server` 使其生效。生产文件中不应再出现已删除的
`STORAGE_ALLOW_PLAINTEXT_READ`，即使旧脚本残留该变量，新版本也不会读取它。

生成三个互不相同的秘密：

```zsh
openssl rand -base64 48
openssl rand -base64 48
openssl rand -base64 32
```

不要把终端输出截图或复制到聊天、Issue、提交记录。修改 `JWT_KEY` 会立即使所有 JWT 和
下载票据失效；修改 `EMAIL_CODE_PEPPER` 会使所有尚未使用的验证码失效。修改或丢失
`STORAGE_MASTER_KEY` 会使现有加密文件永久无法解密；迁移机器时必须通过受保护的秘密
管理渠道原样迁移该密钥。

| 配置变化 | 影响与交接要求 |
|---|---|
| `JWT_KEY` | 所有 Access Token、下载票据失效；用户需要重新认证 |
| `EMAIL_CODE_PEPPER` | 未完成的邮箱挑战全部失效；已完成账户不受影响 |
| `SMTP_PASSWORD` | 只影响后续邮件；在 Google 撤销旧应用密码后再部署新值 |
| `DATABASE_URL` | 不迁移数据；切换前必须备份、导入并验证新数据库 |
| `STORAGE_ROOT` | 不迁移数据；错误路径会表现为空文件区 |
| `STORAGE_MASTER_KEY` | 不支持直接轮换；错误值会让所有现有加密文件认证失败 |
| `STORAGE_ENCRYPTED_BLOCK_BYTES` | 只影响新上传文件；现有文件按各自清单读取 |
| `STORAGE_CRYPTO_PARALLELISM` | 重启后生效；过高会增加 CPU、内存和调度竞争 |

## Gmail SMTP 示例

Google 账号需要开启两步验证并创建应用专用密码。页面显示的
`aaaa bbbb cccc dddd` 只为便于阅读，写入环境变量时移除空格：

```dotenv
SMTP_HOST=smtp.gmail.com
SMTP_PORT=465
SMTP_TLS_MODE=implicit
SMTP_USERNAME=your-account@gmail.com
SMTP_PASSWORD=replace-with-16-character-app-password
SMTP_FROM="Nas Server <your-account@gmail.com>"
```

这里不能使用 Google 登录密码。应用专用密码泄露后应立即在 Google 账号中撤销并生成
新的密码。

服务器迁移到新的局域网 IPv4 或公网 IPv6 时，Gmail SMTP 配置通常不需要修改，因为
客户端主动连接 `smtp.gmail.com`。需要修改的是 DNS A/AAAA、路由/防火墙、Nginx 和
内网 split DNS。只有邮件服务商配置了来源 IP 白名单时，才需要同步更新白名单。

SMTP 与 HTTPS 证书续期互相独立。当前 HTTPS 证书使用 acme.sh、Porkbun DNS API 和
Let's Encrypt DNS-01 自动续期；证书操作见 [DEPLOYMENT_UBUNTU.md](DEPLOYMENT_UBUNTU.md)。

## PostgreSQL 初始化和重建

首次初始化：

```zsh
psql "$DATABASE_URL" -f schema.sql
```

无生产数据时完全重建：

```zsh
dropdb --if-exists UserData
createdb UserData
psql "$DATABASE_URL" -f schema.sql
```

数据库名、用户和密码必须与 `DATABASE_URL` 一致。已经有真实数据后不要使用重建命令，
应编写版本化迁移并先备份。

只删除测试用户时，外键会级联删除其 Refresh Token 和关联验证码：

```sql
DELETE FROM "Users" WHERE lower("Email") = lower('test@example.com');
```

开发阶段解除某邮箱的验证码冷却/每小时次数限制：

```sql
DELETE FROM "EmailVerificationChallenges"
WHERE lower("Email") = lower('test@example.com');
```

这会同时使该邮箱当前未使用的验证码失效，只应用于你明确控制的测试账户。进程内的 IP
短周期认证限流需要等待窗口结束或重启服务；生产环境不应为了绕过攻击限流而重启。

## 存储配置

当前 Ubuntu 生产部署的实际存储根为：

```text
/var/opt/cloudstorage/users
```

客户端逻辑文件最终以加密块目录保存。例如逻辑路径：

```text
/Music/《首都》/01_飞车.aif
```

对应物理路径：

```text
<STORAGE_ROOT>/<user UUID>/Music/《首都》/01_飞车.aif.dir/
├── .nas-file-v1.json
├── 01_飞车.aif.block1
└── 01_飞车.aif.block2
```

2.0.1 起只识别带认证清单的加密容器。遗留明文文件仍位于原路径，但不能被直接列表、
下载、预览、编辑、复制、删除或加入目录 ZIP；服务不会自动迁移、改名或删除它们。
重新上传同名内容会创建独立 AES 容器并成为客户端可见版本，原明文仍保持不变。用户
明确递归删除上级目录或账户时，该范围内的所有数据仍会被删除。详见
[ENCRYPTED_STORAGE.md](ENCRYPTED_STORAGE.md)。

修改 `STORAGE_ROOT` 不会搬迁旧文件。切换前应停止服务、复制目录并核对所有权；否则用户
会看到一个新的空根目录。迁移后还必须恢复 `nas` 用户的目录所有权和 systemd 写入权限。

### 主密钥备份要求

`STORAGE_MASTER_KEY` 必须 Base64 解码为恰好 32 字节。至少维护一份与在线主机隔离、经过
访问控制并定期验证可读取的备份；备份不能与数据快照放在同一个仅有的卷上。验证备份时
只比较安全渠道中的指纹或长度，不把密钥打印到终端记录。恢复演练应在隔离的测试存储和
测试数据库进行，禁止拿唯一生产数据试错。
