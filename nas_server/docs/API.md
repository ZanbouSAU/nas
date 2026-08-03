# NasServer HTTP API

本文档描述当前 Rust/Axum 服务与 macOS、Android 客户端之间的稳定契约。JSON 字段统一
使用 `camelCase`，时间使用 UTC ISO 8601，文件路径使用 `/` 分隔的用户根目录相对路径。

## 通用规则

- 基地址：本机开发为 `http://127.0.0.1:6182`；当前公网 IPv4、IPv6 入口分别为
  `https://apiv4.lukasau.forum:8443` 和 `https://apiv6.lukasau.forum:8443`。
- 认证：需要登录的端点使用 `Authorization: Bearer <accessToken>`。
- 请求标识：服务端生成或透传 `X-Request-ID`，排障时应同时记录它和响应状态。
- 错误响应：非 2xx JSON 为 `{"message":"可公开的错误说明"}`。
- 路径：空字符串表示用户根目录；不得包含绝对路径、`.`、`..`、控制字符、反斜杠或
  跨平台保留设备名。
- 根路径 `/` 没有页面，返回 `404` 是正常行为。

常见状态码：

| 状态 | 含义 |
|---|---|
| `400` | 参数、密码、验证码或路径不合法 |
| `401` | Access Token、Refresh Token、下载票据失效 |
| `404` | 文件或目录不存在 |
| `409` | 邮箱、文件名或目标路径冲突 |
| `413` | 上传或文本内容超过配置限制 |
| `415` | 文件不是允许在线编辑的 UTF-8 文本 |
| `429` | IP、重发冷却或每小时邮件次数限制 |
| `500` | 内部错误；详细原因只查看服务端日志 |

## 认证 API

| 方法与路径 | 认证 | 请求 | 成功响应 |
|---|---:|---|---|
| `POST /api/auth/register/code` | 否 | `{"email":"..."}` | `ChallengeResponse` |
| `POST /api/auth/register` | 否 | `RegisterRequest` | `AuthResponse` |
| `POST /api/auth/login` | 否 | `{"email":"...","password":"..."}` | `ChallengeResponse` |
| `POST /api/auth/login/verify` | 否 | `VerificationRequest` | `AuthResponse` |
| `POST /api/auth/password/forgot` | 否 | `{"email":"..."}` | `ChallengeResponse` |
| `POST /api/auth/password/reset` | 否 | `ResetPasswordRequest` | `{"message":"..."}` |
| `POST /api/auth/email/change/code` | 是 | `{"newEmail":"...","currentPassword":"..."}` | `ChallengeResponse` |
| `POST /api/auth/email/change` | 是 | `VerificationRequest` | `AuthResponse` |
| `POST /api/auth/refresh` | 否 | `{"refreshToken":"..."}` | 新的 `AuthResponse` |
| `POST /api/auth/logout` | 是 | `{"refreshToken":"..."}` | `{"message":"..."}` |
| `POST /api/auth/logout-all` | 是 | `{}` | `{"message":"..."}` |
| `DELETE /api/auth/account` | 是 | `{"currentPassword":"..."}` | `{"message":"..."}` |

核心模型：

```json
{
  "challengeId": "UUID",
  "expiresAt": "2026-07-31T00:00:00Z",
  "resendAfterSeconds": 60,
  "message": "验证码已发送"
}
```

```json
{
  "accessToken": "short-lived-jwt",
  "refreshToken": "single-use-opaque-token",
  "expiresAt": "2026-07-31T00:15:00Z",
  "email": "user@example.com"
}
```

注册请求：

```json
{
  "email": "user@example.com",
  "password": "minimum-8-bytes",
  "confirmPassword": "minimum-8-bytes",
  "verificationCode": "123456",
  "fullName": "Optional Name",
  "challengeId": "UUID"
}
```

验证码请求使用签发时返回的 `challengeId`。六位验证码只接受 ASCII 数字。密码按 UTF-8
字节计数，必须为 8–72 字节，以符合 BCrypt 输入上限。

登录分为两步：密码正确只签发登录挑战，不返回 JWT；`/login/verify` 验证邮箱代码后才
创建会话。Refresh Token 每次使用都会轮换；并发重复使用旧令牌会被视为重放并撤销该
用户全部会话。

永久删除账户必须重新提交当前密码。成功响应只会在用户存储目录已经同步递归删除、数据库
用户行及其级联令牌/验证码记录已经删除后返回。该操作不可恢复；SSD、文件系统快照和备份
中的历史块不属于在线服务可执行的安全擦除范围，应由部署方的快照与备份保留策略处理。

## 文件 API

除 `download-by-ticket` 外均需要 Bearer Token。

