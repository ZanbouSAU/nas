# NasClientAndroid 架构说明

## 状态与依赖方向

```text
Compose → AppViewModel / StateFlow → ApiClient → OkHttp → NasServer
                    ├─ PreferencesRepository（非秘密设置、历史）
                    ├─ SecureSessionStore（Keystore 加密令牌）
                    └─ ContentResolver（用户选择的文件 URI）
```

Compose 页面只观察不可变 `AppUiState` 并提交事件。ViewModel 编排协程、选择和传输记录；
网络客户端拥有服务器地址、会话和 Refresh Token mutex。UI 不持有明文长期令牌，也不
直接打开任意文件路径。

NasServer 2.0 的 AES 块存储完全位于服务端。客户端继续使用逻辑路径、明文长度和原有
Range API，不解析 `.dir`、清单或 `.blockN`，也不接收、缓存或备份存储主密钥。
NasServer 2.0.1 只向协议暴露认证加密容器，旧明文格式的移除不会改变 Android API 模型。

## 网络和认证

服务器地址在解析和 OkHttp interceptor 两层校验。公网 HTTP、URL 用户信息、查询参数、
片段和控制字符被拒绝；重定向关闭，防止 Authorization 或一次性下载票据跨主机泄露。

Access Token 接近过期或请求返回 401 时进入单一 Refresh Token mutex。获得锁后必须重新
读取当前 credential，因为等待期间其他请求可能已完成轮换。JSON 和错误正文有独立大小
上限，文件正文则走流式 API。

## Content URI 与传输进度

上传通过 `ContentResolver.openInputStream` 和 Okio 以 1 MiB 顺序读取块写入请求体，
减少高速局域网下 ContentProvider/Okio 的交接次数；Okio 仍按完整 segment 及时发往
套接字。下载以 64 KiB 有界块从响应流写入用户授权的目标 URI。不能把 `content://`
转换为假定存在的本地文件路径，也不能为计算速度重复读取文件。

`TransferProgressReporter` 使用 `System.nanoTime()`，发送起始、节流中间和强制完成
样本。中间样本约每 200 ms 一次，降低 StateFlow 更新和 Compose 重组成本。
`TransferRateEstimator` 用指数移动平均显示当前速度，同时保留全程平均速度。响应或
Provider 未提供可信长度时，只显示字节数与速度，不伪造百分比。

## 本地数据安全

- Android Keystore 生成不可导出的 AES-256-GCM 密钥，加密持久化会话。
- 密码和验证码不使用 `rememberSaveable`，不会进入 saved instance state。
- 账户永久删除要求当前密码和精确邮箱双重确认；成功后立即清除 Keystore 会话。
- 令牌、DataStore 和传输历史禁止备份及设备迁移。
- URI 权限只在当前用户操作需要的生命周期内使用。
- Release 启用 R8 优化、混淆和资源压缩；签名材料始终位于仓库外。

## 多选、媒体与并发规则

- `selectedPaths` 是当前目录选择的唯一状态；单项操作只在恰好选择一个项目时开放，批量
  移动/复制把输入解释为目标目录并保留各项目原名称。
- 同一时间最多三个上传和三个下载，避免移动设备、无线链路和文件 Provider 过载；普通
  上传在服务端并行暂存，只在原子提交阶段短暂串行。
- Refresh Token 轮换串行，普通文件传输不持有认证 mutex。
- 每个传输使用独立 UUID、速率估算器和不可变 UI 项；完成或失败都必须在 `finally` 中移除。
- 网络和 ContentResolver I/O 在 IO dispatcher，主线程只处理轻量状态更新。
- 图片先经过受认证下载进入应用私有缓存，解码最大边长限制为 4096 像素。音视频不再
  整体落盘：自定义 Media3 `DataSource` 为每次打开或 seek 获取新的路径限定短期票据，
  再通过单段 HTTP Range 边下边播。Access Token 不进入 UI/播放器，短票据也不被长期
  复用；服务端 Nginx 模板禁止记录票据 URL。播放器释放时立即关闭 OkHttp 响应，全屏
  模式退出时恢复系统栏。具体容器与编码支持仍由设备系统解码器能力决定。
- 十六进制编辑器只保留当前 4 KiB 分页；服务端使用读取响应的 SHA-256 校验原分页后
  才允许等长覆盖，避免大文件内存放大、越界写入和跨设备静默覆盖。每行字节数按窗口
  宽度和系统字体缩放从 4–16 中选择，并在当前分页内固定；十六进制与 ASCII 地址列均
  使用 Android 系统等宽字体，避免自动折行和比例字体造成的视觉错位。

## 变更验证

1. 运行单元测试、lint、Debug 与 Release 构建。
2. 测试已知和未知内容长度、Provider 返回 null、网络中断、401 刷新和覆盖上传。
3. 用 `zipalign -c -P 16` 与 `apksigner verify --print-certs` 验证最终 APK。
4. 核对证书 SHA-256 指纹与离线记录一致。
5. 确认 APK 不包含 keystore、密码、`.env`、本地地址秘密或调试日志。
