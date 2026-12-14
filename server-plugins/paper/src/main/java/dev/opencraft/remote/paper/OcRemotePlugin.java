package dev.opencraft.remote.paper;

import dev.opencraft.remote.OcRemote;
import dev.opencraft.remote.OcRemoteClient;
import org.bukkit.Bukkit;
import org.bukkit.command.Command;
import org.bukkit.command.CommandSender;
import org.bukkit.command.TabCompleter;
import org.bukkit.entity.Player;
import org.bukkit.event.EventHandler;
import org.bukkit.event.Listener;
import org.bukkit.event.player.PlayerJoinEvent;
import org.bukkit.event.server.ServerListPingEvent;
import org.bukkit.plugin.ServicePriority;
import org.bukkit.plugin.java.JavaPlugin;

import java.util.List;
import java.util.stream.Collectors;

/**
 * OpenCraft Remote for Paper / Spigot. Other plugins get the client with
 * {@code OcRemote.client()} or from the services manager:
 * {@code Bukkit.getServicesManager().load(OcRemoteClient.class)}.
 */
public final class OcRemotePlugin extends JavaPlugin implements Listener, TabCompleter {
    private final OcRemote.Settings settings = new OcRemote.Settings();
    private OcRemote remote;

    @Override
    public void onEnable() {
        saveDefaultConfig();
        load();
        remote = new OcRemote(new OcRemote.Platform() {
            @Override
            public OcRemote.Settings settings() {
                return settings;
            }

            @Override
            public void saveSettings() {
                getConfig().set("claim", settings.claim);
                saveConfig();
            }

            @Override
            public void sync(Runnable r) {
                if (Bukkit.isPrimaryThread()) r.run();
                else if (isEnabled()) Bukkit.getScheduler().runTask(OcRemotePlugin.this, r);
            }

            @Override
            public void later(int seconds, Runnable r) {
                Bukkit.getScheduler().runTaskLater(OcRemotePlugin.this, r, seconds * 20L);
            }

            @Override
            public void kick(String player, String reason) {
                Player pl = Bukkit.getPlayerExact(player);
                if (pl != null) pl.kickPlayer(reason);
            }

            @Override
            public void notifyAdmins(String message) {
                getLogger().info(message.replaceAll("§.", ""));
                for (Player pl : Bukkit.getOnlinePlayers()) if (pl.hasPermission("opencraft.remote.notify")) pl.sendMessage(message);
            }

            @Override
            public void log(String message) {
                getLogger().info(message);
            }
        });
        getServer().getPluginManager().registerEvents(this, this);
        var cmd = getCommand("oc");
        if (cmd != null) cmd.setTabCompleter(this);
        getServer().getServicesManager().register(OcRemoteClient.class, OcRemote.client(), this, ServicePriority.Normal);
        if (!OcRemote.client().configured()) {
            getLogger().info("尚未配置：在 plugins/OpenCraftRemote/config.yml 中填写 url 和 key，然后 /oc reload");
        }
    }

    private void load() {
        reloadConfig();
        var c = getConfig();
        settings.url = c.getString("url", "");
        settings.key = c.getString("key", "");
        settings.claim = c.getString("claim", "");
        settings.scanOnJoin = c.getBoolean("scan-on-join", false);
        settings.kickOnFlagged = c.getBoolean("kick-on-flagged", false);
        settings.requireRemote = c.getBoolean("require-remote", false);
        settings.joinDelay = c.getInt("join-delay", 5);
        settings.kickMessage = c.getString("kick-message", settings.kickMessage);
    }

    @Override
    public boolean onCommand(CommandSender sender, Command command, String label, String[] args) {
        remote.command(args, sender::sendMessage, this::load);
        return true;
    }

    @Override
    public List<String> onTabComplete(CommandSender sender, Command command, String alias, String[] args) {
        if (args.length == 1) {
            return OcRemote.SUBCOMMANDS.stream().filter(s -> s.startsWith(args[0].toLowerCase())).collect(Collectors.toList());
        }
        if (args.length == 2 && !args[0].equalsIgnoreCase("claim")) {
            return Bukkit.getOnlinePlayers().stream().map(Player::getName).filter(n -> n.toLowerCase().startsWith(args[1].toLowerCase())).collect(Collectors.toList());
        }
        return List.of();
    }

    @EventHandler
    @SuppressWarnings("deprecation")
    public void onPing(ServerListPingEvent e) {
        if (!settings.claim.isBlank()) e.setMotd(remote.motd(e.getMotd()));
    }

    @EventHandler
    public void onJoin(PlayerJoinEvent e) {
        Player p = e.getPlayer();
        remote.onJoin(p.getName(), reason -> {
            if (p.isOnline()) p.kickPlayer(reason);
        });
    }
}
