package dev.opencraft.remote;

import com.google.gson.JsonElement;
import com.google.gson.JsonObject;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Locale;
import java.util.function.Consumer;

/**
 * Platform-independent part of the OpenCraft Remote plugin / mod: settings,
 * the {@code /oc} command and the join check. Paper and Fabric provide a
 * {@link Platform}.
 */
public final class OcRemote {
    public static final String VERSION = "1.0.0";
    private static final OcRemoteClient CLIENT = new OcRemoteClient();

    /** The shared client, for other plugins and mods. */
    public static OcRemoteClient client() {
        return CLIENT;
    }

    /** Settings (config.yml on Paper, config/opencraft-remote.json on Fabric). */
    public static final class Settings {
        /** OpenCraft network server, e.g. https://ocn.example.com */
        public String url = "";
        /** API key from the launcher (设置 → 远程服务 → 我是服务器主) */
        public String key = "";
        /** Verification code appended to the MOTD while it is set */
        public String claim = "";
        /** Run anticheat.scan when a player joins */
        public boolean scanOnJoin = false;
        /** Kick players whose scan flags something (needs scanOnJoin) */
        public boolean kickOnFlagged = false;
        /** Kick players whose launcher is not connected to the remote service */
        public boolean requireRemote = false;
        /** Seconds to wait after a join before checking (the launcher connects while the player logs in) */
        public int joinDelay = 5;
        public String kickMessage = "请在 Open Craft Launcher 中开启 OC 远程服务并信任本服务器后再进入";
    }

    /** What the plugin / mod needs from the server software. */
    public interface Platform {
        Settings settings();

        void saveSettings();

        /** Run on the server thread. */
        void sync(Runnable r);

        /** Run on the server thread after a delay. */
        void later(int seconds, Runnable r);

        void kick(String player, String reason);

        /** Tell online admins (permission opencraft.remote.notify / op). */
        void notifyAdmins(String message);

        void log(String message);

        /** Called after settings changed (e.g. refresh the MOTD). */
        default void settingsChanged() {
        }
    }

    private final Platform p;

    public OcRemote(Platform p) {
        this.p = p;
        reload();
    }

    public void reload() {
        Settings s = p.settings();
        CLIENT.configure(s.url, s.key);
    }

    /** MOTD with the claim code appended (when one is set). */
    public String motd(String base) {
        String c = p.settings().claim;
        return c == null || c.isBlank() ? base : base + " " + c.trim();
    }

    /* ---------------- join check ---------------- */

    public void onJoin(String player, Consumer<String> kick) {
        Settings s = p.settings();
        if (!CLIENT.configured() || !(s.scanOnJoin || s.requireRemote)) return;
        p.later(Math.max(1, s.joinDelay), () -> {
            if (s.scanOnJoin) {
                CLIENT.send(player, "anticheat.scan", null, 20).thenAccept(r -> p.sync(() -> {
                    if (!r.ok()) {
                        if (s.requireRemote && ("PLAYER_NOT_CONNECTED".equals(r.error()) || "NOT_ALLOWED".equals(r.error()))) kick.accept(s.kickMessage);
                        else if (!"PLAYER_NOT_CONNECTED".equals(r.error())) p.log(player + " 的反作弊自查失败：" + r.error());
                        return;
                    }
                    List<String> lines = Format.scan(r.result());
                    boolean clean = r.result().getAsJsonObject().has("clean") && r.result().getAsJsonObject().get("clean").getAsBoolean();
                    if (!clean) {
                        p.notifyAdmins("§e[OC] " + player + " 的自查发现可疑项：");
                        for (String l : lines) p.notifyAdmins("§7  " + l);
                        if (s.kickOnFlagged) kick.accept("反作弊自查未通过：" + String.join("；", lines));
                    }
                }));
            } else {
                CLIENT.players().thenAccept(list -> p.sync(() -> {
                    boolean on = list.stream().anyMatch(x -> x.player().equalsIgnoreCase(player));
                    if (!on) kick.accept(s.kickMessage);
                }));
            }
        });
    }

    /* ---------------- /oc command ---------------- */

