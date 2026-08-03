# NasClientWindows 架构说明

## 状态与依赖方向

```text
MainWindow / WinUI controls
          │ user intent + rendered snapshots
          ▼
MainViewModel ─────────────── SettingsRepository
          │                         │
          ▼                         └─ LocalFolder/state.json（非秘密）
NasApiClient ─────────────── SecureCredentialStore
          │                         │
          ▼                         └─ DPAPI LOCAL=user（会话）
SocketsHttpHandler → TLS/HTTP → NasServer
```

`MainWindow` 只拥有 WinUI 生命周期、系统选择器、ContentDialog 和媒体控件；业务状态集中在
`MainViewModel`。ViewModel 不拼接 HTTP URL、不读取 DPAPI 文件，也不接触服务端物理存储。
`NasApiClient` 独占地址、会话、刷新锁和 HttpClient 连接池。

NasServer 2.0.1 的 AES-256-GCM 分块容器完全位于服务端。Windows 客户端只处理逻辑相对
路径、明文长度、普通上传/下载、文本和 Range/二进制分页；不得解析 `.dir`、清单、
`.blockN`，也不得保存 `STORAGE_MASTER_KEY`。

## 会话与跨服务器隔离

规范化服务器地址是 DPAPI 会话的账户键，落盘文件名为该键的 SHA-256。切换地址时
`NasApiClient` 清空内存会话并递增 generation，再载入新地址自己的凭据。

每个认证请求绑定不可变的 `(ServerAddress, generation, credential)` 快照。即使 UI 请求与
服务器切换极端并发，重试前也必须确认 generation 和地址未变；旧 Access Token 或
download ticket 不会进入新主机请求。

Access Token 在到期前 30 秒主动刷新，401 时也可触发刷新。`_refreshGate` 只串行
Refresh Token 的单次轮换；获取锁后重新检查当前 Token，等待者复用首个刷新结果。普通
上传、下载和文件操作不持有刷新锁。

## HTTP 与有界内存

`SocketsHttpHandler` 禁用重定向和 Cookie，单主机最多 6 个连接，连接超时 15 秒并定期
轮换连接池。普通 JSON 请求 30 秒超时、响应最多 2 MiB；错误正文只读取 64 KiB，避免
代理 HTML 或恶意响应造成内存放大。日期和字段通过 source-generated System.Text.Json
元数据处理，兼容 Release 裁剪。

上传由 `ProgressFileContent` 从本地文件顺序读取 128 KiB 池化缓冲并写入套接字；下载用
`ResponseHeadersRead` 直接写受控临时文件。两者资源边界为 1 小时，进度约 200 ms 采样。
ViewModel 只创建最多 3 个 worker，不按选择数创建无界连接或协程。

## 本地写入与持久化

- 会话 JSON 先由 Windows DPAPI `LOCAL=user` 加密，再随机临时文件 + 同目录原子改名；
- 明文凭据序列化字节在保护后清零，密码/验证码不进入设置、日志或历史；
- `state.json` 只保存主题、服务器地址、最后邮箱/逻辑目录和最多 500 条传输记录；
- 下载先写 `ApplicationData.TemporaryFolder/Downloads`，再复制到目标卷随机暂存文件，刷新
  后用 `File.Move(..., overwrite:true)` 原子替换；失败尽力清理；
- 媒体预览上限 8 GiB，并预留 128 MiB 临时空间；关闭对话框立即释放播放器和临时文件。

## WinUI 设计

登录页延续 Mac 的浅色蓝—白—绿色、深色黑—紫—绿色语义；应用主框架使用 Mica、
NavigationView、CommandBar、InfoBar 和系统主题资源。卡片、圆角、选择、焦点、键盘及高
对比度行为交给 WinUI 控件，不模拟 macOS Liquid Glass、阴影或自定义标题栏。

文件 ListView 使用原生 Extended selection。ViewModel 以逻辑路径作为唯一选择状态；搜索、
排序或集合重建时 UI 暂停 SelectionChanged 回写并按路径恢复，避免选择延迟、丢失或双重
状态。未知 Content-Length 使用不确定 ProgressBar，只显示字节与速率。

## 系统媒体能力

图片由 Windows Imaging Component/BitmapImage 解码，音视频由 Media Foundation/
MediaPlayer 播放。HEIC、AVIF、Dolby、FLAC、MOV 等能力取决于 Windows 版本、已安装编解码
扩展、硬件与输出链路；应用只能报告系统不支持，不能承诺所有设备必然可用。
