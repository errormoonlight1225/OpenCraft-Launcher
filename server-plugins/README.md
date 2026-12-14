# OpenCraft Remote：服务器插件 / 模组

让你的 Minecraft 服务器通过 [OC 远程服务](../server/README.md#oc-远程服务) 与玩家的 Open Craft Launcher 通信：查看模组和资源包、为玩家安装模组、进服时做反作弊自查、在启动器里显示消息。

| 文件 | 适用 |
| --- | --- |
| `OpenCraftRemote-paper-<版本>.jar` | Paper / Spigot / Purpur 1.20.1 及以上（Java 17+） |
| `opencraft-remote-fabric-<版本>.jar` | Fabric 1.21.x 服务器（需要 Fabric API，Java 21） |

发布页（Releases）里有编译好的文件。只有 **开启了 OC 远程服务、并信任你的服务器** 的玩家会响应，而且只执行他们允许的指令类型。

## 设置

1. 在 Open Craft Launcher 中登录 OC 账号（「联机」页），然后打开「设置 → 远程服务 → 我是服务器主」，填写服务器名称和玩家用来连接的地址，点「登记」。
2. 在服务器上执行 `/oc claim <验证码>`（验证码会被临时加进 MOTD），回到启动器点「验证」。启动器会显示 API 密钥（只显示一次）。
3. 把 OpenCraft 服务器地址和密钥填进配置：
   - Paper：`plugins/OpenCraftRemote/config.yml` 的 `url`、`key`
   - Fabric：`config/opencraft-remote.json` 的 `url`、`key`
4. 执行 `/oc reload`、`/oc claim clear`，再用 `/oc status` 确认。

## 指令（需要 OP / `opencraft.remote.admin`）

| 指令 | 说明 |
| --- | --- |
| `/oc status` | 连接状态 |
| `/oc claim <验证码>` / `/oc claim clear` | 把验证码加进 / 移出 MOTD |
| `/oc players` | 已连接远程服务的玩家（✔ 表示玩家名经过正版 / 外置登录验证） |
| `/oc info <玩家>` | 启动器、系统、实例信息 |
| `/oc mods <玩家>` | 模组列表（模组 ID、版本、文件名） |
| `/oc packs <玩家>` | 资源包列表 |
| `/oc scan <玩家>` | 反作弊自查 |
| `/oc install <玩家> <Modrinth 项目>` | 安装模组（自动选择适合玩家实例的版本，含前置）；`version:<版本ID>` 安装指定版本 |
| `/oc disable <玩家> <文件名>` / `/oc enable …` | 停用 / 启用模组 |
| `/oc msg <玩家\|*> <消息>` | 在启动器里显示消息 |
| `/oc send <玩家> <指令> [JSON]` | 发送任意指令（包括启动器插件注册的指令） |
| `/oc reload` | 重新读取配置 |

模组的安装和停用在玩家 **下次启动游戏** 时生效。

## 进服检查（可选）

| Paper | Fabric | 说明 |
| --- | --- | --- |
| `scan-on-join` | `scanOnJoin` | 玩家进入后自动做反作弊自查，发现可疑项时通知 OP（`opencraft.remote.notify`） |
| `kick-on-flagged` | `kickOnFlagged` | 自查发现可疑项时踢出 |
| `require-remote` | `requireRemote` | 踢出没有连接远程服务的玩家（只适合要求所有人使用 Open Craft Launcher 的服务器） |
| `join-delay` | `joinDelay` | 进入后等待几秒再检查（默认 5） |

> 反作弊自查是启动器在玩家电脑上做的检查（已知作弊模组、可疑的 Java Agent、X 光资源包）。修改过的客户端可以伪造结果，请把它当作辅助手段，而不是唯一依据。

## 给其他插件 / 模组用的 API

```java
import dev.opencraft.remote.OcRemote;
import dev.opencraft.remote.OcRemoteClient;

OcRemoteClient oc = OcRemote.client();   // Paper 也可以 Bukkit.getServicesManager().load(OcRemoteClient.class)
oc.send("Steve", "mods.list", null).thenAccept(r -> {
    if (r.ok()) getLogger().info(r.result().toString());
    else getLogger().info("失败：" + r.error());
});
oc.players().thenAccept(list -> list.forEach(p -> getLogger().info(p.player() + " " + p.verified())));
```

回调在 HTTP 线程上执行；需要操作世界时请切回主线程。

## 构建

```bash
cd server-plugins
gradle build        # Gradle 8.14+、JDK 21
# paper/build/libs/OpenCraftRemote-paper-*.jar
# fabric/build/libs/opencraft-remote-fabric-*.jar
```

两个项目共用 `common/` 中的代码（HTTP 客户端、`/oc` 指令、进服检查）。
