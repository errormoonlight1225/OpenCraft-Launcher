<div align="center">

<img src="assets/logo.svg" width="96" alt="">

# Open Craft Launcher

# Codex (ChatGPT) 生成
一个用 Rust 编写、可以用 Lua 插件扩展的 Minecraft 启动器。

Windows · macOS 10.12+ · Linux　|　x64 · arm64

[官网](https://errormoonlight1225.github.io/OpenCraft-Launcher/) · [下载](https://github.com/errormoonlight1225/OpenCraft-Launcher/releases/latest) · [插件开发](docs/PLUGINS.md) · [服务器同步](docs/SERVER_SYNC.md) · [联机服务器](server/README.md)

</div>

![OpenCraft 首页](docs/screenshots/opencraft.png)

## 这份readme.md由早期编写,GPT经常不更新,可能较旧

## 特性

**五种界面布局**

新安装默认使用 OpenCraft。左侧进入游戏库、下载中心和多人联机，左下角切换账户。首页点击「切换版本」可以搜索并选用版本，点击「管理」可以打开模组、存档与版本设置。首页也能进入整合包、游戏 HUD、AI 控制和陶瓦联机。可以在「设置 → 个性化」勾选「减少动态效果」。顶栏可切换深浅色和查看更新。已有用户保留原来的布局，可在「设置 → 个性化 → 界面布局」选择 OpenCraft。

![OpenCraft 深色模式](docs/screenshots/opencraft-dark.png)

| PCL 风格 | HMCL 风格 |
| --- | --- |
| ![](docs/screenshots/pcl.png) | ![](docs/screenshots/hmcl.png) |
| **Prism 风格** | **BakaXL 风格** |
| ![](docs/screenshots/prism.png) | ![](docs/screenshots/bakaxl.png) |

PCL 和 HMCL 首页可以直接切换版本、启动最近玩过的游戏或进入联机与 HUD 设置。五种布局的顶部都显示启动器版本。

每种布局都有浅色 / 深色 / 跟随系统模式，可以自选主题色和背景图，插件还能注册新的主题。

Prism 布局有自己的「用户界面」设置，和 Prism Launcher 一样分三部分：

- **主题**：系统 / Fusion / Dark / Bright，以及数据目录 `themes/` 里的自定义主题。自定义主题的 `theme.json` 与 Prism Launcher 格式相同（`name` + `colors` 里的 Qt 调色板角色），现有的 Prism 配色主题可以直接放进来用
- **图标**：彩色、粗线、填充、扁平细线、单色浅色 / 深色
- **猫猫**：实例列表右下角的背景猫，可调透明度，工具栏的猫按钮可以随时开关。默认自带一只猫，也可以放图片到 `catpacks/`，或放含 `catpack.json` 的文件夹（支持按日期切换的变体）

| Prism · Dark + 默认猫猫 | Prism · 自定义 theme.json + 猫猫包 |
| --- | --- |
| ![](docs/screenshots/prism-dark-cat.png) | ![](docs/screenshots/prism-custom.png) |

**从 PCL CE / HMCL 迁移**

在「游戏库 → 游戏目录与迁移」「版本选择 → 游戏目录与迁移」或「设置 → 游戏文件夹」找到「从 PCL CE / HMCL 迁移」。退出正在运行的游戏，选择可信的原启动器目录或 `.minecraft`，预览文件数、占用空间和跳过列表，再点「复制并导入」。Linux 上可输入已挂载的 Windows 目录路径。每次会在 OpenCraft 数据目录的 `imports` 下新建一个独立副本并切换到它。多个自定义游戏目录请逐个选择。如希望直接共用原文件，可使用「添加文件夹」。

- 可复制版本、依赖库、资源、公共和隔离存档、模组与配置、资源包、光影、截图、服务器列表和游戏选项。按目录内容识别隔离，转换部分 PCL 的 `PCL/Setup.ini` 与 HMCL 的 `hmclversion.cfg` 设置。
- 跳过已知登录文件、私钥、符号链接、日志和不兼容的启动器配置。正版账号需重新登录。不会同步原启动器的全局界面、Java 路径、启动脚本或账号状态。第三方模组配置可能含私人信息，跨系统模组可能要换成对应系统的版本。

**整合包和下载源**

- 进入「游戏库 → 导入整合包」点击「浏览…」，或把文件拖到首页、游戏库或下载中心。确认名称后点「导入」。支持 Modrinth `.mrpack`、CurseForge 清单 ZIP 和带 `mmc-pack.json` 的单个 MultiMC / Prism 实例 ZIP。可识别原版、Fabric、Quilt、Forge、NeoForge 和常见游戏内容目录。只安装可信来源的文件。自定义组件、多加载器组合和启动器脚本不支持，存档迁移请用上面的迁移工具。
- 进入实例的「导出与高级」导出本地 `.mrpack`，文件保存在启动器数据目录的 `exports` 下。用于个人迁移版本、加载器和模组文件，收录 `mods/*.jar`、`resourcepacks/*.zip` 和 `shaderpacks/*.zip`，不含配置、账户或存档。共享目录会收录该目录里的文件。对外分享前请检查分发许可。
- 命令行也可用 `--import-pack "整合包.zip" --name "新实例"` 或 `--export-pack "实例名"`。
- 下载中心可切换 Modrinth 和 CurseForge。未设置密钥时可以跳转官网搜索。使用 CurseForge 内置搜索、安装或下载清单中的必需文件前，需在本机配置环境变量 `OCL_CURSEFORGE_API_KEY` 并重启。可在 [CurseForge 开发者控制台](https://console.curseforge.com/) 申请密钥，勿将密钥发给他人。受分发限制的文件不会自动下载。

**游戏**

- 下载任意正式版 / 快照 / 远古版本，**内置** Fabric、Quilt、Forge、NeoForge 安装（不需要插件）
- 自动选择并下载合适的 Java（Mojang 官方运行时，或 Eclipse Temurin）
- 版本隔离、每个实例独立的内存 / Java / JVM 参数 / 窗口大小 / 自动进服
- BMCLAPI 镜像（自动 / 官方 / 镜像三种模式），多线程分块下载，失败重试和哈希校验
- Modrinth 搜索并安装 Mod、整合包（.mrpack）、资源包、光影，自动处理前置
- 模组启用 / 禁用、存档备份、导出启动脚本、修复文件
- 崩溃时自动分析常见原因（内存不足、Java 版本不对、Mod 冲突、缺少前置……）
- 每个平台的专门优化：G1 GC 调优、Windows 进程优先级、Linux GL 线程优化、Apple Silicon 原生运行

**账户**：微软正版登录（设备码）、离线账户、外置登录（authlib-injector，支持 LittleSkin 等皮肤站和多角色）

**服务器模组同步**：给实例填一个清单地址，每次启动前自动下载 / 更新 / 删除模组，服主改了模组玩家不用手动跟进。见 [docs/SERVER_SYNC.md](docs/SERVER_SYNC.md)。

**OpenCraft 联机**

- **点对点**：先试局域网 / 公网直连，再用 STUN + UDP 打洞穿透 NAT（QUIC 加密隧道，证书指纹校验），都不通才走中继。界面上会显示「P2P 直连」「P2P 打洞」或「中继」和延迟
- 房间码 + 密码；大厅和房间聊天
- 自动发现「对局域网开放」的世界，也可以给专用服务器开房间
- 默认关闭。不开启时不会连接任何服务器；开启时需要同意[用户协议](docs/OPENCRAFT_NETWORK_TERMS.md)并登录
- 两种登录方式：注册 OpenCraft 账号，或用启动器里的 Minecraft 账户验证（正版 / 外置登录，走官方的 join / hasJoined 校验，不上传令牌）
- 服务器程序在 [`server/`](server)，单文件 Node.js，可以自己部署

**陶瓦联机 / Terracotta**（联机 → 陶瓦联机，PCL 布局从「工具 → 大厅」进入）

![](docs/screenshots/terracotta.png)

- 与 OpenCraft 联机独立，可切换中英文，无需登录 OpenCraft。点击「启动陶瓦联机」后，Windows / Linux x64 和 arm64 首次从 GitHub 下载并校验[官方 v0.4.2](https://github.com/burningtnt/Terracotta/releases/tag/v0.4.2)。独立程序也可能打开本地浏览器页面。macOS 请先安装并运行官方同版本服务，再点「连接本机陶瓦」。
- 房主在单人游戏按 Esc → 对局域网开放，然后点「查找世界并创建」。陶瓦自动选择检测到的第一个世界。把生成的 `U/XXXX-XXXX-XXXX-XXXX` 邀请码私发给朋友。
- 加入者可以粘贴整条邀请消息，连接成功后复制本机地址，在 Minecraft 多人游戏 → 直接连接中使用。仅支持当前 Scaffolding 邀请码，不支持旧 PCL2CE、TerracottaLegacy 或 OpenCraft 原生房间号。
- 陶瓦可能使用第三方网络节点。切换页面会保留联机。「退出房间」只结束本次联机。Windows / Linux 的「停止陶瓦」会关闭 OpenCraft 专用服务，关闭启动器时也会回收本次启动的陶瓦。已在运行的外部服务可以断开连接，macOS 的系统服务由系统管理。
- **English** — Multiplayer → Terracotta → English. Start the service, open a world to LAN and host, or paste a U/ invite and copy the local address into Direct Connection. Leave keeps the service running. Stop Terracotta ends the private service on Windows and Linux. Quitting OpenCraft also stops the process it launched. Disconnect leaves an external service running.

**OC 远程服务**（设置 → 远程服务）

- 让你玩的服务器通过插件向启动器发指令：读取模组列表、安装 / 停用模组、作弊检测扫描、读取资源包列表，以及启动器插件注册的自定义指令
- 默认关闭。开启前需要同意[免责声明](docs/OC_REMOTE_DISCLAIMER.md)，并逐项勾选允许的权限；每个服务器第一次发指令时会弹窗询问是否信任，可以随时撤销
- 服主：在启动器里注册服务器拿到密钥，然后安装 [Paper 插件或 Fabric 服务端模组](server-plugins)，或直接调用 [HTTP API](server/README.md)

**Beta：游戏内功能（类 Lunar Client，中英双语）**（更多 → Beta → 游戏内 HUD）

![](docs/screenshots/hud.png)

和 Lunar 一样不需要模组加载器，启动原版实例时由 OpenCraft Agent 注入，支持原版 1.14.4 到最新版。游戏内文字可选中文、English，或跟随游戏语言。

- **布局与语言**：启用前也能预览。选「生存」「对战」或「极简」，悬停查看各位置的模块，按中英文名称搜索或只显示已启用项。「恢复原布局」可在本次启动器会话内撤销预设。语言选 English 时 HUD 编辑器和游戏提示使用英文，选中文时使用中文，自动模式下编辑器使用中文，游戏内跟随游戏语言。
- **死亡信息**：选择「生存」预设或单独开启。显示上次死亡的坐标、经过时间，以及能从死亡界面读取的原始消息。同维度显示回程方向与距离，跨维度显示目标维度。仅在客户端内存中记录，重连后清空，不发聊天。开启「本次游戏」可查看追踪时长与死亡次数。关闭 HUD 与工具或同时关闭死亡、生命和本次游戏模块会重置追踪。
- **高亮与提醒**：准星两侧可加彩色标记。生命条在 25% 及以下标红，受伤后两秒内显示损失值。主手耐久剩余 10% 或更低（或只剩 1 点）时提醒。还有准星所指方块的名称与坐标。物品名、方块名和服务器消息保留游戏提供的语言。
- **Quick start** — More → Beta → In-game HUD → English. Choose Survival, Combat or Minimal, enable in-game features, then launch vanilla Minecraft. Survival includes last death, return direction, health and durability alerts. Death tracking is local to this connection. The original death message is shown when available.
- **HUD 模块**：帧率、每秒点击（CPS）、按键显示（WASD / 鼠标 / 空格）、坐标与朝向（附带下界 / 主世界换算）、装备耐久（1.20+ 带物品图标）、药水效果与剩余时间、延迟、服务器地址、时钟、移动速度、游戏天数、内存、状态提示；每个模块可以单独开关，除固定在屏幕中央的准星外，可选七个位置并调整同一位置内的顺序
- **更多模块**：攻击距离（Reach）、连击数（Combo）、饱和度、弓 / 弩箭矢计数、已启用资源包、目标血量（Target HUD）、顶部指南针、最近的路径点
- **自由视角**：按住左 Alt 在第三人称环顾四周，松开后视角回到原来的方向，移动方向不受影响
- **路径点**：按 B 在当前位置添加路径点（按服务器 / 存档、维度分别保存），HUD 显示方向箭头和距离；在启动器里改名、删除
- **客户端时间 / 天气**：只改自己看到的画面（白天、正午、黄昏、夜晚、午夜；晴天、下雨、雷暴），不影响服务器
- **小工具**：按住 C 缩放（倍数可调，可以用滚轮继续放大缩小，附带平滑视角）、G 切换夜视（高亮度）、切换疾跑 / 切换潜行、右 Shift 显示 / 隐藏 HUD，快捷键都能改
- 设置在游戏运行中约 1 秒内生效；夜视在打开菜单时会恢复原亮度，不会写进游戏设置。部分服务器不允许夜视、缩放等功能，请遵守服务器规则

**Beta：OpenCraft Agent**（更多 → Beta → Agent 与地图下载，默认关闭，开启前需同意使用须知）

像 Lunar 一样不需要模组加载器：启动原版实例时，启动器自动用 `-javaagent` 注入内置的 OpenCraft Agent（[`agent/`](agent)，纯 Java、无依赖），通过 Mojang 官方混淆映射在运行时找到游戏里的类。支持原版 1.14.4 及以上（26.x 起游戏不再混淆，Fabric 等加载器实例也能用）。

- **AI 控制（MCP）**：`opencraft-launcher --mcp` 是一个 stdio [MCP](https://modelcontextprotocol.io) 服务器，AI 客户端可以列出 / 启动实例、截图看画面、读取状态 / 背包 / 箱子 / 聊天 / 附近实体和方块，并像玩家一样操作：按键、转视角、走到坐标、挖方块、右键方块、攻击、切换物品栏、点击界面按钮和物品格、输入文字、发聊天和指令。Agent 只在 127.0.0.1 上监听，并且需要随机令牌
  - 开启后点「一键复制给 AI」，将连接说明粘贴到同一台电脑上的 AI 客户端。说明包括本机路径、配置命令和只读检查步骤，不含令牌。
  - 支持本地 STDIO 的 ChatGPT 桌面端可在「设置 → MCP 服务器」中添加 `opencraft`，命令填启动器完整路径，参数单独填 `--mcp`。保存并重启后用 `/mcp` 检查。[配置说明](https://learn.chatgpt.com/docs/extend/mcp?surface=cli)
  - 网页或云端会话无法直接连接本机 STDIO。请勿将游戏控制端口暴露到公网。使用命令行客户端时，按所用客户端选择一条命令，换成实际路径。
  ```
  codex mcp add opencraft -- /path/to/opencraft-launcher --mcp
  claude mcp add opencraft -- /path/to/opencraft-launcher --mcp
  ```
  - `read_chat` / `send_chat` / `run_command` 可读写游戏聊天和执行有权限的游戏指令。用 `list_keybinds` 查找模组注册的好友、语音或聊天按键，再用 `press_key` 操作。用 `get_screen`、`scroll_screen`、`type_text` 操作游戏界面。按住说话需要用户明确同意，音频由语音模组处理。Discord 互通依赖已配置的桥接。自绘界面或直接读取物理键盘的模组可能无法操作。
- **F9 地图下载**（1.18 及以上）：单人和服务器里都能用。按 F9 开始，客户端加载过的区块会连同箱子等容器里的物品（需要打开过）一起记录，再按 F9 或断开连接时保存为单人存档（虚空世界，不会生成新地形）。请先取得服主许可

**Beta：服务器地图下载（模组版）**

- 为实例查找并安装 Modrinth 上与版本 / 加载器匹配的地图下载模组（WorldTools、World Downloader 等），适合模组实例或 1.18 以前的版本

**插件**

![](docs/screenshots/store.png)

- Lua 5.4 插件，权限和启动器相同：可以改启动参数、添加页面和操作、注册主题、调用 HTTP / 文件 / 进程
- 插件商店：官方源在本仓库 [`plugin-source/`](plugin-source)，也可以添加第三方源
- 本地安装文件夹、.zip 或 .ocplugin

**自动更新**：从本项目 GitHub 发布直接下载，中断时尝试续传，校验 SHA-256 后才能安装。下载弹窗可点「后台下载」或按 Esc，左下角保留进度，点击可恢复详情。弹窗和左下角都可「取消下载」。完成或失败会提示，可自行选择重启安装。「设置 → 关于 → 软件更新」可选测试版通道或退出时自动安装。

**多个游戏文件夹**：像 PCL / HMCL 一样添加已有的 `.minecraft`（或者包含它的便携目录），在版本选择、设置 → 游戏文件夹、Prism 的「文件夹」菜单里切换；也可以把文件夹直接拖进窗口。

**还有**：「千万别点」、「你知道吗」、游戏日志查看器、系统信息、便携模式

## 安装

在 [Releases](https://github.com/errormoonlight1225/OpenCraft-Launcher/releases/latest) 下载对应平台的文件：

| 平台 | 文件 |
| --- | --- |
| Windows x64 / arm64 | `OpenCraftLauncher-windows-*.exe`，或 `*-portable.zip`（数据保存在程序旁边） |
| macOS（Intel 10.12+ / Apple Silicon） | `OpenCraftLauncher-macos-universal.zip`，解压后把 app 拖进「应用程序」。第一次打开请右键 →「打开」 |
| Linux x64 / arm64 | `OpenCraftLauncher-linux-*.AppImage`（下载后 `chmod +x` 双击即可运行），或 `.deb`（Debian / Ubuntu：`sudo apt install ./OpenCraftLauncher-linux-x64.deb`） |

Linux 运行需要系统里有 OpenGL 驱动和 `libxkbcommon`（Debian/Ubuntu：`sudo apt install libxkbcommon-x11-0 libgl1`）。

### 数据位置

| | |
| --- | --- |
| Windows | `%APPDATA%\OpenCraftLauncher` |
| macOS | `~/Library/Application Support/OpenCraftLauncher` |
| Linux | `~/.local/share/OpenCraftLauncher` |

程序旁边放一个名为 `portable` 的空文件即进入便携模式；也可以用环境变量 `OCL_DATA_DIR` 指定目录。游戏目录默认是数据目录下的 `.minecraft`，可以在设置里改成已有的 `.minecraft`。

## 命令行

图形界面之外，启动器也能在终端里使用（适合服务器和脚本）：

```
opencraft-launcher --list
opencraft-launcher --install 1.20.1 --loader fabric --name 生存服
opencraft-launcher --launch 生存服 --offline Steve --server mc.example.com
opencraft-launcher --sync 生存服
opencraft-launcher --install-plugin my-plugin.ocplugin
opencraft-launcher --make-sync-manifest ./server --base-url https://cdn.example.com/pack/
opencraft-launcher --net-host 25565 --room-name 我的服务器     # 给本机服务器开联机房间
opencraft-launcher --net-join ABC123                          # 加入房间，输出本地端口
opencraft-launcher --net-login --net-user 名字 --net-pass 密码  # 登录 OpenCraft 账号（加 --net-register 注册）
opencraft-launcher --net-login --net-mc                        # 用当前 Minecraft 账户登录
opencraft-launcher --remote-session 生存服 --address mc.example.com  # 不开游戏，手动连接远程服务（调试插件用）
opencraft-launcher --check-update                            # 检查官方是否有新版本
opencraft-launcher --self-update                             # 下载、校验并替换为新版本（下次打开生效）
opencraft-launcher --mcp                                     # MCP 服务器（stdio），让 AI 控制游戏（需在 Beta 里开启）
```

## 从源码构建

需要 Rust 1.85 以上。

```bash
cargo build --release
./target/release/opencraft-launcher
```

微软登录需要一个 Azure 应用的客户端 ID：构建时设置环境变量 `OCL_MS_CLIENT_ID`，或运行时在「设置 → 启动器」中填写。Release 工作流会读取仓库变量 `OCL_MS_CLIENT_ID`。

macOS 10.12 兼容构建：

```bash
MACOSX_DEPLOYMENT_TARGET=10.12 cargo build --release --target x86_64-apple-darwin
```

游戏内 Agent 需要 JDK 11 以上（编译成 Java 8 字节码），改完 `agent/` 后运行 `sh agent/build.sh` 重新生成内置的 `agent/opencraft-agent.jar`。

## 发布

推送 `v*` 标签后，GitHub Actions 会构建 Windows x64/arm64、macOS universal（x64 部分最低 10.12）、Linux x64/arm64，并创建 Release。

## 仓库结构

```
src/core/        启动器核心：下载、安装、Java、加载器、账户、启动、同步
src/ui/          egui 界面和五种布局
src/plugins/     Lua 插件运行时和插件源
src/network.rs   OpenCraft 联机客户端
src/ocauth.rs    OpenCraft 网络登录
src/remote.rs    OC 远程服务客户端
src/cli.rs       命令行
src/mcp.rs       MCP 服务器（--mcp）
agent/           OpenCraft Agent：注入游戏的 Java agent（AI 控制、F9 地图下载）
plugin-source/   官方插件源（index.json + 插件）
server/          OpenCraft 联机 / 远程服务服务器（Node.js）
server-plugins/  OC 远程服务的 Paper 插件和 Fabric 服务端模组（Java）
docs/            文档和协议
```

## 声明

Open Craft Launcher 不是 Minecraft 官方产品，与 Mojang、Microsoft 无关。界面布局参考了 PCL、HMCL、Prism Launcher、BakaXL 的交互方式，没有使用它们的代码、图片或商标。




- 傻子Claude你就继续封你的用户吧,我直接转GPT去了

[MIT License](LICENSE)