    public static final String USAGE = String.join("\n",
            "§6OpenCraft Remote " + VERSION,
            "§e/oc status §7- 连接状态",
            "§e/oc claim <验证码>|clear §7- 把验证码放进 MOTD（在启动器里点「验证」前）",
            "§e/oc players §7- 已连接远程服务的玩家",
            "§e/oc info|mods|packs|scan <玩家> §7- 启动器信息 / 模组 / 资源包 / 反作弊自查",
            "§e/oc install <玩家> <Modrinth 项目|version:版本ID> §7- 安装模组（下次启动生效）",
            "§e/oc disable|enable <玩家> <文件名> §7- 停用 / 启用模组",
            "§e/oc msg <玩家|*> <消息> §7- 在玩家的启动器里显示消息",
            "§e/oc send <玩家> <指令> [JSON 参数] §7- 发送任意指令",
            "§e/oc reload §7- 重新读取配置");

    /** Handle {@code /oc <args...>}; replies may arrive later (asynchronously). */
    public void command(String[] args, Consumer<String> reply, Runnable reloadConfig) {
        Consumer<String> out = msg -> p.sync(() -> {
            for (String line : msg.split("\n")) reply.accept(line);
        });
        if (args.length == 0 || args[0].equalsIgnoreCase("help")) {
            out.accept(USAGE);
            return;
        }
        String sub = args[0].toLowerCase(Locale.ROOT);
        String[] rest = Arrays.copyOfRange(args, 1, args.length);
        switch (sub) {
            case "reload" -> {
                reloadConfig.run();
                reload();
                p.settingsChanged();
                out.accept("§a已重新读取配置" + (CLIENT.configured() ? "" : "（尚未填写 url / key）"));
            }
            case "claim" -> {
                if (rest.length != 1) {
                    out.accept("§c用法：/oc claim <验证码>|clear");
                    return;
                }
                p.settings().claim = rest[0].equalsIgnoreCase("clear") ? "" : rest[0];
                p.saveSettings();
                p.settingsChanged();
                out.accept(p.settings().claim.isEmpty() ? "§a已从 MOTD 移除验证码" : "§a验证码已加入 MOTD，现在可以在启动器里点「验证」，验证后执行 /oc claim clear");
            }
            case "status" -> {
                if (!CLIENT.configured()) {
                    out.accept("§c尚未配置：在配置文件中填写 url 和 key，然后 /oc reload");
                    return;
                }
                CLIENT.server().thenAccept(o -> {
                    if (o.has("server")) {
                        JsonObject s = o.getAsJsonObject("server");
                        out.accept("§a已连接 OC 远程服务：§f" + OcRemoteClient.str(s, "name") + " §7(" + OcRemoteClient.str(s, "address") + ")");
                    } else {
                        out.accept("§c无法使用 OC 远程服务：" + OcRemoteClient.str(o, "error"));
                    }
                });
            }
            case "players" -> CLIENT.players().thenAccept(list -> {
                if (list.isEmpty()) {
                    out.accept("§7没有玩家的启动器连接到远程服务");
                    return;
                }
                StringBuilder b = new StringBuilder("§6已连接远程服务的玩家（" + list.size() + "）：");
                for (OcRemoteClient.RemotePlayer x : list) {
                    b.append("\n§f").append(x.player()).append(x.verified() ? " §a✔已验证" : " §7未验证")
                            .append(" §7").append(x.mc()).append(' ').append(x.loader())
                            .append(" 权限：").append(x.caps().isEmpty() ? "无" : String.join(",", x.caps()));
                }
                out.accept(b.toString());
            });
            case "info", "mods", "packs", "scan" -> {
                if (rest.length != 1) {
                    out.accept("§c用法：/oc " + sub + " <玩家>");
                    return;
                }
                String cmd = switch (sub) {
                    case "info" -> "info";
                    case "mods" -> "mods.list";
                    case "packs" -> "resourcepacks.list";
                    default -> "anticheat.scan";
                };
                CLIENT.send(rest[0], cmd, null).thenAccept(r -> out.accept(r.ok() ? String.join("\n", lines(sub, rest[0], r.result())) : "§c" + rest[0] + "：" + Format.error(r.error())));
            }
            case "install" -> {
                if (rest.length != 2) {
                    out.accept("§c用法：/oc install <玩家> <Modrinth 项目|version:版本ID>");
                    return;
                }
                JsonObject a = new JsonObject();
                // "version:<id>" installs that exact Modrinth version; anything else is a project slug / id
                // (the launcher picks the newest version for the player's Minecraft version and loader).
                if (rest[1].startsWith("version:")) a.addProperty("version", rest[1].substring(8));
                else a.addProperty("project", rest[1]);
                out.accept("§7正在请求 " + rest[0] + " 的启动器安装 " + rest[1] + "…");
                CLIENT.send(rest[0], "mods.install", a, 120).thenAccept(r -> out.accept(r.ok() ? "§a已安装：" + Format.joinArray(r.result(), "installed") + "（玩家下次启动游戏时生效）" : "§c安装失败：" + Format.error(r.error())));
            }
            case "disable", "enable" -> {
                if (rest.length != 2) {
                    out.accept("§c用法：/oc " + sub + " <玩家> <文件名>");
                    return;
                }
                JsonObject a = new JsonObject();
                a.addProperty("file", rest[1]);
                CLIENT.send(rest[0], sub.equals("disable") ? "mods.remove" : "mods.enable", a).thenAccept(r -> out.accept(r.ok() ? "§a完成（玩家下次启动游戏时生效）" : "§c失败：" + Format.error(r.error())));
            }
            case "msg" -> {
                if (rest.length < 2) {
                    out.accept("§c用法：/oc msg <玩家|*> <消息>");
                    return;
                }
                JsonObject a = new JsonObject();
                a.addProperty("text", String.join(" ", Arrays.copyOfRange(rest, 1, rest.length)));
                if (rest[0].equals("*")) {
                    CLIENT.broadcast("message", a, 10).thenAccept(m -> out.accept("§a已发送给 " + m.values().stream().filter(OcRemoteClient.Result::ok).count() + " 个启动器"));
                } else {
                    CLIENT.send(rest[0], "message", a, 10).thenAccept(r -> out.accept(r.ok() ? "§a已发送" : "§c失败：" + Format.error(r.error())));
                }
            }
            case "send" -> {
                if (rest.length < 2) {
                    out.accept("§c用法：/oc send <玩家> <指令> [JSON 参数]");
                    return;
                }
                JsonObject a = null;
                if (rest.length > 2) {
                    try {
                        a = com.google.gson.JsonParser.parseString(String.join(" ", Arrays.copyOfRange(rest, 2, rest.length))).getAsJsonObject();
                    } catch (RuntimeException e) {
                        out.accept("§c参数不是 JSON 对象");
                        return;
                    }
                }
                CLIENT.send(rest[0], rest[1], a).thenAccept(r -> out.accept(r.ok() ? "§a" + r.result() : "§c" + Format.error(r.error())));
            }
            default -> out.accept(USAGE);
        }
    }

    private static List<String> lines(String sub, String player, JsonElement result) {
        List<String> l = new ArrayList<>();
        switch (sub) {
            case "info" -> l.addAll(Format.info(player, result));
            case "mods" -> l.addAll(Format.mods(player, result));
            case "packs" -> l.addAll(Format.packs(player, result));
            default -> {
                boolean clean = result.isJsonObject() && result.getAsJsonObject().has("clean") && result.getAsJsonObject().get("clean").getAsBoolean();
                l.add(clean ? "§a" + player + " 的自查未发现问题" : "§e" + player + " 的自查发现可疑项：");
                for (String s : Format.scan(result)) l.add("§7  " + s);
                l.add("§8（启动器自查结果仅供参考，修改过的客户端可以伪造结果）");
            }
        }
        return l;
    }

    /** Tab completion for the first argument. */
    public static final List<String> SUBCOMMANDS = List.of("status", "claim", "players", "info", "mods", "packs", "scan", "install", "disable", "enable", "msg", "send", "reload", "help");
}
