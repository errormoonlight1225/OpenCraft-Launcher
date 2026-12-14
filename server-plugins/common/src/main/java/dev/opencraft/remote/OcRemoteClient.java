package dev.opencraft.remote;

import com.google.gson.Gson;
import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;

import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.time.Duration;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CompletableFuture;

/**
 * HTTP client for the OC remote service game-server API
 * ({@code /api/remote/v1/*} on an OpenCraft network server).
 *
 * <p>All calls are asynchronous and never throw: failures complete with a
 * {@link Result} whose {@code ok} is false. Thread-safe.
 *
 * <p>Other plugins / mods can use it through {@link OcRemote#client()}:
 * <pre>{@code
 * OcRemote.client().send("Steve", "mods.list", null).thenAccept(r -> {
 *     if (r.ok()) getLogger().info(r.result().toString());
 * });
 * }</pre>
 */
public final class OcRemoteClient {
    private static final Gson GSON = new Gson();
    // HTTP/1.1: an h2c upgrade on plain http would be taken for a WebSocket upgrade by the Node server.
    private final HttpClient http = HttpClient.newBuilder().version(HttpClient.Version.HTTP_1_1).connectTimeout(Duration.ofSeconds(10)).build();
    private volatile String base = "";
    private volatile String key = "";

    /** Result of one command: {@code result} on success, {@code error} (e.g. PLAYER_NOT_CONNECTED, CAP_DENIED, PERMISSION_DENIED, TIMEOUT) otherwise. */
    public record Result(boolean ok, JsonElement result, String error) {
        public static Result fail(String error) {
            return new Result(false, null, error);
        }
    }

    /** A player whose launcher is connected and trusts this server. {@code verified}: the name is proven by a Minecraft session sign-in. */
    public record RemotePlayer(String player, boolean verified, String mc, String loader, List<String> caps) {
    }

    /** @param url the OpenCraft server, e.g. {@code https://ocn.example.com} (ws:// and wss:// URLs are accepted too) */
    public void configure(String url, String key) {
        String u = url == null ? "" : url.trim();
        if (u.startsWith("wss://")) u = "https://" + u.substring(6);
        else if (u.startsWith("ws://")) u = "http://" + u.substring(5);
        while (u.endsWith("/")) u = u.substring(0, u.length() - 1);
        if (u.endsWith("/ws")) u = u.substring(0, u.length() - 3);
        this.base = u;
        this.key = key == null ? "" : key.trim();
    }

    public boolean configured() {
        return !base.isEmpty() && !key.isEmpty();
    }

    private CompletableFuture<JsonObject> call(String method, String path, JsonObject body, int timeoutSec) {
        if (!configured()) {
            JsonObject o = new JsonObject();
            o.addProperty("ok", false);
            o.addProperty("error", "NOT_CONFIGURED");
            return CompletableFuture.completedFuture(o);
        }
        HttpRequest.Builder b = HttpRequest.newBuilder(URI.create(base + path))
                .timeout(Duration.ofSeconds(timeoutSec + 10L))
                .header("Authorization", "Bearer " + key)
                .header("User-Agent", "OpenCraftRemote/" + OcRemote.VERSION);
        if (body != null) {
            b.header("Content-Type", "application/json").method(method, HttpRequest.BodyPublishers.ofString(GSON.toJson(body)));
        } else {
            b.method(method, HttpRequest.BodyPublishers.noBody());
        }
        return http.sendAsync(b.build(), HttpResponse.BodyHandlers.ofString()).handle((resp, err) -> {
            JsonObject o;
            if (err != null) {
                o = new JsonObject();
                o.addProperty("ok", false);
                o.addProperty("error", "NETWORK: " + err.getMessage());
                return o;
            }
            try {
                JsonElement e = JsonParser.parseString(resp.body());
                o = e.isJsonObject() ? e.getAsJsonObject() : new JsonObject();
            } catch (RuntimeException ex) {
                o = new JsonObject();
            }
            if (resp.statusCode() == 401) {
                o.addProperty("ok", false);
                o.addProperty("error", "BAD_KEY");
            } else if (resp.statusCode() >= 400 && !o.has("error")) {
                o.addProperty("ok", false);
                o.addProperty("error", "HTTP_" + resp.statusCode());
            }
            return o;
        });
    }

    private static Result toResult(JsonObject o) {
        boolean ok = o.has("ok") && o.get("ok").getAsBoolean();
        if (ok) return new Result(true, o.get("result"), null);
        String err = o.has("error") && o.get("error").isJsonPrimitive() ? o.get("error").getAsString() : "FAILED";
        return Result.fail(err);
    }

    /** This server as the OpenCraft server knows it: {id, name, address, verified}. Completes with an object containing "error" on failure. */
    public CompletableFuture<JsonObject> server() {
        return call("GET", "/api/remote/v1/server", null, 5);
    }

    public CompletableFuture<List<RemotePlayer>> players() {
        return call("GET", "/api/remote/v1/players", null, 5).thenApply(o -> {
            List<RemotePlayer> out = new ArrayList<>();
            if (o.has("players") && o.get("players").isJsonArray()) {
                for (JsonElement e : o.getAsJsonArray("players")) {
                    JsonObject p = e.getAsJsonObject();
                    List<String> caps = new ArrayList<>();
                    if (p.has("caps")) for (JsonElement c : p.getAsJsonArray("caps")) caps.add(c.getAsString());
                    out.add(new RemotePlayer(str(p, "player"), p.has("verified") && p.get("verified").getAsBoolean(), str(p, "mc"), str(p, "loader"), caps));
                }
            }
            return out;
        });
    }

    /** Send a command to one player's launcher (30 s timeout). */
    public CompletableFuture<Result> send(String player, String command, JsonObject args) {
        return send(player, command, args, 30);
    }

    public CompletableFuture<Result> send(String player, String command, JsonObject args, int timeoutSec) {
        JsonObject body = new JsonObject();
        body.addProperty("player", player);
        body.addProperty("command", command);
        if (args != null) body.add("args", args);
        body.addProperty("timeout", timeoutSec);
        return call("POST", "/api/remote/v1/command", body, timeoutSec).thenApply(OcRemoteClient::toResult);
    }

    /** Send a command to every connected launcher; player name → result. */
    public CompletableFuture<Map<String, Result>> broadcast(String command, JsonObject args, int timeoutSec) {
        JsonObject body = new JsonObject();
        body.addProperty("player", "*");
        body.addProperty("command", command);
        if (args != null) body.add("args", args);
        body.addProperty("timeout", timeoutSec);
        return call("POST", "/api/remote/v1/command", body, timeoutSec).thenApply(o -> {
            Map<String, Result> out = new LinkedHashMap<>();
            if (o.has("results") && o.get("results").isJsonObject()) {
                for (Map.Entry<String, JsonElement> e : o.getAsJsonObject("results").entrySet()) {
                    out.put(e.getKey(), toResult(e.getValue().getAsJsonObject()));
                }
            }
            return out;
        });
    }

    static String str(JsonObject o, String k) {
        return o.has(k) && o.get(k).isJsonPrimitive() ? o.get(k).getAsString() : "";
    }

    static JsonArray arr(JsonElement e, String k) {
        if (e != null && e.isJsonObject() && e.getAsJsonObject().has(k) && e.getAsJsonObject().get(k).isJsonArray()) {
            return e.getAsJsonObject().getAsJsonArray(k);
        }
        return new JsonArray();
    }
}
