## Open Craft Launcher 0.1.0

第一个 Rust 版本。用 Rust + egui 从头重写，单个可执行文件，启动很快。

### 下载

| 平台 | 文件 |
| --- | --- |
| Windows x64 | `OpenCraftLauncher-windows-x64.exe`（便携版：`-portable.zip`） |
| Windows arm64 | `OpenCraftLauncher-windows-arm64.exe`（便携版：`-portable.zip`） |
| macOS（Intel 10.12+ / Apple Silicon） | `OpenCraftLauncher-macos-universal.zip` |
| Linux x64 / arm64 | `OpenCraftLauncher-linux-x64.tar.gz` / `-linux-arm64.tar.gz` |

macOS 版没有公证，第一次打开请右键 app →「打开」。可用 `SHA256SUMS.txt` 校验文件。

### 内容

- 四种界面布局：PCL（默认）、HMCL、Prism、BakaXL，浅色 / 深色，自定义主题色和背景
- Prism 布局的多主题：系统 / Fusion / Dark / Bright + 兼容 Prism `theme.json` 的自定义主题、图标主题、背景猫猫
- 游戏下载与安装，内置 Fabric / Quilt / Forge / NeoForge
- 自动下载 Java（Mojang 运行时 / Temurin），BMCLAPI 镜像
- 微软、离线、外置登录（authlib-injector）
- Modrinth：Mod、整合包、资源包、光影
- 服务器模组同步
- OpenCraft 联机：P2P 直连 + UDP 打洞（QUIC 加密），都不通才走中继；房间、聊天（默认关闭，不开启不联网）
- Lua 插件和插件商店，官方源在仓库的 `plugin-source/`
- 崩溃分析、日志查看、「千万别点」、「你知道吗」
- 命令行：安装、启动、同步、联机开房
