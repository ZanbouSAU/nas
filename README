# NAS - 跨平台私有云存储系统

一个基于现代技术栈构建的跨平台 NAS 系统。

本项目旨在提供一个轻量、高性能、跨平台的私有云存储解决方案，通过服务端与多端客户端协同，为用户提供文件管理、数据访问以及私有化存储能力。

---

## 项目简介

NAS 是一个面向个人和家庭场景设计的私有存储系统。

项目采用前后端分离架构：

- 服务端负责文件管理、数据处理以及网络通信
- Windows、macOS、Android 客户端提供原生用户体验
- 支持多平台访问同一 NAS 服务

项目整体基于现代原生开发技术构建：

- Server：Rust + Axum
- Windows Client：WinUI 3
- macOS Client：SwiftUI
- Android Client：Jetpack Compose

---

## 项目结构

```
nas
├── NasClientAndroid    # Android 客户端
├── NasClientMac        # macOS 客户端
├── NasClientWindows    # Windows 客户端
├── nas_server          # NAS 服务端
├── LICENSE             # 开源协议
└── README.md
```

---

## 系统架构

```
                 ┌─────────────────┐
                 │ Android Client  │
                 │ Jetpack Compose │
                 └────────┬────────┘
                          │
                          │
┌─────────────────┐       │       ┌─────────────────┐
│ Windows Client  │───────┼──────▶│                 │
│    WinUI 3      │       │       │                 │
└─────────────────┘       │       │   NAS Server    │
                          ├──────▶│   Rust + Axum   │
┌─────────────────┐       │       │                 │
│  macOS Client  │────────┘       │                 │
│    SwiftUI     │                └─────────────────┘
└─────────────────┘
```

---

# 快速开始

## 1. 获取源码

```bash
git clone https://github.com/ZanbouSAU/nas.git

cd nas
```

切换开发分支：

```bash
git checkout develop
```

---

# 服务端部署

进入服务端目录：

```bash
cd nas_server
```

安装 Rust 环境：

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

编译项目：

```bash
cargo build --release
```

启动服务：

```bash
cargo run --release
```

启动成功后，客户端即可连接 NAS 服务。

---

# 客户端开发

## Android

目录：

```
NasClientAndroid
```

开发环境：

- Android Studio
- Kotlin
- Jetpack Compose

运行：

```bash
./gradlew build
```

---

## Windows

目录：

```
NasClientWindows
```

开发环境：

- Visual Studio
- Windows App SDK
- WinUI 3

打开项目后直接运行即可。

---

## macOS

目录：

```
NasClientMac
```

开发环境：

- Xcode
- Swift
- SwiftUI

打开工程：

```bash
open NasClientMac.xcodeproj
```

---

# 技术栈

## Server

| 技术 | 用途 |
|-|-|
| Rust | 后端开发语言 |
| Axum | Web 服务框架 |
| Tokio | 异步运行时 |

---

## Windows Client

| 技术 | 用途 |
|-|-|
| C# | 应用开发 |
| WinUI 3 | 原生 UI |

---

## macOS Client

| 技术 | 用途 |
|-|-|
| Swift | 应用开发 |
| SwiftUI | UI 框架 |

---

## Android Client

| 技术 | 用途 |
|-|-|
| Kotlin | 应用开发 |
| Jetpack Compose | UI 框架 |

---

# 项目信息

详见各项目内 README & DOC

未来可能会对 Linux(GTK 4) 与 Browser 端新增项目支持

---

# 参与贡献

欢迎提交：

- Issue
- Pull Request
- 功能建议

贡献流程：

1. Fork 本项目
2. 创建功能分支

```bash
git checkout -b feature/new-feature
```

3. 提交修改

```bash
git commit -m "add new feature"
```

4. 推送分支

```bash
git push origin feature/new-feature
```

5. 创建 Pull Request

---

# License

本项目采用 MIT License。

你可以自由使用、修改和分发本项目，但请保留原始许可证声明。

---

# 致谢

感谢所有关注和参与 NAS 项目开发的贡献者。

如果项目对你有帮助，欢迎 Star 支持。
