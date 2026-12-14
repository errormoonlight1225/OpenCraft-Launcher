package dev.opencraft.remote.fabric;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.mojang.brigadier.arguments.StringArgumentType;
import com.mojang.brigadier.context.CommandContext;
import dev.opencraft.remote.OcRemote;
import net.fabricmc.api.ModInitializer;
import net.fabricmc.fabric.api.command.v2.CommandRegistrationCallback;
import net.fabricmc.fabric.api.event.lifecycle.v1.ServerLifecycleEvents;
import net.fabricmc.fabric.api.networking.v1.ServerPlayConnectionEvents;
import net.fabricmc.loader.api.FabricLoader;
import net.minecraft.commands.CommandSourceStack;
import net.minecraft.commands.Commands;
import net.minecraft.network.chat.Component;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerPlayer;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.concurrent.Executors;
import java.util.concurrent.ScheduledExecutorService;
import java.util.concurrent.TimeUnit;

/**
 * OpenCraft Remote for Fabric servers. Config: config/opencraft-remote.json.
 * Other mods use {@code dev.opencraft.remote.OcRemote.client()}.
 */
public final class OcRemoteMod implements ModInitializer {
    private static final Logger LOG = LoggerFactory.getLogger("opencraft-remote");
    private static final Gson GSON = new GsonBuilder().setPrettyPrinting().disableHtmlEscaping().create();
    private final Path file = FabricLoader.getInstance().getConfigDir().resolve("opencraft-remote.json");
    private final ScheduledExecutorService timer = Executors.newSingleThreadScheduledExecutor(r -> {
        Thread t = new Thread(r, "opencraft-remote-timer");
        t.setDaemon(true);
        return t;
    });
    private OcRemote.Settings settings = new OcRemote.Settings();
    private OcRemote remote;
    private MinecraftServer server;
    /** MOTD without the claim code */
    private String baseMotd;

    @Override
    public void onInitialize() {
        load();
        remote = new OcRemote(new OcRemote.Platform() {
            @Override
            public OcRemote.Settings settings() {
                return settings;
            }

            @Override
            public void saveSettings() {
                save();
            }

            @Override
            public void sync(Runnable r) {
                MinecraftServer s = server;
                if (s == null) return;
                if (s.isSameThread()) r.run();
                else s.execute(r);
            }

            @Override
            public void later(int seconds, Runnable r) {
                timer.schedule(() -> sync(r), seconds, TimeUnit.SECONDS);
            }

            @Override
            public void kick(String player, String reason) {
                MinecraftServer s = server;
                if (s == null) return;
                ServerPlayer p = s.getPlayerList().getPlayerByName(player);
                if (p != null) p.connection.disconnect(Component.literal(reason));
            }

            @Override
            public void notifyAdmins(String message) {
                LOG.info(message.replaceAll("§.", ""));
                MinecraftServer s = server;
                if (s == null) return;
                for (ServerPlayer p : s.getPlayerList().getPlayers()) {
                    if (s.getPlayerList().isOp(p.getGameProfile())) p.sendSystemMessage(Component.literal(message));
                }
            }

            @Override
            public void log(String message) {
                LOG.info(message);
            }

            @Override
            public void settingsChanged() {
                applyMotd();
            }
        });

        ServerLifecycleEvents.SERVER_STARTED.register(s -> {
            server = s;
            baseMotd = s.getMotd();
            applyMotd();
            if (!OcRemote.client().configured()) LOG.info("尚未配置：在 config/opencraft-remote.json 中填写 url 和 key，然后 /oc reload");
        });
        ServerLifecycleEvents.SERVER_STOPPING.register(s -> {
            if (baseMotd != null) s.setMotd(baseMotd);
            server = null;
        });

        CommandRegistrationCallback.EVENT.register((dispatcher, registry, env) -> dispatcher.register(
                Commands.literal("oc")
                        .requires(src -> src.hasPermission(3))
                        .executes(ctx -> run(ctx, ""))
                        .then(Commands.argument("args", StringArgumentType.greedyString())
                                .suggests((ctx, b) -> {
                                    String in = b.getRemaining().toLowerCase();
                                    for (String s : OcRemote.SUBCOMMANDS) if (s.startsWith(in)) b.suggest(s);
                                    return b.buildFuture();
                                })
                                .executes(ctx -> run(ctx, StringArgumentType.getString(ctx, "args"))))));

        ServerPlayConnectionEvents.JOIN.register((handler, sender, s) -> {
            ServerPlayer p = handler.getPlayer();
            String name = p.getGameProfile().getName();
            remote.onJoin(name, reason -> {
                ServerPlayer now = s.getPlayerList().getPlayerByName(name);
                if (now != null) now.connection.disconnect(Component.literal(reason));
            });
        });
    }

    private int run(CommandContext<CommandSourceStack> ctx, String args) {
        CommandSourceStack src = ctx.getSource();
        String[] parts = args.isBlank() ? new String[0] : args.trim().split("\\s+");
        // The server console shows § codes literally; players see colours.
        boolean console = src.getEntity() == null;
        remote.command(parts, line -> src.sendSystemMessage(Component.literal(console ? line.replaceAll("§.", "") : line)), this::load);
        return 1;
    }

    private void applyMotd() {
        MinecraftServer s = server;
        if (s != null && baseMotd != null) s.setMotd(remote.motd(baseMotd));
    }

    private void load() {
        try {
            if (Files.exists(file)) {
                OcRemote.Settings s = GSON.fromJson(Files.readString(file, StandardCharsets.UTF_8), OcRemote.Settings.class);
                if (s != null) settings = s;
            } else {
                save();
            }
        } catch (Exception e) {
            LOG.error("无法读取 {}：{}", file, e.toString());
        }
    }

    private void save() {
        try {
            Files.createDirectories(file.getParent());
            Files.writeString(file, GSON.toJson(settings), StandardCharsets.UTF_8);
        } catch (Exception e) {
            LOG.error("无法保存 {}：{}", file, e.toString());
        }
    }
}
