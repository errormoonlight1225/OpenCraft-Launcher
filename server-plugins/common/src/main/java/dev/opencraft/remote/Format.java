package dev.opencraft.remote;

import com.google.gson.JsonElement;
import com.google.gson.JsonObject;

import java.util.ArrayList;
import java.util.List;

/** Turns command results into chat lines. */
final class Format {
    private Format() {
    }

    static String error(String code) {
        if (code == null) return "未知错误";
        return switch (code) {
            case "PLAYER_NOT_CONNECTED" -> "该玩家的启动器没有连接远程服务（未开启、未信任本服务器，或不是 Open Craft Launcher）";
            case "CAP_DENIED", "PERMISSION_DENIED" -> "玩家没有允许这类指令";
            case "NOT_ALLOWED" -> "玩家没有信任本服务器";
            case "TIMEOUT" -> "启动器没有及时响应";
            case "BAD_KEY" -> "API 密钥无效（在启动器里重新生成，然后 /oc reload）";
            case "NOT_CONFIGURED" -> "尚未配置 url / key";
            case "UNKNOWN_COMMAND" -> "启动器不认识这个指令";
            case "NO_COMPATIBLE_VERSION" -> "Modrinth 上没有适合玩家实例的版本";
            case "MOD_NOT_FOUND" -> "找不到这个模组文件";
            default -> code;
        };
    }

    static String joinArray(JsonElement result, String key) {
        List<String> out = new ArrayList<>();
        for (JsonElement e : OcRemoteClient.arr(result, key)) out.add(e.getAsString());
        return String.join("、", out);
    }

    static List<String> info(String player, JsonElement r) {
        List<String> l = new ArrayList<>();
        if (!r.isJsonObject()) return l;
        JsonObject o = r.getAsJsonObject();
        l.add("§6" + player + "§7：" + s(o, "launcher") + " " + s(o, "version") + " · " + s(o, "os") + " " + s(o, "arch"));
        l.add("§7实例 " + s(o, "instance") + " · Minecraft " + s(o, "mc") + " · " + s(o, "loader") + " " + s(o, "loader_version"));
        return l;
    }

    static List<String> mods(String player, JsonElement r) {
        List<String> l = new ArrayList<>();
        var arr = OcRemoteClient.arr(r, "mods");
        l.add("§6" + player + " 的模组（" + arr.size() + "）：");
        for (JsonElement e : arr) {
            JsonObject m = e.getAsJsonObject();
            boolean on = m.has("enabled") && m.get("enabled").getAsBoolean();
            String id = s(m, "id");
            l.add((on ? "§f" : "§8") + (id.isEmpty() ? s(m, "file") : id + " " + s(m, "version")) + " §7" + s(m, "file") + (on ? "" : " (已停用)"));
        }
        return l;
    }

    static List<String> packs(String player, JsonElement r) {
        List<String> l = new ArrayList<>();
        var arr = OcRemoteClient.arr(r, "resourcepacks");
        l.add("§6" + player + " 的资源包（" + arr.size() + "）：");
        for (JsonElement e : arr) {
            JsonObject m = e.getAsJsonObject();
            boolean on = m.has("enabled") && m.get("enabled").getAsBoolean();
            l.add((on ? "§f✔ " : "§8  ") + s(m, "file"));
        }
        return l;
    }

    static List<String> scan(JsonElement r) {
        List<String> l = new ArrayList<>();
        for (JsonElement e : OcRemoteClient.arr(r, "flagged")) {
            JsonObject f = e.getAsJsonObject();
            String what = !s(f, "file").isEmpty() ? s(f, "file") : s(f, "arg");
            l.add(s(f, "reason") + "：" + what);
        }
        return l;
    }

    private static String s(JsonObject o, String k) {
        return OcRemoteClient.str(o, k);
    }
}
