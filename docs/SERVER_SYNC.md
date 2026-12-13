# 服务器模组同步 / Server modpack sync

Open Craft Launcher 可以把一个实例“订阅”到服务器提供的模组清单。每次启动前，启动器会自动：

1. 下载缺少或哈希不一致的文件；
2. 删除上次同步过、但服务器已移除的文件；
3. （独占模式）把 `mods/` 里服务器没有提供的模组改名为 `.disabled`；
4. 如果清单带 `server`，自动填入“启动后自动进入服务器”。

## 清单格式

```json
{
  "format": "opencraft-sync",
  "version": 1,
  "name": "我的服务器",
  "minecraft": "1.20.1",
  "loader": { "type": "fabric", "version": "0.15.11" },
  "server": "mc.example.com:25565",
  "baseUrl": "https://cdn.example.com/pack/",
  "exclusive": ["mods"],
  "message": "欢迎！",
  "remove": ["mods/old-mod.jar"],
  "files": [
    { "path": "mods/lithium.jar", "url": "mods/lithium.jar", "sha1": "…", "size": 123456 },
    { "path": "mods/sodium.jar", "url": "https://cdn.modrinth.com/…", "sha1": "…" }
  ]
}
```

- `url` 可以是绝对地址，也可以相对于 `baseUrl`（缺省为清单自身所在目录）。
- `path` 不能逃出实例目录（`../` 会被拒绝）。
- 也可以直接填写一个 `.mrpack` 地址，Modrinth 整合包会被当作清单处理（包括 overrides）。

## 生成清单

- 启动器内：实例 → 服务器同步 → “从此实例生成清单”。
- 命令行：`opencraft-launcher --make-sync-manifest ./server --folders mods,config --base-url https://cdn.example.com/pack/ --minecraft 1.20.1 --server mc.example.com`

把目录和 `opencraft-sync.json` 一起上传到任意静态托管（GitHub Pages、对象存储、Nginx），把 json 的地址发给玩家即可。
