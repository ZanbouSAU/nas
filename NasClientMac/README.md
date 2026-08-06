# NasClientMac

`nas_server` 的原生 macOS 客户端，使用 Swift 6、SwiftUI、SwiftData、
Swift Testing 与 XCTest UI Tests。应用部署目标为 macOS 26.0，当前使用 macOS 26.5
SDK 构建。

更详细的状态、网络、传输和沙盒边界见 [架构文档](docs/ARCHITECTURE.md)；接手开发前请读
[上下文交接清单](docs/HANDOFF.md)。

## 架构

```text
NasClientMac/
├── App/AppModel.swift          @MainActor 单一状态源和业务编排
├── Networking/APIClient.swift  Actor 隔离的 API、刷新和流式传输
├── Networking/ServerAddress.swift  HTTPS/局域网 HTTP 安全边界
├── Security/KeychainStore.swift    每服务器隔离的会话凭据
├── Models/                     API 与 SwiftData 模型
├── Utilities/RemotePath.swift  客户端路径规范化
└── Views/                      认证、浏览器、对话框、主题和记录
```

状态流向为 `SwiftUI View → AppModel → APIClient → NasServer`。View 不直接访问 Keychain
或拼装 URL；服务器地址、令牌轮换和错误响应都集中在网络层。

## 功能

- 注册、登录、自动刷新 JWT、当前设备退出、所有设备退出和永久删除账户。
- 文件与目录浏览、搜索、排序、新建、移动、重命名、复制和递归删除。
- 支持 Command/Shift 多选、全选，以及批量移动、复制、删除和下载；批量目录下载为 ZIP。
- 流式上传文件、上传并安全解压 ZIP、文件及目录 ZIP 下载。
- 上传和下载期间显示文件名、百分比、当前速度、平均速度与已传输大小；服务端没有
  提供总大小时仍显示速度和已传输大小，但不显示误导性的百分比。
- 上传和下载分别采用最多 3 个并发任务的有界队列；选择再多文件也不会创建无界连接。
- 图片使用 ImageIO/SwiftUI 系统 HDR 管线预览，音视频使用 AVFoundation/AVKit；系统及
  硬件支持时可播放 HEIC/HEIF HDR、Dolby Vision/Audio、AIFF、FLAC 和 MOV。
- 服务端严格 UTF-8 校验后的文本读取与编辑。
- 所有非目录文件均支持 4 KiB 分页十六进制预览和等长编辑，并通过分页 SHA-256
  检测其他设备的并发修改。
- SwiftData 保存非敏感设置和最近 500 条传输记录。
- 手动亮色/暗色切换，使用 macOS 26 原生 Liquid Glass 和动画。

## 连接策略

服务器地址可在应用左下角设置：

- 公网域名或公网 IP 必须使用 `HTTPS`。
- `HTTP` 仅允许回环地址、私有局域网地址、`.local` 地址和无点局域网主机名。
- 默认开发地址为 `http://127.0.0.1:6182`。
- App Transport Security 只开启 `NSAllowsLocalNetworking`，没有启用全局
  `NSAllowsArbitraryLoads`。

生产环境应按 `nas_server/README.md` 的建议，在可信反向代理上终止 TLS。
客户端使用系统 TLS 信任链，不接受无效或自签名证书。

当前测试服务器地址是：

```text
https://testapiv4.lukasfkmentt.forum:8443
```

需要强制 IPv6 时可使用
`https://testapiv6.lukasfkmentt.forum:8443`。

## 安全与性能

- 访问令牌和刷新令牌只写入本机 Keychain，且仅在设备解锁时可用，不进入 SwiftData。
- App Sandbox 与 Hardened Runtime 保持启用，仅声明出站网络和用户选择文件读写权限。
- URLSession 复用连接；上传使用 `upload(for:fromFile:)`，下载使用系统临时文件，
  大文件不整体加载进内存。
- 上传使用 `URLSessionTaskDelegate.didSendBodyData`，下载使用
  `URLSessionDownloadDelegate.didWriteData` 获取系统传输进度；界面速率采用平滑采样，
  不通过重复读取文件来估算速度。
- 下载先由 URLSession 流式写入系统临时文件，再写入保存面板授权的准确目标 URL；
  覆盖已有文件时使用 Foundation 为目标卷提供的 `itemReplacementDirectory` 后原子
  替换，不在用户目录创建未授权的旁路暂存文件，也支持目标位于其他卷。macOS 的
  “完全磁盘访问”属于隐私控制，不能代替 App Sandbox 的安全作用域授权。
- 客户端和服务端双重检查相对路径、控制字符、跨平台保留名及危险路径段。
- 文件类型由 Uniform Type Identifiers 保守判断；真正的文本内容由服务端严格 UTF-8
  检查，未知类型也可以显式“尝试作为文本打开”。
- 未使用第三方运行时依赖，避免额外供应链和版本维护面。
- 媒体预览先流式下载到受控临时目录，关闭预览即清理；单个预览上限 8 GiB，并在开始前
  检查临时卷可用空间。临时文件保留原始扩展名以便 AVFoundation 正确识别 MP4/MOV，
  但不会向播放器暴露 JWT 或短期下载票据。图片使用原生 `NSScrollView` 自动适配窗口，
  支持触控板捏合缩放与双指滚动查看。

