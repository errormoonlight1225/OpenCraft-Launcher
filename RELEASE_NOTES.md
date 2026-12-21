## Open Craft Launcher 1.1.0.4 beta

修复了部分 Linux 系统双击 AppImage 后没有窗口的问题。系统禁用 FUSE 挂载时，启动器会自动解包运行，无需安装 FUSE 或添加启动参数。

> 这是预发布版。在「设置 → 关于 → 软件更新」选择「测试版」通道即可接收更新。

### Linux 启动与更新

- 下载后，若文件没有执行权限，请先在文件属性中允许执行。临时目录也需要允许执行程序。
- 修复了更新助手将临时目录中的程序误判为更新文件的问题。新版本会替换原位置的 AppImage，并保留更新包的 SHA-256 校验。
- 如果旧版已无法启动，可下载新版 AppImage 放到原位置，保留原有启动器数据。

### 下载

| 平台 | 文件 |
| --- | --- |
| Windows x64 | `OpenCraftLauncher-windows-x64.exe`（便携版：`-portable.zip`） |
| Windows arm64 | `OpenCraftLauncher-windows-arm64.exe`（便携版：`-portable.zip`） |
| macOS（Intel 10.12+ / Apple Silicon） | `OpenCraftLauncher-macos-universal.zip` |
| Linux x64 / arm64 | `.AppImage`（`chmod +x` 后双击运行）或 `.deb`（`sudo apt install ./OpenCraftLauncher-linux-x64.deb`） |

macOS 版没有公证，第一次打开请右键 app →「打开」。可用 `SHA256SUMS.txt` 校验文件。
