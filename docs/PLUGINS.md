# 插件开发 / Plugin API

Open Craft Launcher 的插件用 **Lua 5.4** 编写，运行在启动器进程内，拥有和启动器相同的权限（文件、网络、进程）。只安装你信任的插件。

## 插件结构

```
my-plugin/
├── plugin.json
└── main.lua
```

`plugin.json`：

```json
{
  "id": "my-plugin",
  "name": "我的插件",
  "version": "1.0.0",
  "description": "一句话介绍",
  "author": "你",
  "main": "main.lua",
  "permissions": ["network", "fs"],
  "color": "#4b7bec"
}
```

- `id` 只能包含字母、数字、`-`、`_`、`.`。
- `permissions` 只用于在商店里展示，不会限制插件的能力。
- 可以用 `require("xxx")` 加载插件目录下的其它 Lua 文件。

### 安装方式

- 「插件 → 已安装 → 从文件安装」：选择文件夹、`.zip` 或 `.ocplugin`（就是 zip 改了扩展名）。
- 命令行：`opencraft-launcher --install-plugin my-plugin.ocplugin`
- 发布到插件源（见下文）。

插件安装在数据目录的 `plugins/<id>/` 中，私有数据在 `plugin-data/` 中。

## API 参考

所有 API 都在全局表 `oc` 里。

### 基本信息

| 名称 | 说明 |
| --- | --- |
| `oc.version` | 启动器版本 |
| `oc.os` / `oc.arch` | `windows` / `macos` / `linux`，`x64` / `arm64` |
| `oc.plugin_id` / `oc.plugin_dir` | 当前插件的 id 和目录 |
| `oc.log(...)` | 写入启动器日志 |
| `oc.notify(text, kind?)` | 右下角通知，`kind` 为 `info` / `success` / `warn` / `error` |

### 事件

```lua
oc.on("launch:before", function(ctx)
  table.insert(ctx.jvm, "-Dfoo=bar")
  return ctx          -- 返回修改后的表，或直接修改 ctx
end)
```

| 事件 | ctx 字段 | 可修改 |
| --- | --- | --- |
| `startup` | 无 | — |
| `launch:before` | `instance` `minecraft` `loader` `java` `java_major` `memory_mb` `jvm` `game` `game_dir` `main_class` | `jvm` `game` `java` `main_class` |
| `launch:after` | `instance` `pid` | — |
| `game:exit` | `instance` `code` `seconds` | — |
| `remote:command` | `command` `args` `server` `instance` `player` | 设置 `deny = "原因"` 拒绝这条 OC 远程服务指令 |

### 网络

```lua
local body, status = oc.http.get(url, { ["User-Agent"] = "x" })
local body, status = oc.http.post(url, json_text, { ["Content-Type"] = "application/json" })
oc.http.download(url, path, sha1?)      -- 失败时抛出错误
```

请求会使用启动器的下载镜像设置和代理。

### JSON

`oc.json.encode(value)`、`oc.json.decode(text)`

### 文件

`oc.fs.read(path)`、`oc.fs.write(path, data)`、`oc.fs.exists(path)`、`oc.fs.is_dir(path)`、`oc.fs.mkdir(path)`、`oc.fs.list(dir)`、`oc.fs.size(path)`、`oc.fs.remove(path)`（返回是否成功）、`oc.fs.rename(a, b)`

路径：`oc.paths.data`（启动器数据目录）、`oc.paths.game()`（当前 .minecraft）、`oc.paths.plugin`、`oc.paths.plugin_data`

### 进程

```lua
local code, stdout, stderr = oc.exec("git", { "--version" }, cwd?)
oc.open("https://example.com")     -- 用系统默认程序打开文件、文件夹或网址
oc.spawn(function() ... end)       -- 在后台线程运行（不要在里面调用 UI 函数）
oc.sleep(ms)
```

### 存储与配置

```lua
oc.storage.set("count", 3)        -- 每个插件独立的 JSON 存储
oc.storage.get("count")
oc.config.get("memory_mb")        -- 读写启动器配置（键名见 config.json）
oc.config.set("mirror", "bmclapi")
```

### 启动器数据

