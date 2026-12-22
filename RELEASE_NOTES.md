## Open Craft Launcher 1.1.0.6 beta

这是预发布版。已有用户可以在「设置 → 个性化」选择 OpenCraft 布局，并在「软件更新」选择测试版通道。

### 陶瓦联机

- Windows 和 Linux 上可取消启动、停止陶瓦或只退出房间。退出启动器会回收本次启动的陶瓦。macOS 连接外部服务时可断开连接，服务由系统管理。
- 进入陶瓦页会检查旧版留下的专用服务。断开连接会保留服务，停止陶瓦会关闭专用服务。过期的端口记录不会被当成正在运行的服务。

### 操作与动画

- OpenCraft 首页可以直接选择版本和进入陶瓦联机。游戏库优先显示实例，文件夹管理和导入整合包使用独立入口。点击左下角的头像可以切换账户。
- 增加页面转场和操作反馈，可在个性化设置中减少动态效果。

### 下载

| 平台 | 文件 |
| --- | --- |
| Windows x64 | `OpenCraftLauncher-windows-x64.exe`（便携版：`-portable.zip`） |
| Windows arm64 | `OpenCraftLauncher-windows-arm64.exe`（便携版：`-portable.zip`） |
| macOS（Intel 10.12+ / Apple Silicon） | `OpenCraftLauncher-macos-universal.zip` |
| Linux x64 / arm64 | `.AppImage`（`chmod +x` 后双击运行）或 `.deb`（`sudo apt install ./OpenCraftLauncher-linux-x64.deb`） |

macOS 版没有公证，第一次打开请右键 app →「打开」。可用 `SHA256SUMS.txt` 校验文件。
