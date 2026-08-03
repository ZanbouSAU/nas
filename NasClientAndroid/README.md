# NasClientAndroid

NasClientAndroid 是 `nas_server` 的原生 Android 客户端，使用 Kotlin、Jetpack
Compose、Material 3、OkHttp、DataStore 与 Android Keystore。

更详细的状态、网络、进度与安全边界见 [架构文档](docs/ARCHITECTURE.md)；接手开发前请读
[上下文交接清单](docs/HANDOFF.md)。

## 已实现功能

- 邮箱验证码注册、登录二次验证、找回密码、修改邮箱
- Access Token 自动刷新、当前设备退出、全部设备退出，以及再次确认密码后永久删除账户
- 浏览、搜索、排序、新建、移动、复制、删除文件或文件夹
- 长按/点击多选、全选，以及批量移动、复制、删除和下载；批量下载使用系统目录授权
- 流式上传、ZIP 上传并解压、下载、受限文本文件编辑
- 所有非目录文件均可使用 4 KiB 分页十六进制预览与等长编辑，并检测跨设备并发修改
- 上传与下载记录；上传和下载期间均显示文件进度、当前速度、平均速度及已传输大小
- 上传与下载分别最多并发 3 个任务，更多任务在有界队列中等待，不创建无界连接
- 图片预览，以及由 AndroidX Media3 1.10.1 和系统解码器提供的音视频 Range 流式播放；
  视频支持沉浸式全屏和拖动定位
- 手动亮色/暗色切换及颜色过渡动画
- 手机底部导航与大屏侧边导航的响应式布局

亮色主题使用白色、浅蓝与浅绿；暗色主题使用黑色、暗紫与暗绿。Compose
中使用半透明 Material 表面模拟轻量毛玻璃，避免昂贵的实时全屏模糊。

## 开发环境

- Android Studio 与 JDK 17
- Android Gradle Plugin 9.3.1
- Gradle 9.6.1
- `compileSdk 36.1`、`targetSdk 36`、`minSdk 36`

本机尚未安装 Android SDK 37.1，因此 Core 固定为 1.18.0、Lifecycle 固定为
2.10.0；这是各自在 `compileSdk 36.1` 上的最新兼容稳定版本。Core 1.19.0
和 Lifecycle 2.11.0 要求 `compileSdk 37`。安装 SDK 37.1 后可再升级这两项。
其余依赖使用已核验的稳定版本。

当前包名仍为 `com.example.nasclientandroid`。正式公开发布前应确定永久反向域名包名；
修改包名会改变应用身份、Keystore 别名关联、升级路径和本地数据目录，不能在已发布后
随意切换。

## 连接后端

默认地址是 Android 模拟器访问宿主机的地址：

```text
http://10.0.2.2:6182
```

实体 Android 设备需要填写运行 `nas_server` 的局域网 IP，例如：

```text
http://192.168.1.20:6182
```

后端也必须监听局域网接口，例如将 `NAS_LISTEN` 配置为
`0.0.0.0:6182`，并只在受信任局域网中放行对应防火墙端口。公网域名必须使用
HTTPS；客户端会拒绝向公网主机发送明文 HTTP。生产环境建议通过 Caddy、Nginx
或其他反向代理终止 TLS，再把请求代理到本机的 Axum 服务。

当前测试地址：

```text
https://apiv4.lukasau.forum:8443
```

需要强制 IPv6 时可使用 `https://apiv6.lukasau.forum:8443`。服务器地址支持 HTTPS
域名、`localhost`、回环地址、私有 IPv4、IPv6
链路本地/ULA，以及 `.local` mDNS 名称。地址中禁止用户名、密码、查询参数、
URL 片段和控制字符。

## 构建与测试

若命令行没有使用 Android Studio 自带的 JDK，可先设置：

```bash
export JAVA_HOME="/Applications/Android Studio.app/Contents/jbr/Contents/Home"
```

执行：

```bash
./gradlew :app:testDebugUnitTest
./gradlew :app:lintDebug
./gradlew :app:assembleDebug
./gradlew :app:assembleRelease
```

Debug APK 位于：

```text
app/build/outputs/apk/debug/app-debug.apk
```

当前迭代版本为 `2.0.1`（versionCode 6）。Release 构建默认生成经过 R8 优化但未签名的 APK：

```text
app/build/outputs/apk/release/app-release-unsigned.apk
```

正式分发前应创建自己的 Android 签名密钥，并通过本机环境变量或 CI
秘密管理系统配置 signing config。不要把 keystore、别名密码或密钥密码提交到
Git。

当前本机签名材料：

```text
Keystore: /Users/lukas/Private/AndroidSigning/nas-client-android-release.p12
Type:     PKCS12
Alias:    nas-client-android
```

私钥和密码不属于仓库。使用 Android Studio 自带 JBR 和 Build Tools 签名：

