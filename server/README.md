# OpenCraft 网络服务器

Open Craft Launcher 的 OpenCraft 服务器：联机（信令 / 聊天 / 中继）、账号登录，以及 OC 远程服务。无数据库（数据存成一个 JSON 文件），只依赖 `ws`。

## 运行

```bash
cd server
npm install
PORT=7650 node index.js
```

或使用 Docker：

```bash
docker build -t opencraft-net server
docker run -d -p 7650:7650 -p 7650:7650/udp -v opencraft-data:/app/data --name opencraft-net opencraft-net
```

账号、登录会话和远程服务登记的服务器保存在 `data/ocn.json`（Docker 中为 `/app/data`，请挂载卷）。

测试：`npm test`。

然后在启动器「联机」页（或「设置 → 远程服务」）把服务器地址填成 `ws://你的IP:7650/ws`。

联机优先走 P2P：玩家之间先尝试直连（局域网 / IPv6），再用 UDP 打洞建立 QUIC 连接，都失败时才经过本服务器中继。服务器在同一端口的 **UDP** 上提供 STUN，用来帮助打洞，所以防火墙要同时放行 TCP 和 UDP 的 7650。若前面放了 Nginx，TCP 走 Nginx，UDP 7650 仍需直接开放（不开也能用，启动器会退回公共 STUN 服务器）。公网部署建议放在 Nginx / Caddy 后面启用 TLS（`wss://`），并设置 `OCN_TRUST_PROXY=1`。

Nginx 示例：

```nginx
location / {
    proxy_pass http://127.0.0.1:7650;
    proxy_http_version 1.1;
    proxy_set_header Upgrade $http_upgrade;
    proxy_set_header Connection "upgrade";
    proxy_set_header X-Forwarded-For $remote_addr;
    proxy_read_timeout 1h;
}
```

## 环境变量

| 变量 | 默认值 | 说明 |
| --- | --- | --- |
| `PORT` | `7650` | 监听端口 |
| `HOST` | `0.0.0.0` | 监听地址 |
| `OCN_NAME` | `OpenCraft Network` | 显示给客户端的服务器名 |
| `OCN_MOTD` | 空 | 欢迎语 |
| `OCN_MAX_CLIENTS` | `5000` | 最大在线人数 |
| `OCN_MAX_RELAYS` | `500` | 同时中继的 TCP 连接数 |
| `OCN_RELAY_KBPS` | `0` | 每条中继连接限速（KiB/s，0 为不限） |
| `OCN_TRUST_PROXY` | `0` | 设为 `1` 时使用 `X-Forwarded-For` 作为玩家地址 |
| `OCN_DATA_DIR` | `./data` | 数据目录；设为空字符串则只存在内存中 |
| `OCN_REQUIRE_LOGIN` | `1` | 联机是否需要登录；设为 `0` 允许旧版客户端匿名连接 |
| `OCN_ALLOW_REGISTER` | `1` | 是否开放 OC 账号注册 |
| `OCN_ALLOW_MOJANG` | `1` | 是否接受正版（Microsoft）账户验证 |
| `OCN_YGG_HOSTS` | 空 | 只接受这些外置登录（authlib-injector）服务器，逗号分隔的主机名；空 = 接受任何 https 外置登录 |
| `OCN_ALLOW_PRIVATE` | `0` | 允许外置登录地址和远程服务的服务器地址指向内网 / 本机（只在局域网自建时打开） |

## 工作原理

1. 房主在游戏中「对局域网开放」，启动器监听 Minecraft 的局域网组播（`224.0.2.60:4445`）自动得到端口，并启动一个需要房间密钥才能连接的隧道端口。
2. 玩家加入房间后，房主通过信令把候选地址（局域网 IPv4、IPv6、服务器观测到的公网地址）和房间密钥发给玩家。
3. 玩家并行探测这些地址，第一个握手成功的用于直连；全部失败时，每条游戏连接通过 `/relay/<sid>` 由服务器转发。
4. 玩家本机启动 `127.0.0.1` 代理，并在局域网组播里广播，所以房间会直接出现在游戏「多人游戏」列表中。

房间和最近 50 条大厅消息只在内存中。

## 账号与登录

联机需要登录（`OCN_REQUIRE_LOGIN=0` 可关闭）。两种方式：

- **OC 账号**：用户名 + 密码，在本服务器注册。密码用 scrypt 加盐哈希保存。
- **Minecraft 账户验证**：正版或外置登录。和进入正版服务器一样走会话服务器的 join / hasJoined 握手，启动器不会把账户密码或令牌发给本服务器。外置登录的身份按外置服务器区分（`ygg:<主机>:<uuid>`）。

登录得到 30 天有效的令牌（服务器只保存其 SHA-256）。

