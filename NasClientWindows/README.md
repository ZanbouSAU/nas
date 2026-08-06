# NasClientWindows

`NasServer` 的原生 Windows 客户端，基于 .NET 8、C# 12、WinUI 3 和 Windows App SDK
2.3.1。功能与 `NasClientMac 2.0.1` 的协议能力对齐，界面采用 Windows 11 的
`NavigationView`、Mica、CommandBar、InfoBar、系统圆角和主题资源，不复制 macOS 的
Liquid Glass、阴影或窗口布局。

更详细的依赖方向和安全边界见 [架构说明](docs/ARCHITECTURE.md)，接手或发布前请读
[交接清单](docs/HANDOFF.md) 和 [迁移审计](docs/MIGRATION_AUDIT.md)。

## 已迁移功能

- 注册、登录二次邮箱验证、找回密码、Refresh Token 轮换、当前设备/所有设备退出；
- 修改邮箱与永久删除账户（当前密码 + 精确邮箱二次确认）；
- 文件夹浏览、搜索、排序、扩展多选、新建、移动、重命名、复制和递归删除；
- 最多 3 个并发上传和 3 个并发下载，支持覆盖及上传并安全解压 ZIP；
- 文件和文件夹 ZIP 下载，系统文件/文件夹选择器与同卷原子覆盖；
- 已知/未知长度传输进度、平滑当前速度、字节数和最近 500 条传输历史；
- 服务端严格 UTF-8 文本编辑；任意文件 4 KiB 分页十六进制等长编辑；
- 图片按窗口适配、中心缩放/平移；视频等比预览、音频紧凑控制条，关闭后立即清理受控临时文件；
- 启动窗口按当前显示器工作区的 86% 居中布局，并提供 Win32 ICO 与完整 MSIX 多缩放 PNG 图标资产；
- 手动亮/暗主题、服务器切换与 HTTP/HTTPS 安全状态提示。

## 架构速览

```text
WinUI View → MainViewModel → NasApiClient → HttpClient → NasServer
                    ├─ SettingsRepository（非秘密设置、历史）
                    ├─ AppDataPaths（MSIX/非打包目录适配）
                    └─ SecureCredentialStore（DPAPI LOCAL=user）
```

视图只负责 Windows 交互、选择器和对话框。逻辑路径、地址验证、会话轮换、响应大小边界、
流式 I/O 和本地持久化分别位于 `Core/`、`Services/`、`Models/` 与 `ViewModels/`。

## 连接策略

- 默认开发地址：`http://127.0.0.1:6182`；
- 当前生产测试地址：`https://testapiv4.lukasfkmentt.forum:8443`；
- 公网域名和公网 IP 必须使用 HTTPS；
- HTTP 只允许回环、RFC1918 私网、IPv6 链路本地/ULA、`.local` 或无点局域网主机名；
- 用户信息、查询参数、片段和路径穿越组件在配置阶段即被拒绝；
- `SocketsHttpHandler.AllowAutoRedirect=false`，避免 Authorization 或短期下载票据跨主机。

## 构建与测试

在 PowerShell 中执行：

```powershell
dotnet build .\NasClientWindows\NasClientWindows.csproj -c Debug -p:Platform=ARM64
dotnet build .\NasClientWindows\NasClientWindows.csproj -c Release -p:Platform=x64
dotnet publish .\NasClientWindows\NasClientWindows.csproj -c Release -p:Platform=ARM64 -r win-arm64
dotnet format .\NasClientWindows\NasClientWindows.csproj --no-restore --verify-no-changes --severity warn
dotnet run --project .\NasClientWindows.CoreTests\NasClientWindows.CoreTests.csproj -c Release
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\NasClientWindows\tools\Generate-AppAssets.ps1
```

`Assets/favicon.ico` 用于窗口与 EXE 图标；`Assets/head.jpg` 是 MSIX PNG 资产源图。修改源图后
运行 `tools/Generate-AppAssets.ps1`，不要用 JPG 直接替代包清单引用的 PNG 资产。

项目当前采用模板默认的**框架依赖 Windows App SDK MSIX**。在 Visual Studio 中使用“部署”
或 F5 会注册包及其 Windows App Runtime 依赖。直接运行框架依赖的裸 `.exe` 前，机器必须
安装匹配架构的 Windows App Runtime 2.3.1；不要通过手工改注册表规避。非打包诊断构建
会把状态写到当前用户 `LocalAppData/NasClientWindows`，正式 MSIX 仍使用包隔离目录。若改为
self-contained，需重新审计包体积、更新与 MSIX 注册流程。

## 安全与性能边界

- Access/Refresh Token 只以 `DataProtectionProvider("LOCAL=user")` 加密后写入 LocalFolder；
- 凭据文件按规范化服务器地址 SHA-256 隔离，密码和验证码不持久化、不记录日志；
- 切换服务器会递增会话代次；进行中的旧请求不能向新主机发送 Token 或下载票据；
- Access Token 提前 30 秒刷新；一个进程内用单一 `SemaphoreSlim` 串行 Refresh Token 轮换；
- JSON 响应最多 2 MiB，公开错误正文最多 64 KiB，二进制正文走流式通道；
- 上传/下载使用 128 KiB 池化缓冲，约 200 ms 更新一次进度，资源超时为 1 小时；
- 下载先写应用临时目录，再复制到目标卷随机暂存文件并原子替换；
- 设置文件原子写入，最多保留 500 条历史；Release 开启 ReadyToRun，但禁用会破坏 WinUI/WinRT 包身份运行路径的程序集裁剪；
- 无第三方运行时依赖，供应链只包含 .NET、Windows SDK 与 Windows App SDK。

## 发布前必须完成

`Package.appxmanifest` 当前仍使用空项目生成的 GUID Identity 和
`CN=Administrator` Publisher，仅适用于这台虚拟机的本地开发。正式发布前必须确定永久
包 Identity、Publisher/证书、升级策略和分发方式；一旦发布后不要随意更换。不得提交
`.pfx`、`.p12`、证书密码、`.env`、令牌、`bin/`、`obj/` 或 AppPackages 产物。
