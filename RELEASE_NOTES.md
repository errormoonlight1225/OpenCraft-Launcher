## Open Craft Launcher 1.0.0.1

在 1.0.0 Beta 1 的基础上修复卡顿和一批交互问题，并重做了「千万别点」。

### 下载

| 平台 | 文件 |
| --- | --- |
| Windows x64 | `OpenCraftLauncher-windows-x64.exe`（便携版：`-portable.zip`） |
| Windows arm64 | `OpenCraftLauncher-windows-arm64.exe`（便携版：`-portable.zip`） |
| macOS（Intel 10.12+ / Apple Silicon） | `OpenCraftLauncher-macos-universal.zip` |
| Linux x64 / arm64 | `.AppImage`（`chmod +x` 后双击运行）或 `.deb`（`sudo apt install ./OpenCraftLauncher-linux-x64.deb`） |

macOS 版没有公证，第一次打开请右键 app →「打开」。可用 `SHA256SUMS.txt` 校验文件。

### 1.0.0.1 更新内容

**更流畅**
- 拖动设置里的滑块不再卡：以前每帧都会写一次配置文件，现在合并写入，退出时保存
- 实例页、模组列表、存档列表、Beta 页、Prism 状态栏和主题 / 猫猫包列表不再每帧读硬盘，模组多时不再掉帧

**交互**
- 首页离线模式可以直接在名字框里输入玩家名，回车即用（以前会跳到账户页的「微软账户」）
- 首页点「正版」「外置」且没有账户时，直接打开对应的添加页
- PCL 布局进入子页面时，顶栏显示「← 版本选择」「← 版本设置」等，可点击返回；所有布局支持 Esc / 鼠标侧键返回
- 删除模组前会先确认（以前点一下垃圾桶就直接删了）
- 没有版本时「版本设置」显示为不可用

**千万别点 / 百宝箱**
- 「千万别点」改为：弹出一个三个按钮都是「确定」的对话框，确认后启动器界面本身会缩小、抖动、漂移、心跳、变彩虹或飞走，几秒后恢复
- 百宝箱改为工具卡片：今日人品、清理游戏垃圾、千万别点

**已知问题**
- 本版没有内置微软登录所需的应用 ID，正版登录暂不可用；可以先用离线登录或外置登录（LittleSkin 等）

### 1.0.0 Beta 1 新增（相对 0.1.0）

- **OpenCraft 网络需要登录**：同意用户协议后，用 OpenCraft 账号登录 / 注册，或用正版 / 外置登录的 Minecraft 账户验证身份（服务器只做 join / hasJoined 校验，拿不到你的令牌）
- **OC 远程服务**（设置 → 远程服务）：同意免责声明并勾选权限后，你信任的服务器可以通过插件读取模组列表、安装 / 停用模组、做作弊检测扫描、读取资源包列表、查询版本。每个服务器第一次发指令都会弹窗询问，可以随时撤销信任。启动器插件可以用 `oc.remote.on` 注册自定义指令。远程服务只能触发这组固定的、分项授权的指令，**不能**运行任意命令、下载执行脚本、提权或替换启动器
- **服主工具**：新的 Paper 插件（1.20.1+）和 Fabric 服务端模组（1.21.1），支持 `/oc` 指令和玩家进服自动扫描；也可以直接用联机服务器的 HTTP API。插件 jar 随 Release 一起发布
- **Beta：保存服务器地图**（更多 → Beta）：为实例一键安装与版本匹配的地图下载模组（WorldTools / World Downloader 等），在游戏里把服务器地图存成单人存档
- **启动器自更新**（设置 → 关于 → 更新，或 `--check-update` / `--self-update`）：只从本项目官方 GitHub 发布检查并下载，经 SHA-256 校验，更新由你确认
- **Linux 改发 `.AppImage` 和 `.deb`**（不再是 `.tar.gz`）
- 联机服务器：账号系统、远程服务接口、拒绝验证内网地址、`npm test`
- 继续还原四种布局的细节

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
