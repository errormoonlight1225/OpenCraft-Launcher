package opencraft.agent;

import java.io.File;
import java.io.FileOutputStream;
import java.io.PrintStream;
import java.lang.instrument.Instrumentation;
import java.nio.charset.Charset;
import java.nio.file.Files;
import java.security.SecureRandom;
import java.util.Map;
import java.util.concurrent.Callable;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.Executor;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.TimeoutException;

/**
 * OpenCraft Agent: loaded by the launcher with -javaagent, so it works on a
 * plain vanilla instance without any mod loader. It talks to the launcher
 * (and through it to MCP clients) over a token-protected localhost socket.
 */
public final class Agent {
    static final String VERSION = "1.1";
    static final Charset UTF8 = Charset.forName("UTF-8");

    static Map<String, Object> config;
    static volatile Object mc;
    static File sessionFile;
    static String token;
    static PrintStream log = System.out;

    public static void premain(String arg, Instrumentation inst) {
        start(arg, inst);
    }

    public static void agentmain(String arg, Instrumentation inst) {
        start(arg, inst);
    }

    static volatile boolean mappingsLoaded;

    @SuppressWarnings("unchecked")
    private static void start(final String arg, Instrumentation inst) {
        try {
            String text = arg == null || arg.isEmpty() ? "{}" : new String(Files.readAllBytes(new File(arg).toPath()), UTF8);
            config = (Map<String, Object>) Json.parse(text);
        } catch (Throwable t) {
            info("cannot read config " + arg + ": " + t);
            return;
        }
        if (str("hud") != null) {
            // The HUD patches Gui.render as the game loads it, so it needs the
            // class names now, before the game starts.
            try {
                loadMappings();
                Hud.install(inst, str("hud"));
            } catch (Throwable t) {
                info("in-game features off: " + t);
            }
        }
        Thread t = new Thread(new Runnable() {
            public void run() {
                boot();
            }
        }, "OpenCraft Agent");
        t.setDaemon(true);
        t.start();
    }

    static String str(String key) {
        Object v = config.get(key);
        return v == null ? null : String.valueOf(v);
    }

    static boolean flag(String key, boolean def) {
        Object v = config.get(key);
        return v instanceof Boolean ? (Boolean) v : def;
    }

    static void info(String s) {
        log.println("[OpenCraft Agent] " + s);
    }

    private static void boot() {
        try {
            if (!mappingsLoaded) loadMappings();
            // Wait for the game to construct its Minecraft instance.
            while (true) {
                Thread.sleep(500);
                try {
                    Class<?> c = R.clsOrNull("net.minecraft.client.Minecraft");
                    if (c == null) continue;
                    Object o = R.trySget("net.minecraft.client.Minecraft", "instance");
                    if (o != null && o != R.MISSING) {
                        mc = o;
                        break;
                    }
                } catch (Throwable ignored) {
                }
            }
            info("game ready");
            Game.init();
            if (flag("rpc", true)) {
                byte[] b = new byte[24];
                new SecureRandom().nextBytes(b);
                StringBuilder sb = new StringBuilder();
                for (byte x : b) sb.append(String.format("%02x", x & 0xff));
                token = sb.toString();
                RpcServer server = new RpcServer(token);
                server.start();
                writeSession(server.port());
                info("RPC listening on 127.0.0.1:" + server.port());
            }
        } catch (Throwable t) {
            info("failed to start: " + t);
            t.printStackTrace(log);
        }
    }

    private static void loadMappings() throws java.io.IOException {
        long t0 = System.currentTimeMillis();
        R.M = Mappings.load(str("mappings"));
        mappingsLoaded = true;
        info("mappings: " + (R.M.identity() ? "none (unobfuscated)" : R.M.byNamed.size() + " classes") + " in "
                + (System.currentTimeMillis() - t0) + " ms");
    }

    private static void writeSession(int port) throws Exception {
        String path = str("session");
        if (path == null) return;
        sessionFile = new File(path);
        File dir = sessionFile.getParentFile();
        if (dir != null) dir.mkdirs();
        String json = Json.write(Json.obj(
                "port", port,
                "token", token,
                "pid", pid(),
                "agent", VERSION,
                "version", str("version"),
                "instance", str("instance"),
                "gameDir", str("gameDir"),
                "started", System.currentTimeMillis()));
        File tmp = new File(path + ".tmp");
        FileOutputStream out = new FileOutputStream(tmp);
        try {
            out.write(json.getBytes(UTF8));
        } finally {
            out.close();
        }
        tmp.setReadable(false, false);
        tmp.setReadable(true, true);
        tmp.setWritable(false, false);
        tmp.setWritable(true, true);
        if (!tmp.renameTo(sessionFile)) {
            sessionFile.delete();
            tmp.renameTo(sessionFile);
        }
        Runtime.getRuntime().addShutdownHook(new Thread(new Runnable() {
            public void run() {
                sessionFile.delete();
            }
        }));
    }

    static long pid() {
        String n = java.lang.management.ManagementFactory.getRuntimeMXBean().getName();
        int at = n.indexOf('@');
        try {
            return Long.parseLong(at > 0 ? n.substring(0, at) : n);
        } catch (NumberFormatException e) {
            return -1;
        }
    }

    /** Run on the game's main (render) thread and wait for the result. */
    static <T> T onMain(final Callable<T> task, long timeoutMs) throws Exception {
        final Object[] result = new Object[1];
        final Throwable[] error = new Throwable[1];
        final CountDownLatch done = new CountDownLatch(1);
        ((Executor) mc).execute(new Runnable() {
            public void run() {
                try {
                    result[0] = task.call();
                } catch (Throwable t) {
                    error[0] = t;
                } finally {
                    done.countDown();
                }
            }
        });
        if (!done.await(timeoutMs, TimeUnit.MILLISECONDS)) throw new TimeoutException("the game is busy (loading a world or a screen?) and did not respond in " + timeoutMs / 1000 + " s; try again shortly");
        if (error[0] instanceof Exception) throw (Exception) error[0];
        if (error[0] != null) throw new RuntimeException(error[0]);
        @SuppressWarnings("unchecked")
        T r = (T) result[0];
        return r;
    }

    static void later(Runnable r) {
        ((Executor) mc).execute(r);
    }
}
