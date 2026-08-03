# NasClientMac 架构说明

## 状态与依赖方向

```text
SwiftUI View → @MainActor AppModel → APIClient actor → URLSession → NasServer
                         ├─ SwiftData（设置、历史）
                         └─ Keychain（令牌）
```

View 只发出用户意图并渲染不可变快照。`AppModel` 是选择、目录、提示和传输进度的唯一
界面状态源；`APIClient` 独占服务器地址、会话凭据和 Refresh Token 轮换任务。不得在
View 中直接读取 Keychain、拼 URL 或启动第二套网络会话。

NasServer 2.0 的 AES 块存储完全位于服务端。客户端继续使用逻辑路径、明文长度和原有
Range API，不解析 `.dir`、清单或 `.blockN`，也不接收、缓存或备份存储主密钥。
NasServer 2.0.1 只向协议暴露认证加密容器，旧明文格式的移除不会改变 macOS API 模型。

## 启动与会话恢复

应用先读取 SwiftData 中的服务器地址和最近目录，再按完整服务器 URL 从 Keychain 查找
对应会话。不同服务器使用不同 Keychain account，避免向错误主机发送令牌。若 Access
Token 即将到期，API actor 会先刷新；并发 401 共享同一个刷新任务。

目录刷新设置有限等待并在失败时清除 loading 状态。CFNetwork 的代理、TLS和本地网络
错误转换为可执行的中文提示，不能让文件页面无限显示加载动画。

## 大文件传输

上传使用 `URLSession.upload(for:fromFile:delegate:)`，下载使用
`download(from:delegate:)`。系统负责文件流和临时文件，应用不把完整文件读入 `Data`。

delegate 以单调时钟产生进度样本，并限制为约每 200 ms 一次。`TransferRateEstimator`
计算指数平滑当前速度和累计平均速度；只有总大小可信时才显示百分比。回调先离开锁，再
切回 MainActor 更新状态，避免死锁和高频 SwiftUI 重组。

下载完成后，`DownloadedFileInstaller` 只写入保存面板授权的目标 URL。覆盖时使用目标卷
的 item replacement directory 和原子替换，不在用户目录自行创建隐藏旁路文件。

上传和下载由 `AppModel` 以最多 3 个任务的有界队列调度。批量下载要求用户授权目标
目录，先检查目录内同名文件并明确确认，再让每个任务独立下载和原子安装。服务端会并行
接收普通上传，并只在最终提交时短暂持有用户级锁。

## 媒体预览

图片和音视频先通过现有受认证下载通道流式进入受控临时目录，不把 Access Token 或短期
下载票据交给播放器。图片使用 ImageIO 解码并允许 SwiftUI 高动态范围显示；音视频交给
AVPlayer/AVPlayerView，因此 HEIC HDR、Dolby、AIFF、FLAC 和 MOV 的实际支持由当前 macOS、
硬件及输出设备能力决定。关闭预览立即清理文件；单文件限制 8 GiB，并预留 128 MiB
临时空间。受控临时文件保留远端扩展名，为 AVFoundation 提供可靠容器类型提示。
ImageIO 以最大边长 8192 像素进行有界缩略解码，避免超大图片造成内存峰值；明确像素
尺寸的 AppKit 文档视图负责初始适配、滚动和 0.02×–8× 原生缩放，避免 SwiftUI 双轴
无界布局造成图片异常放大与裁切。

## macOS 安全边界

- 密码和验证码只存在于当前 View 状态；令牌只进入 Keychain。
- 永久删除账户要求再次输入当前密码和精确账户邮箱；服务端确认数据与账户均已删除后，
  客户端才清理 Keychain 会话并返回登录界面。
- SwiftData 仅保存非秘密设置、最后目录和有限条传输历史。
- App Sandbox 只声明客户端网络和用户选择文件读写。
- 公网目标必须 HTTPS；HTTP 只允许回环、私有网段和明确的局域网名称。
- 客户端使用系统证书信任，不实现忽略证书错误的 delegate。
- macOS“完全磁盘访问”不能替代 security-scoped URL 授权。
- 十六进制编辑使用与文件总大小无关的 4 KiB 分页，并只允许等长覆盖；保存携带原分页
  SHA-256，冲突时要求重新载入，不静默覆盖其他设备修改。

## 选择与渲染原则

文件行选择仅由 `AppModel.selection` 驱动。整行使用统一命中区域；不要再叠加 List 原生
selection 背景或同步网络操作，否则会重新出现点击延迟、双层颜色或灰蓝不一致。空状态
必须占满 detail 区域，才能真正水平、垂直居中。

## 变更验证

1. 执行 Swift Testing 单元测试，特别是地址规则、路径、速度估算和下载替换测试。
2. 执行文件行单击、双击 UI 测试。
3. 使用无签名 Release 构建检查编译，再以固定 bundle identifier 做 ad-hoc 签名。
4. 分别测试已知/未知 Content-Length、失败、取消、覆盖和跨卷保存。
5. 检查应用包包含完整 AppIcon 和 `NSLocalNetworkUsageDescription`。
