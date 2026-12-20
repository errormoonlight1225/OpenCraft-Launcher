## Open Craft Launcher 1.1.0.2 beta

新版启动器首页可以直接切换版本、启动最近玩过的实例，或打开多人联机和游戏 HUD。四套布局的标题栏都显示当前启动器版本。

> 这是预发布版。在「设置 → 关于 → 软件更新」选择「测试版」通道即可接收更新。

### 下载

| 平台 | 文件 |
| --- | --- |
| Windows x64 | `OpenCraftLauncher-windows-x64.exe`（便携版：`-portable.zip`） |
| Windows arm64 | `OpenCraftLauncher-windows-arm64.exe`（便携版：`-portable.zip`） |
| macOS（Intel 10.12+ / Apple Silicon） | `OpenCraftLauncher-macos-universal.zip` |
| Linux x64 / arm64 | `.AppImage`（`chmod +x` 后双击运行）或 `.deb`（`sudo apt install ./OpenCraftLauncher-linux-x64.deb`） |

macOS 版没有公证，第一次打开请右键 app →「打开」。可用 `SHA256SUMS.txt` 校验文件。

### 启动器与游戏内功能

- PCL 和 HMCL 首页加入湖畔像素画、六个快捷入口和最近游玩列表。没有实例时可以直接安装游戏。
- 在「Beta → 游戏内 HUD」中，可切换中文或 English，搜索模块并预览生存、对战、极简三种布局。
- 生存预设可查看上次死亡坐标、经过时间、同维度回程方向与距离。死亡界面能读到原始消息时一并显示，断线后清空。
- 新增本次游戏时长和死亡次数、生命条与受伤提示、低耐久提醒、准星高亮、目标方块信息。请遵守服务器规则。

### 陶瓦联机

从「多人联机 → 陶瓦联机」进入。房主在游戏里对局域网开放世界，再点击「查找世界并创建」。朋友粘贴 `U/` 邀请码，复制本机地址到游戏的「直接连接」。
Windows 和 Linux 首次启动时下载并校验官方 Terracotta v0.4.2。macOS 需先自行运行同版本服务。陶瓦独立运行，离开时请主动退出房间。

### 本地 MCP 和 macOS 构建

- 「Beta → Agent 与地图下载」提供本地 STDIO 命令、参数和 Codex CLI 配置。AI 控制默认关闭，仅在信任的环境中开启。网页或云端会话无法直接连接本机进程。
- macOS 测试版关闭跨依赖的 ThinLTO，分别记录两种架构的编译时间，继续提供 Intel 和 Apple Silicon 通用包。正式版优化设置保持不变。
