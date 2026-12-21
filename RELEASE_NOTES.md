## Open Craft Launcher 1.1.0.5 beta

这是预发布版。已有用户可在「软件更新」中选择「测试版」通道。

### 新首页

- 新安装默认使用 OpenCraft 布局，首页可直接切换实例、启动游戏或进入整合包、HUD 和 AI 控制。
- 已有用户保留原布局。在「设置 → 个性化 → 界面布局」选择 OpenCraft 即可试用。顶部可切换明暗模式和检查更新，小窗口下设置标签自动换行。

### 整合包和下载中心

- 支持在游戏库选择或拖入 Modrinth、CurseForge 和单个 MultiMC / Prism 实例压缩包。新实例使用独立游戏目录，重名时会提示更名。仅安装可信来源的整合包。
- 在实例「导出与高级」可导出本地 .mrpack，收录版本、加载器、启用的模组和资源包、光影压缩文件，不含账户、存档或私人配置。
- 新增 CurseForge 来源。未配置密钥时提供官网搜索。内置搜索、下载及含必需下载项的 CurseForge 清单导入，需要在启动前设置环境变量 `OCL_CURSEFORGE_API_KEY`。受作者分发限制的文件不会自动下载。
- 切换资源类别、下载来源或安装目标时清理过期搜索结果。

### 下载

| 平台 | 文件 |
| --- | --- |
| Windows x64 | `OpenCraftLauncher-windows-x64.exe`（便携版：`-portable.zip`） |
| Windows arm64 | `OpenCraftLauncher-windows-arm64.exe`（便携版：`-portable.zip`） |
| macOS（Intel 10.12+ / Apple Silicon） | `OpenCraftLauncher-macos-universal.zip` |
| Linux x64 / arm64 | `.AppImage`（`chmod +x` 后双击运行）或 `.deb`（`sudo apt install ./OpenCraftLauncher-linux-x64.deb`） |

macOS 版没有公证，第一次打开请右键 app →「打开」。可用 `SHA256SUMS.txt` 校验文件。