## 构建与测试

当前迭代版本为 `2.0.1`（build 4）。

```sh
xcodebuild \
  -project NasClientMac.xcodeproj \
  -scheme NasClientMac \
  -destination 'platform=macOS,arch=arm64' \
  build

xcodebuild \
  -project NasClientMac.xcodeproj \
  -scheme NasClientMac \
  -destination 'platform=macOS,arch=arm64' \
  test
```

首次运行时，在服务器启动并完成 PostgreSQL schema 导入后，可直接注册首个账户。

只构建不签名的 arm64 Release：

```zsh
xcodebuild \
  -project NasClientMac.xcodeproj \
  -scheme NasClientMac \
  -configuration Release \
  -destination 'platform=macOS,arch=arm64' \
  -derivedDataPath /tmp/NasClientMacRelease \
  CODE_SIGNING_ALLOWED=NO \
  build
```

产物位于：

```text
/tmp/NasClientMacRelease/Build/Products/Release/NasClientMac.app
```

`CODE_SIGNING_ALLOWED=NO` 的原始产物只有 linker 临时签名，代码身份可能显示为
`NasClientMac`，不应直接作为最终测试包，否则 macOS 可能把它视为另一应用并丢失已有
的本地网络授权。没有 Apple Developer ID 时，应先使用固定 bundle identifier 做
ad-hoc 签名：

```zsh
codesign --force --deep --sign - --options runtime \
  --identifier com.Lukas.NasClientMac \
  --entitlements NasClientMac/NasClientMac.entitlements \
  /tmp/NasClientMacRelease/Build/Products/Release/NasClientMac.app
codesign --verify --deep --strict --verbose=2 \
  /tmp/NasClientMacRelease/Build/Products/Release/NasClientMac.app
```

ad-hoc 签名仍没有公证，其他机器会显示 Gatekeeper 警告。不要为了绕过警告而关闭整机
Gatekeeper。每次应用代码改变后签名哈希也会改变，macOS 可能再次询问本地网络权限。

## 持久化与隐私

- SwiftData：主题、服务器地址、最后目录和最多 500 条传输记录。
- Keychain：Access Token、Refresh Token、到期时间和当前邮箱。
- 密码、邮箱验证码：只存在于当前 View 状态，不写入 SwiftData。
- 下载：先进入受控临时目录，再写入用户选择的目标；失败时清理临时文件。

切换服务器地址会清空内存会话并按新地址加载独立的 Keychain 账户，防止把 A
服务器令牌发送给 B 服务器。

## 常见问题

| 现象 | 检查 |
|---|---|
| 局域网请求失败 | 系统设置 → 隐私与安全性 → 本地网络是否允许 NasClientMac |
| TLS 失败 | 地址是否与证书域名一致；是否误用自签名证书 |
| 关闭代理程序后 TLS 超时 | 检查代理端口是否仍写在启动环境或系统网络代理中；当前 IPv4 地址应为 `https://apiv4.lukasau.forum:8443` |
| 新 Release 突然失去局域网权限 | 不要直接运行 linker 临时签名产物；按上文使用固定 identifier 做 ad-hoc 签名并重新允许本地网络 |
| 选择文件行延迟或颜色不一致 | 保持行选择由 `AppModel.selection` 单一驱动，不叠加 List 原生选择背景 |
| 登录突然失效 | Refresh Token 可能已轮换、重放或被“退出所有设备”撤销 |
| 无传输记录没有居中 | 空状态容器必须获得可用区域的最大宽高，而不是只包裹文字 |

## 发布注意事项

`DesignAssets/` 保存图标
原始素材，`Assets.xcassets/AppIcon.appiconset/` 保存生成后的 macOS 多尺寸图标。发布前
应同时检查 `Info.plist`、AppIcon 内容和 Release scheme。
客户端使用系统 TLS 信任链，不接受无效或自签名证书。

当前测试服务器地址是：

```text
https://apiv4.lukasau.forum:8443
```

当前 TCP 443 由其他服务占用，因此必须保留 `:8443`。需要强制 IPv6 时可使用
`https://apiv6.lukasau.forum:8443`。

## 安全与性能

- 访问令牌和刷新令牌只写入本机 Keychain，且仅在设备解锁时可用，不进入 SwiftData。
- App Sandbox 与 Hardened Runtime 保持启用，仅声明出站网络和用户选择文件读写权限。
- URLSession 复用连接；上传使用 `upload(for:fromFile:)`，下载使用系统临时文件，
  大文件不整体加载进内存。
- 上传使用 `URLSessionTaskDelegate.didSendBodyData`，下载使用
  `URLSessionDownloadDelegate.didWriteData` 获取系统传输进度；界面速率采用平滑采样，
  不通过重复读取文件来估算速度。