| 接口 | 说明 |
| --- | --- |
| `POST /api/auth/register` `{username, password}` | 注册 OC 账号 → `{token, user}` |
| `POST /api/auth/login` `{username, password}` | 登录 → `{token, user}` |
| `POST /api/auth/mc/start` | 开始 Minecraft 账户验证 → `{serverId}`（120 秒内有效） |
| `POST /api/auth/mc/finish` `{serverId, name, api?}` | 启动器已向会话服务器 join 后调用；`api` 为外置登录地址 → `{token, user}` |
| `GET /api/auth/me` | 当前用户 |
| `POST /api/auth/logout` | 注销令牌 |

## OC 远程服务

让 Minecraft 服务器（通过插件、服务端模组或任何 HTTP 客户端）向玩家的启动器发送指令：读取模组列表、安装 / 停用模组、反作弊自查、读取资源包列表、显示消息，以及启动器插件注册的指令。玩家必须在启动器里开启远程服务、同意免责声明、信任该服务器，并且只会执行他们允许的指令类型。

现成的 Paper / Spigot 插件和 Fabric 服务端模组见 [server-plugins/](../server-plugins/README.md)。

**服务器主**（用 OC 登录令牌，也可以直接在启动器「设置 → 远程服务 → 我是服务器主」里操作）：

| 接口 | 说明 |
| --- | --- |
| `GET /api/remote/servers` | 我登记的服务器 |
| `POST /api/remote/servers` `{name, address}` | 登记服务器（每个账号最多 10 个）→ `server.claim` 是验证码 |
| `POST /api/remote/servers/:id/verify` | 本服务器 ping 该地址，MOTD 中含有验证码即验证通过，返回 API 密钥 `ocs_…`（只返回这一次；再次验证会换新密钥） |
| `DELETE /api/remote/servers/:id` | 删除 |

**游戏服务器**（`Authorization: Bearer ocs_…`）：

| 接口 | 说明 |
| --- | --- |
| `GET /api/remote/v1/server` | 本服务器信息 |
| `GET /api/remote/v1/players` | 已连接并信任本服务器的玩家：`{player, verified, mc, loader, caps, since}`；`verified` 表示玩家名经过正版 / 外置登录验证 |
| `POST /api/remote/v1/command` `{player, command, args?, timeout?}` | 发送指令，等待启动器回复（`timeout` 秒，1–300，默认 30）→ `{ok, result}` 或 `{ok: false, error}`；`player` 为 `*` 时发给所有人 → `{results: {玩家: …}}` |

内置指令：

| 指令 | 参数 | 结果 | 玩家需要允许 |
| --- | --- | --- | --- |
| `ping` | | `{pong, time}` | 始终允许 |
| `info` | | 启动器版本、系统、实例、Minecraft 版本、加载器 | 始终允许 |
| `message` | `{text}` | 在启动器中显示消息 | 始终允许 |
| `mods.list` | | `{mods: [{file, enabled, size, sha1, id, version, name}]}` | 读取模组列表 |
| `mods.install` | `{project}` 或 `{version}`（Modrinth），或 `{url, sha1 或 sha512, filename?}`（仅 https） | `{installed, restart_required}` | 安装 / 停用模组 |
| `mods.remove` / `mods.enable` | `{file}` | 改名为 `.disabled` / 改回 | 安装 / 停用模组 |
| `anticheat.scan` | | `{clean, flagged: [{type, file/arg, reason}], mods, note}` | 反作弊自查 |
| `resourcepacks.list` | | `{resourcepacks: [{file, size, enabled}]}` | 读取资源包列表 |
| `launcher.version` | | `{version, os, arch}` | 启动器版本查询 |
| `launcher.check` | | `{current, latest?, update_available, release_url?}`（只检查启动器官方发布，不下载、不安装） | 启动器版本查询 |
| 其他 | 任意 | 由启动器插件（`oc.remote.on`）处理 | 插件扩展指令 |

> 远程服务**只能**触发上表中这些明确的、按权限分项的指令。它**不能**让启动器运行任意命令、下载并执行脚本（如 `irm｜iex`）、提权，或替换启动器本身。`launcher.check` 只是让启动器检查它**自己的**官方发布，是否更新由玩家在启动器里确认，且只从官方发布下载。

常见错误：`PLAYER_NOT_CONNECTED`（玩家没开远程服务 / 没信任本服务器）、`CAP_DENIED` / `PERMISSION_DENIED`（玩家没允许这类指令）、`TIMEOUT`、`UNKNOWN_COMMAND`、`BAD_KEY`。

启动器通过 WebSocket `/remote` 连接：`attach {address, player, mc, loader, token?}` → `server` / `none`；玩家同意后 `consent {allow, caps}`；之后收到 `cmd {id, command, args}` 并回复 `result {id, ok, result | error}`。

反作弊自查是启动器在玩家电脑上做的检查，修改过的客户端可以伪造结果，只能作为参考。