- `oc.instances()`：实例列表，每项含 `id` `minecraft` `loader` `loader_version` `dir` `group`
- `oc.launch(instance_id, server?)`：启动实例，可直接进入服务器
- `oc.accounts()`、`oc.add_offline_account(name)`

### 主题与提示

```lua
oc.theme.register({
  id = "ocean", name = "海洋", layout = "pcl",   -- pcl / hmcl / prism / bakaxl
  accent = "#1e90ff", bg = "#eef6ff", panel = "#ffffff", text = "#10233a",
  dark = false, background = "/path/to/image.png",
})
oc.tip("会出现在「你知道吗」里的一句话")
```

### OC 远程服务

服务器可以通过 [OC 远程服务](../server/README.md#oc-远程服务) 发送内置指令以外的指令，由插件处理。玩家需要在「设置 → 远程服务」里允许「插件扩展指令」，并信任该服务器。指令名格式为 `插件前缀.名称`（小写字母、数字、`_.:-`，不能用内置的 `mods` `anticheat` `resourcepacks` `launcher` 等前缀）。

```lua
oc.remote.on("myplugin.hello", function(args, ctx)
  -- ctx: command, args, server = {id, name, address}, instance, player
  oc.notify(ctx.server.name .. " 向你问好")
  return { hi = args.name }          -- 作为结果返回给服务器；error("…") 返回失败
end)

-- 查看或拒绝任何指令（包括内置指令）
oc.on("remote:command", function(ctx)
  if ctx.command == "mods.install" and ctx.server.name ~= "我信任的服" then
    ctx.deny = "插件不允许这个服务器安装模组"
  end
  return ctx
end)
```

服务器端：`/oc send <玩家> myplugin.hello {"name":"Steve"}`，或 HTTP API `POST /api/remote/v1/command`。

### 界面

插件可以添加页面（出现在导航里）和操作（出现在「更多 → 百宝箱」）：

```lua
oc.ui.action({ title = "清理缓存", run = function() ... end })

oc.ui.page({
  id = "main", title = "我的页面",
  render = function(ui)          -- 每帧调用，立即模式
    ui.heading("标题")
    ui.label("正文")
    ui.small("小字")
    local name = ui.input("name", "默认值", "提示文字")
    local on = ui.checkbox("on", "开关", true)
    local v = ui.slider("v", 0, 100, 50)
    if ui.button("按钮") then oc.notify("点了") end
    ui.link("文档", "https://example.com")
    ui.progress(0.4)
    ui.separator(); ui.space(8)
    ui.horizontal(function() ui.button("A"); ui.button("B") end)
    ui.group(function() ui.label("带边框的分组") end)
    ui.collapsing("折叠", function() ui.label("内容") end)
  end,
})
```

`input` / `checkbox` / `slider` 的第一个参数是控件的键，值在启动器运行期间保留；需要持久化时用 `oc.storage`。

## 插件源

插件源就是一个静态的 `index.json`，可以放在任何 HTTP 服务器、GitHub 仓库或 CDN 上。在「插件 → 插件源」里添加地址即可。

```json
{
  "name": "我的插件源",
  "description": "说明",
  "icon": "plugins/source.svg",
  "featured": ["my-plugin"],
  "plugins": [
    {
      "id": "my-plugin",
      "name": "我的插件",
      "version": "1.0.0",
      "description": "一句话介绍",
      "subtitle": "商店里的副标题",
      "longDescription": "详情页的长介绍，支持换行",
      "author": "你",
      "homepage": "https://…",
      "tags": ["tools"],
      "permissions": ["fs"],
      "icon": "plugins/my-plugin.svg",
      "color": "#4b7bec",
      "download": "plugins/my-plugin-1.0.0.ocplugin",
      "sha256": "…",
      "size": 1234,
      "changelog": [{ "version": "1.0.0", "date": "2026-12-13", "notes": ["首个版本"] }]
    }
  ]
}
```

相对路径相对于 `index.json` 所在位置解析。启动器会校验 `sha256`。

官方源就在本仓库的 [`plugin-source/`](../plugin-source) 目录：在 `plugin-source/src/<id>/` 里写插件（`store.json` 存放商店信息，不会打包进插件），然后运行

```
python3 tools/build_plugin_source.py
```

脚本会打包 `.ocplugin` 并重新生成 `index.json`。
