# OpenCraft 网络服务器

Open Craft Launcher 联机功能的信令 / 聊天 / 中继服务器。单文件、无数据库，只依赖 `ws`。

## 运行

```bash
cd server
npm install
PORT=7650 node index.js
```

或使用 Docker：

```bash
docker build -t opencraft-net server
docker run -d -p 7650:7650 -p 7650:7650/udp --name opencraft-net opencraft-net
```

然后在启动器「设置 → 联机」里把服务器地址填成 `ws://你的IP:7650/ws`。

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

## 工作原理

1. 房主在游戏中「对局域网开放」，启动器监听 Minecraft 的局域网组播（`224.0.2.60:4445`）自动得到端口，并启动一个需要房间密钥才能连接的隧道端口。
2. 玩家加入房间后，房主通过信令把候选地址（局域网 IPv4、IPv6、服务器观测到的公网地址）和房间密钥发给玩家。
3. 玩家并行探测这些地址，第一个握手成功的用于直连；全部失败时，每条游戏连接通过 `/relay/<sid>` 由服务器转发。
4. 玩家本机启动 `127.0.0.1` 代理，并在局域网组播里广播，所以房间会直接出现在游戏「多人游戏」列表中。

服务器不保存任何数据：用户、房间和最近 50 条大厅消息都只在内存中。