```zsh
export JAVA_HOME="/Applications/Android Studio.app/Contents/jbr/Contents/Home"

ANDROID_BUILD_TOOLS="/Volumes/__NR_io_uring_enter/Library/Android/sdk/build-tools/37.0.0"
RELEASE_KEYSTORE="/Users/lukas/Private/AndroidSigning/nas-client-android-release.p12"
UNSIGNED_APK="app/build/outputs/apk/release/app-release-unsigned.apk"
ALIGNED_APK="app/build/outputs/apk/release/app-release-aligned.apk"
SIGNED_APK="app/build/outputs/apk/release/NasClientAndroid-release.apk"

"$ANDROID_BUILD_TOOLS/zipalign" -P 16 -f 4 "$UNSIGNED_APK" "$ALIGNED_APK"
"$ANDROID_BUILD_TOOLS/apksigner" sign \
  --ks "$RELEASE_KEYSTORE" \
  --ks-key-alias nas-client-android \
  --out "$SIGNED_APK" \
  "$ALIGNED_APK"
"$ANDROID_BUILD_TOOLS/apksigner" verify --verbose --print-certs "$SIGNED_APK"
```

不在命令行写明密码，让 `apksigner` 交互询问，以免密码进入 shell history。签名证书
SHA-256 指纹应与离线记录核对；丢失此 Keystore 将无法用相同应用身份发布升级。

当前证书的预期 SHA-256 指纹：

```text
4F:9A:36:68:DF:CE:CB:CE:94:31:56:39:EA:07:DD:EA:
24:AB:D8:39:72:AE:90:10:59:36:99:06:0A:D2:C6:DE
```

仪器测试需要 API 36 或更高版本的模拟器/设备：

```bash
./gradlew :app:connectedDebugAndroidTest
```

## 安全与性能设计

- 登录令牌使用 Android Keystore 生成的不可导出 AES-256-GCM 密钥加密。
- 私密令牌、DataStore 和传输记录均禁止云备份、设备迁移与跨平台迁移。
- 密码和验证码只使用 Compose `remember`，不会写入 saved instance state。
- OkHttp 禁止 HTTP/HTTPS 重定向，避免认证头或下载票据被带到其他主机。
- 对公网强制 HTTPS，并在 URL 解析与网络拦截器两层验证明文 HTTP 目标。
- JSON 响应上限为 8 MiB，错误正文上限为 64 KiB，防止异常响应耗尽内存。
- 文件上传和下载直接在 ContentResolver 与 Okio 之间流式传输，不把完整文件载入
  内存；同一时间最多执行三个上传和三个下载任务。双向进度按 200 ms 节流采样，当前速度使用
  指数移动平均平滑，避免高频 Compose 重组影响吞吐量。响应缺少 `Content-Length`
  时仍显示已传输大小和速度，但不显示百分比。
- 路径组件拒绝穿越片段、控制字符、分隔符和跨平台保留设备名。
- 文本编辑入口只对扩展名白名单开放，最终文件类型、ZIP 安全和存储路径安全仍由
  `nas_server` 作为可信边界执行。
- Release 构建启用 R8 代码优化、混淆和资源压缩。
- HEIC/HEIF 图片、FLAC 和 MOV 由 Media3 与平台解码器处理。AIFF、Dolby Audio/Video 等
  是否可播放取决于具体设备提供的 `MediaCodec`，应用不会宣称或尝试绕过设备能力。
  预览文件位于应用私有缓存，关闭后清理，单文件上限 8 GiB，并预留 128 MiB 空间。

## 项目结构

```text
app/src/main/java/com/example/nasclientandroid/
├── data/       数据模型、偏好、服务器地址和远程路径规则
├── network/    Axum API、令牌刷新、流式上传下载
├── security/   Android Keystore 会话存储
└── ui/         ViewModel、Compose 页面、对话框和主题
```

状态流向：

```text
Compose screen → AppViewModel → ApiClient → NasServer
                       ├── DataStore（非秘密偏好/记录）
                       └── SecureSessionStore（Keystore 加密会话）
```

`AppViewModel` 用 StateFlow 发布不可变 UI 状态；`ApiClient` 用 Mutex 串行 Refresh Token
轮换；ContentResolver 上传、下载和 OkHttp 调用均在 IO dispatcher 执行。

## 常见问题

| 现象 | 检查 |
|---|---|
| `Unable to locate a Java Runtime` | 是否设置 Android Studio JBR 的 `JAVA_HOME` |
| 模拟器无法访问 `127.0.0.1` | 模拟器应使用 `10.0.2.2` |
| 实机显示“操作失败” | 地址是否包含 `https://` 和 `:8443`；查看服务端 Nginx/Axum 日志 |
| 大文件上传速度较慢 | 先看上传浮层的当前/平均速度；同一 Wi-Fi 下建议为域名配置局域网 DNS，避免公网回流；再检查 Wi-Fi 协商速率、外置卷写入和 Nginx/Axum 请求耗时 |
| 公网 HTTP 被拒绝 | 这是预期安全策略，改用有效 HTTPS |
| 登录后立刻失效 | 检查设备时间、Refresh Token 重放和服务器 `JWT_KEY` 是否改变 |
| Release 没有图标 | 检查 adaptive icon XML 与各 mipmap 密度资源是否一起打包 |

## Git

当前分支为 `main`，远端为：

```text
/Volumes/__NR_io_uring_enter/Projects/Git/nas-client-android.git
```