- 下载先由 URLSession 流式写入系统临时文件，再写入保存面板授权的准确目标 URL；
  覆盖已有文件时使用 Foundation 为目标卷提供的 `itemReplacementDirectory` 后原子
  替换，不在用户目录创建未授权的旁路暂存文件，也支持目标位于其他卷。macOS 的
  “完全磁盘访问”属于隐私控制，不能代替 App Sandbox 的安全作用域授权。
- 客户端和服务端双重检查相对路径、控制字符、跨平台保留名及危险路径段。
- 文件类型由 Uniform Type Identifiers 保守判断；真正的文本内容由服务端严格 UTF-8
  检查，未知类型也可以显式“尝试作为文本打开”。
- 未使用第三方运行时依赖，避免额外供应链和版本维护面。
- 媒体预览先流式下载到受控临时目录，关闭预览即清理；单个预览上限 8 GiB，并在开始前
  检查临时卷可用空间。临时文件保留原始扩展名以便 AVFoundation 正确识别 MP4/MOV，
  但不会向播放器暴露 JWT 或短期下载票据。图片使用原生 `NSScrollView` 自动适配窗口，
  支持触控板捏合缩放与双指滚动查看。

## 构建与测试

当前迭代版本为 `2.0.1`（build 4）。

```sh
xcodebuild \
  -project NasClientMac.xcodeproj \
  -scheme NasClientMac \
  -destination 'platform=macOS,arch=arm64' \
  build

xcodebuild \
  -project NasClientMac.xcodeproj \
  -scheme NasClientMac \
  -destination 'platform=macOS,arch=arm64' \
  test
```

首次运行时，在服务器启动并完成 PostgreSQL schema 导入后，可直接注册首个账户。

只构建不签名的 arm64 Release：

```zsh
xcodebuild \
  -project NasClientMac.xcodeproj \
  -scheme NasClientMac \
  -configuration Release \
  -destination 'platform=macOS,arch=arm64' \
  -derivedDataPath /tmp/NasClientMacRelease \
  CODE_SIGNING_ALLOWED=NO \
  build
```

产物位于：

```text
/tmp/NasClientMacRelease/Build/Products/Release/NasClientMac.app
```

`CODE_SIGNING_ALLOWED=NO` 的原始产物只有 linker 临时签名，代码身份可能显示为
`NasClientMac`，不应直接作为最终测试包，否则 macOS 可能把它视为另一应用并丢失已有
的本地网络授权。没有 Apple Developer ID 时，应先使用固定 bundle identifier 做
ad-hoc 签名：

```zsh
codesign --force --deep --sign - --options runtime \
  --identifier com.Lukas.NasClientMac \
  --entitlements NasClientMac/NasClientMac.entitlements \
  /tmp/NasClientMacRelease/Build/Products/Release/NasClientMac.app
codesign --verify --deep --strict --verbose=2 \
  /tmp/NasClientMacRelease/Build/Products/Release/NasClientMac.app
```

ad-hoc 签名仍没有公证，其他机器会显示 Gatekeeper 警告。不要为了绕过警告而关闭整机
Gatekeeper。每次应用代码改变后签名哈希也会改变，macOS 可能再次询问本地网络权限。

## 持久化与隐私

- SwiftData：主题、服务器地址、最后目录和最多 500 条传输记录。
- Keychain：Access Token、Refresh Token、到期时间和当前邮箱。
- 密码、邮箱验证码：只存在于当前 View 状态，不写入 SwiftData。
- 下载：先进入受控临时目录，再写入用户选择的目标；失败时清理临时文件。

切换服务器地址会清空内存会话并按新地址加载独立的 Keychain 账户，防止把 A
服务器令牌发送给 B 服务器。

## 常见问题

| 现象 | 检查 |
|---|---|
| 局域网请求失败 | 系统设置 → 隐私与安全性 → 本地网络是否允许 NasClientMac |
| TLS 失败 | 地址是否与证书域名一致；是否误用自签名证书 |
| 关闭代理程序后 TLS 超时 | 检查代理端口是否仍写在启动环境或系统网络代理中；当前 IPv4 地址应为 `https://apiv4.lukasau.forum:8443` |
| 新 Release 突然失去局域网权限 | 不要直接运行 linker 临时签名产物；按上文使用固定 identifier 做 ad-hoc 签名并重新允许本地网络 |
| 选择文件行延迟或颜色不一致 | 保持行选择由 `AppModel.selection` 单一驱动，不叠加 List 原生选择背景 |
| 登录突然失效 | Refresh Token 可能已轮换、重放或被“退出所有设备”撤销 |
| 无传输记录没有居中 | 空状态容器必须获得可用区域的最大宽高，而不是只包裹文字 |

## Git 与发布注意事项

当前工作分支为 `develop`，远端是外置卷裸仓库
`/Volumes/__NR_io_uring_enter/Projects/Git/nas-client-mac.git`。`DesignAssets/` 保存图标
原始素材，`Assets.xcassets/AppIcon.appiconset/` 保存生成后的 macOS 多尺寸图标。发布前
应同时检查 `Info.plist`、AppIcon 内容和 Release scheme。