NasServer 2.0 的 AES 分块存储对协议透明：列表仍返回逻辑文件名和明文大小，上传 Body、
下载 Body、Range 偏移、文本内容与二进制分页均为明文语义。客户端不得依赖服务端 `.dir`、
清单或 `.blockN` 物理路径，也不会接收存储主密钥。

2.0.1 起普通磁盘文件不属于 API 命名空间，所有文件响应只来自通过认证的加密容器；遗留
明文不能作为文件目标直接访问或删除。用户明确递归删除其上级目录或账户时，服务仍会
删除该范围内的所有数据。客户端协议和逻辑路径格式不变。

`.nas-file-v1.json` 是保留路径段；API 不允许上传或创建该名称，也不允许通过构造 `.dir`
路径访问加密容器中的清单或块。此类请求按非法路径或不存在处理。

| 方法与路径 | 参数或请求 | 说明 |
|---|---|---|
| `GET /api/files/list?path=` | `path` 可省略 | 浏览目录 |
| `POST /api/files/mkdir` | `{"path":"dir"}` | 递归创建目录 |
| `POST /api/files/new-file` | `{"path":"file.txt"}` | 原子创建空文件 |
| `PUT /api/files/upload?path=&overwrite=` | 原始二进制 Body | 流式上传 |
| `POST /api/files/upload-zip?path=&overwrite=` | ZIP 二进制 Body | 上传并安全解压 |
| `POST /api/files/move` | `TransferRequest` | 移动或重命名 |
| `POST /api/files/copy` | `TransferRequest` | 复制文件或目录 |
| `DELETE /api/files/delete?path=&recursive=` | Query | 删除文件或目录 |
| `GET /api/files/text?path=` | Query | 读取受限大小的严格 UTF-8 文本 |
| `POST /api/files/text` | `{"path":"...","content":"..."}` | 原子保存文本 |
| `GET /api/files/binary?path=&offset=&length=` | Query | 分页读取任意文件的二进制数据 |
| `POST /api/files/binary` | `SaveBinaryChunkRequest` | 校验原分页 SHA-256 后等长覆盖 |
| `GET /api/files/download?path=` | Query，可带单段 `Range` | Bearer 直接下载 |
| `POST /api/files/download-ticket?path=&inline=` | Query | 获取短期下载票据 |
| `GET /api/files/download-by-ticket?ticket=` | Query | 无 Header 下载，供系统下载 API 使用 |

普通上传的网络接收阶段会写入用户根目录下的随机暂存文件，且不会持有用户级变更锁；
不同设备、同一账户的多个文件可同时上传。只有符号链接复查、覆盖冲突检查和原子改名的
最终提交阶段会短暂串行。普通文件下载不获取变更锁，并支持单段 `Range`，可供播放器
按需读取和拖动定位。

二进制分页默认 4 KiB，单次上限 64 KiB，响应中的 `dataBase64` 是分页字节，`sha256`
是这些字节的小写 SHA-256。保存请求必须携带读取时的 `expectedSha256`，且不能插入、
删除或越过文件末尾；同一范围已被其他设备修改时返回 `409`。客户端因此可编辑任意大小
文件，同时内存占用与文件总大小无关。

```json
{
  "path": "Documents/sample.bin",
  "offset": 4096,
  "expectedSha256": "64-lowercase-hex-characters",
  "dataBase64": "AAH+/w=="
}
```

下载票据是短期、账户版本及路径限定的 bearer capability。反向代理不得记录
`download-by-ticket` 的查询字符串；仓库 Nginx 模板已对该 location 关闭 access log。

移动和复制请求：

```json
{
  "source": "old/path.txt",
  "dest": "new/path.txt",
  "overwrite": false
}
```

列表响应：

```json
{
  "path": "",
  "entries": [
    {
      "name": "Documents",
      "path": "Documents",
      "isDirectory": true,
      "size": 0,
      "modifiedAtUtc": "2026-07-31T00:00:00Z"
    }
  ]
}
```

目录下载动态生成 ZIP。客户端不应假设响应存在 `Content-Length`。上传和下载必须流式
处理，不能为了显示进度而把整个文件读入内存。客户端可以有界并发上传不同文件；服务端
并行写入独占暂存文件，只在最终路径复查和原子提交时短暂串行。同一路径并发且
`overwrite=false` 时只有一个请求能成功。

## 客户端兼容约束

- 切换服务器地址时必须清除内存会话；凭据以规范化服务器地址隔离保存。
- Access Token 过期前 30 秒可提前刷新，但同一客户端内只允许一个刷新操作。
- HTTP 仅用于回环、Android 模拟器、私有局域网、链路本地或 `.local` 主机；公网必须
  HTTPS。
- 客户端可按扩展名决定是否显示“编辑文本”，服务端的严格 UTF-8 和大小检查才是最终
  安全边界。
