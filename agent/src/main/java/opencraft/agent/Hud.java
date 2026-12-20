package opencraft.agent;

import java.io.File;
import java.lang.instrument.ClassFileTransformer;
import java.lang.instrument.Instrumentation;
import java.lang.reflect.Method;
import java.nio.file.Files;
import java.security.ProtectionDomain;
import java.text.SimpleDateFormat;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Date;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.function.BiConsumer;

/**
 * In-game features in the style of PvP clients: HUD modules (FPS, CPS,
 * keystrokes, coordinates, armor, effects, ...) and small tools (zoom,
 * fullbright, toggle sprint / sneak), in English and Chinese.
 *
 * Gui.render is patched (see {@link Patch}) to call {@link #frame} once per
 * frame; everything below runs on the render thread from there and draws
 * through whatever the version offers: Font + GuiComponent (1.14–1.15),
 * the same with a PoseStack (1.16–1.19), or GuiGraphics (1.20+).
 */
final class Hud {
    private Hud() {}

    static final String KEY = "opencraft.hud";

    // ------------------------------------------------------------------ config

    static final String[] MODULES = {"fps", "cps", "ping", "keystrokes", "coords", "toggles", "clock", "server", "speed", "day", "memory",
            "reach", "combo", "saturation", "items", "packs", "waypoints", "effects", "armor", "target", "compass", "death", "health", "session", "block", "durability", "crosshair"};

    static final class Mod {
        final String id;
        final boolean on;
        final String pos;

        Mod(String id, boolean on, String pos) {
            this.id = id;
            this.on = on;
            this.pos = pos;
        }
    }

    static final class Cfg {
        boolean enabled = true;
        String lang = "auto";
        int color = 0xFFFFFF;
        boolean background = true;
        boolean fullbright = false;
        boolean toggleSprint = false;
        boolean toggleSneak = false;
        int zoomFactor = 4;
        int keyZoom = 67;        // C
        int keyHud = 344;        // right shift
        int keyFullbright = 71;  // G
        int keyFreelook = 342;   // left alt
        int keyWaypoint = 66;    // B
        boolean freelook = true;
        boolean zoomScroll = true;
        String time = "off";     // off | day | noon | sunset | night | midnight
        String weather = "off";  // off | clear | rain | thunder
        boolean trackSurvival;
        List<Mod> mods = new ArrayList<Mod>();

        Cfg() {
            for (String id : MODULES) {
                boolean on = "fps".equals(id) || "cps".equals(id) || "keystrokes".equals(id) || "coords".equals(id)
                        || "toggles".equals(id) || "effects".equals(id) || "armor".equals(id) || "waypoints".equals(id);
                String pos = "effects".equals(id) ? "ml" : "armor".equals(id) || "target".equals(id) ? "mr" : "compass".equals(id) ? "tc" : "tl";
                mods.add(new Mod(id, on, pos));
            }
        }
    }

    static volatile Cfg cfg = new Cfg();
    private static String cfgPath;
    private static long cfgStamp = -1;

    @SuppressWarnings("unchecked")
    static void reload() {
        if (cfgPath == null) return;
        File f = new File(cfgPath);
        long stamp = f.isFile() ? f.lastModified() ^ f.length() : 0;
        if (stamp == cfgStamp) return;
        if (stamp == 0) return;
        Cfg c = new Cfg();
        try {
            Map<String, Object> m = (Map<String, Object>) Json.parse(new String(Files.readAllBytes(f.toPath()), Agent.UTF8));
            c.enabled = bool(m, "enabled", c.enabled);
            c.lang = m.get("lang") instanceof String ? (String) m.get("lang") : c.lang;
            c.color = num(m, "color", c.color) & 0xFFFFFF;
            c.background = bool(m, "background", c.background);
            c.fullbright = bool(m, "fullbright", c.fullbright);
            c.toggleSprint = bool(m, "toggleSprint", c.toggleSprint);
            c.toggleSneak = bool(m, "toggleSneak", c.toggleSneak);
            c.zoomFactor = Math.max(2, Math.min(10, num(m, "zoomFactor", c.zoomFactor)));
            c.keyZoom = num(m, "keyZoom", c.keyZoom);
            c.keyHud = num(m, "keyHud", c.keyHud);
            c.keyFullbright = num(m, "keyFullbright", c.keyFullbright);
            c.keyFreelook = num(m, "keyFreelook", c.keyFreelook);
            c.keyWaypoint = num(m, "keyWaypoint", c.keyWaypoint);
            c.freelook = bool(m, "freelook", c.freelook);
            c.zoomScroll = bool(m, "zoomScroll", c.zoomScroll);
            if (m.get("time") instanceof String) c.time = (String) m.get("time");
            if (m.get("weather") instanceof String) c.weather = (String) m.get("weather");
            Object mods = m.get("modules");
            if (mods instanceof List) {
                List<Mod> l = new ArrayList<Mod>();
                for (Object o : (List<Object>) mods) {
                    if (!(o instanceof Map)) continue;
                    Map<String, Object> e = (Map<String, Object>) o;
                    if (!(e.get("id") instanceof String)) continue;
                    l.add(new Mod((String) e.get("id"), bool(e, "on", true), e.get("pos") instanceof String ? (String) e.get("pos") : "tl"));
                }
                c.mods = l;
            }
        } catch (Throwable t) {
            Agent.info("HUD config " + cfgPath + ": " + t);
            return;
        }
        for (Mod m : c.mods) {
            if (m.on && ("death".equals(m.id) || "session".equals(m.id) || "health".equals(m.id))) {
                c.trackSurvival = true;
                break;
            }
        }
        cfgStamp = stamp;
        Cfg old = cfg;
        cfg = c;
        if (old.fullbright != c.fullbright) fullbrightOn = c.fullbright;
    }

    private static boolean bool(Map<String, Object> m, String k, boolean def) {
        Object v = m.get(k);
        return v instanceof Boolean ? (Boolean) v : def;
    }

    private static int num(Map<String, Object> m, String k, int def) {
        Object v = m.get(k);
        return v instanceof Number ? ((Number) v).intValue() : def;
    }

    // ----------------------------------------------------------------- install

    /** Patch Gui.render before the game loads it. Needs the mappings already loaded. */
    static void install(Instrumentation inst, String path) {
        cfgPath = path;
        reload();
        fullbrightOn = cfg.fullbright;
        if (!hook(inst, "net.minecraft.client.gui.Gui", "render", KEY, new BiConsumer<Object, Object>() {
            public void accept(Object g, Object arg) {
                frame(arg);
            }
        })) return;
        // Before the world is drawn: freelook camera, client-side time and weather.
        hook(inst, "net.minecraft.client.renderer.GameRenderer", "renderLevel", KEY + ".world", new BiConsumer<Object, Object>() {
            public void accept(Object g, Object arg) {
                Extras.beforeWorld();
            }
        });
        Extras.init(new File(path).getParentFile());
        Thread w = new Thread(new Runnable() {
            public void run() {
                while (true) {
                    try {
                        Thread.sleep(1000);
                        reload();
                        Extras.reload();
                    } catch (InterruptedException e) {
                        return;
                    } catch (Throwable ignored) {
                    }
                }
            }
        }, "OpenCraft HUD config");
        w.setDaemon(true);
        w.start();
    }

    /** Calls `hook` at the start of every method `method` of class `named` once the game loads it. */
    private static boolean hook(Instrumentation inst, String named, String method, final String key, final BiConsumer<Object, Object> hook) {
        final String internal = R.M.cls(named).replace('.', '/');
        final List<Patch.Target> targets = new ArrayList<Patch.Target>();
        if (R.M.identity()) {
            targets.add(new Patch.Target(method, null));
        } else {
            Mappings.Cls c = R.M.byNamed.get(named);
            List<Mappings.Method> ms = c == null ? null : c.methods.get(method);
            if (ms == null) {
                Agent.info("HUD: " + named + "." + method + " is not in the mappings");
                return false;
            }
            for (Mappings.Method m : ms) {
                StringBuilder d = new StringBuilder("(");
                for (String p : m.params) d.append(desc(p));
                targets.add(new Patch.Target(m.obf, d.append(')').toString()));
            }
        }
        System.getProperties().put(key, hook);
        inst.addTransformer(new ClassFileTransformer() {
            public byte[] transform(ClassLoader loader, String name, Class<?> redefining, ProtectionDomain pd, byte[] bytes) {
                if (!internal.equals(name)) return null;
                try {
                    byte[] out = Patch.inject(bytes, key, targets);
                    Agent.info(out == null ? "HUD: no " + method + " method matched in " + name : "HUD: hooked " + name + "." + method);
                    return out;
                } catch (Throwable t) {
                    Agent.info("HUD: cannot patch " + name + ": " + t);
                    return null;
                }
            }
        });
        return true;
    }

    private static String desc(String t) {
        if (t.endsWith("[]")) return "[" + desc(t.substring(0, t.length() - 2));
        if ("int".equals(t)) return "I";
        if ("long".equals(t)) return "J";
        if ("boolean".equals(t)) return "Z";
        if ("float".equals(t)) return "F";
        if ("double".equals(t)) return "D";
        if ("byte".equals(t)) return "B";
        if ("short".equals(t)) return "S";
        if ("char".equals(t)) return "C";
        return "L" + R.M.cls(t).replace('.', '/') + ";";
    }

    // ---------------------------------------------------------------- language

    private static boolean zh;
    private static long langChecked;

    /** English or Chinese, by the HUD setting or (auto) the game's language. */
    static String t(String en, String cn) {
        return zh ? cn : en;
    }

    static void updateLang(Object opts) {
        long now = System.currentTimeMillis();
        if (now - langChecked < 1000) return;
        langChecked = now;
        String l = cfg.lang;
        if ("zh".equals(l)) zh = true;
        else if ("en".equals(l)) zh = false;
        else {
            Object code = opts == null ? null : R.tryGet(opts, "languageCode");
            zh = code instanceof String && ((String) code).toLowerCase().startsWith("zh");
        }
    }

    // ------------------------------------------------------------------- frame

    private static boolean busy;
    private static int errors;

    static void frame(Object arg) {
        if (busy) return;
        busy = true;
        try {
            Object mc = Agent.mc;
            if (mc == null) {
                Object o = R.trySget("net.minecraft.client.Minecraft", "instance");
                if (o == null || o == R.MISSING) return;
                mc = o;
            }
            render(mc, arg);
        } catch (Throwable t) {
            if (errors++ < 5) {
                Agent.info("HUD: " + t);
                t.printStackTrace(Agent.log);
            }
        } finally {
            busy = false;
        }
    }

    private static boolean visible = true;
    private static volatile boolean fullbrightOn;
    private static Survival survival;
    private static boolean sprintToggled, sneakToggled;
    private static int frames, fps;
    private static long fpsAt;

    private static void render(Object mc, Object arg) {
        Cfg c = cfg;
        long now = System.currentTimeMillis();
        frames++;
        if (now - fpsAt >= 1000) {
            fps = (int) (frames * 1000L / Math.max(1, now - fpsAt));
            frames = 0;
            fpsAt = now;
        }
        Object opts = R.get(mc, "options");
        updateLang(opts);
        Object screen = R.get(mc, "screen");
        Object player = R.get(mc, "player");
        Extras.afterWorld(player);
        input(mc, opts, screen, player, c, now);
        Extras.input(mc, opts, screen, player, c, now, c.enabled && screen == null && player != null);
        // Keep tracking during F1, F3 and manual hide, even behind the death screen.
        if (!c.trackSurvival || !c.enabled || player == null) survival = null;
        else {
            if (survival == null) survival = new Survival();
            try {
                survival.sample(mc, player, screen, now);
            } catch (Throwable t) {
                if (errors++ < 5) Agent.info("HUD survival: " + t);
            }
        }
        if (!c.enabled || !visible || player == null) return;
        if (R.b(R.tryGet(opts, "hideGui")) || debugShown(mc, opts)) return;
        if (!Draw.begin(mc, arg)) return;
        layout(mc, player, c, now);
    }

    private static int debugPath; // 0 unknown, 1 options.renderDebug, 2 getDebugOverlay().showDebugScreen(), 3 none

    private static boolean debugShown(Object mc, Object opts) {
        if (debugPath == 0 || debugPath == 1) {
            Object v = R.tryGet(opts, "renderDebug");
            if (v instanceof Boolean) { debugPath = 1; return (Boolean) v; }
        }
        if (debugPath == 0 || debugPath == 2) {
            Object o = R.tryCall(mc, "getDebugOverlay");
            if (o != R.MISSING && o != null) {
                Object s = R.tryCall(o, "showDebugScreen");
                if (s instanceof Boolean) { debugPath = 2; return (Boolean) s; }
            }
        }
        debugPath = 3;
        return false;
    }

    // ------------------------------------------------------------------- input

    private static Object windowObj;
    private static long handle;
    private static final Map<Integer, Boolean> prevKeys = new HashMap<Integer, Boolean>();
    private static final ArrayDeque<Long> leftClicks = new ArrayDeque<Long>(), rightClicks = new ArrayDeque<Long>();
    private static boolean prevLeft, prevRight;
    private static Object savedFov, savedGamma;
    private static Boolean savedSmooth;
    private static Method glfwKey, glfwMouse;

    static boolean glfw(boolean mouse, int code) {
        try {
            if (handle == 0 || code < 0) return false;
            if (glfwKey == null) {
                Class<?> g = Class.forName("org.lwjgl.glfw.GLFW", false, R.L);
                glfwKey = g.getMethod("glfwGetKey", long.class, int.class);
                glfwMouse = g.getMethod("glfwGetMouseButton", long.class, int.class);
            }
            Object r = (mouse ? glfwMouse : glfwKey).invoke(null, handle, code);
            return r instanceof Integer && (Integer) r == 1;
        } catch (Throwable t) {
            return false;
        }
    }

    /** Pressed this frame (and not the last one). */
    static boolean pressed(int code) {
        boolean down = glfw(false, code);
        Boolean before = prevKeys.put(code, down);
        return down && (before == null || !before);
    }

    private static final Map<Object, Integer> prevClicks = new HashMap<Object, Integer>();

    /** The key binding was pressed since the last frame. The game counts every
     *  press in clickCount (and never consumes it for sprint or sneak), so even
     *  a tap shorter than a frame is seen. */
    private static boolean bindingPressed(Object km) {
        Object n = R.tryGet(km, "clickCount");
        if (!(n instanceof Integer)) return false;
        Integer before = prevClicks.put(km, (Integer) n);
        return before != null && (Integer) n > before;
    }

    private static void input(Object mc, Object opts, Object screen, Object player, Cfg c, long now) {
        Object win = Game.window();
        if (win != windowObj) {
            windowObj = win;
            Object h = R.tryCall(win, "getWindow");
            if (!(h instanceof Long)) h = R.tryCall(win, "handle");
            handle = h instanceof Long ? (Long) h : 0;
        }
        boolean free = screen == null && player != null;

        // clicks per second
        boolean l = free && glfw(true, 0), r = free && glfw(true, 1);
        if (l && !prevLeft) Extras.leftClick(mc, player, now);
        if (l && !prevLeft) leftClicks.add(now);
        if (r && !prevRight) rightClicks.add(now);
        prevLeft = l;
        prevRight = r;
        while (!leftClicks.isEmpty() && now - leftClicks.peekFirst() > 1000) leftClicks.pollFirst();
        while (!rightClicks.isEmpty() && now - rightClicks.peekFirst() > 1000) rightClicks.pollFirst();

        // hotkeys (not while typing in chat or a menu is open)
        boolean hud = pressed(c.keyHud), fb = pressed(c.keyFullbright);
        if (free && hud && c.enabled) {
            visible = !visible;
            actionbar(player, visible ? t("HUD shown", "HUD 已显示") : t("HUD hidden", "HUD 已隐藏"));
        }
        if (free && fb && c.enabled) {
            fullbrightOn = !fullbrightOn;
            actionbar(player, t("Fullbright: ", "夜视（高亮度）：") + onOff(fullbrightOn));
        }

        // toggle sprint / sneak: the vanilla key flips the state
        Object sprint = Game.keyMapping(opts, "keySprint");
        Object sneak = Game.keyMapping(opts, "keyShift");
        if (sprint != null) {
            boolean p = bindingPressed(sprint);
            if (c.enabled && c.toggleSprint && free && p) sprintToggled = !sprintToggled;
            if (!c.toggleSprint || !c.enabled) sprintToggled = false;
            if (sprintToggled && free) R.set(sprint, "isDown", true);
        }
        if (sneak != null) {
            boolean p = bindingPressed(sneak);
            if (c.enabled && c.toggleSneak && free && p) sneakToggled = !sneakToggled;
            if (!c.toggleSneak || !c.enabled) sneakToggled = false;
            if (sneakToggled && free) R.set(sneak, "isDown", true);
        }

        // zoom while the key is held
        boolean zoom = c.enabled && free && glfw(false, c.keyZoom);
        zoom(opts, zoom, c.zoomFactor, player, c.zoomScroll);
        // fullbright; restored whenever a menu is open so the real value is what gets saved
        gamma(opts, c.enabled && fullbrightOn && screen == null);
    }

    static String onOff(boolean on) {
        return on ? t("ON", "开") : t("OFF", "关");
    }

    static void actionbar(Object player, String s) {
        try {
            if (player != null) R.call(player, "displayClientMessage", Game.component(s), true);
        } catch (Throwable ignored) {
        }
    }

    /** OptionInstance (1.19+) or the plain field (older). */
    private static Object optGet(Object opts, String name) {
        Object o = R.tryCall(opts, name);
        if (o != R.MISSING && o != null && !(o instanceof Number)) return R.get(o, "value");
        return R.get(opts, name);
    }

    private static void optSet(Object opts, String name, Object v) {
        Object o = R.tryCall(opts, name);
        if (o != R.MISSING && o != null && !(o instanceof Number)) R.set(o, "value", v);
        else R.set(opts, name, v);
    }

    private static double zoomLevel;
    private static int zoomSlot = -1;

    private static void zoom(Object opts, boolean on, int factor, Object player, boolean scroll) {
        if (on && savedFov == null) {
            savedFov = optGet(opts, "fov");
            Object sm = R.tryGet(opts, "smoothCamera");
            savedSmooth = sm instanceof Boolean ? (Boolean) sm : null;
            if (savedSmooth != null) R.set(opts, "smoothCamera", true);
            zoomLevel = factor;
            zoomSlot = player == null ? -1 : Game.selectedSlot(Game.inventoryOf(player));
        } else if (!on && savedFov != null) {
            optSet(opts, "fov", savedFov);
            if (savedSmooth != null) R.set(opts, "smoothCamera", savedSmooth);
            savedFov = null;
            savedSmooth = null;
            zoomSlot = -1;
            return;
        }
        if (!on) return;
        // The mouse wheel changes the zoom instead of the hotbar slot.
        if (scroll && player != null && zoomSlot >= 0) {
            Object inv = Game.inventoryOf(player);
            int now = Game.selectedSlot(inv);
            if (now != zoomSlot) {
                int d = now - zoomSlot;
                if (d > 4) d -= 9;
                if (d < -4) d += 9;
                zoomLevel = Math.max(1.5, Math.min(50, zoomLevel * Math.pow(1.25, -d)));
                if (R.tryCall(inv, "setSelectedSlot", zoomSlot) == R.MISSING) R.set(inv, "selected", zoomSlot);
                Object gui = Agent.mc == null ? null : R.tryGet(Agent.mc, "gui");
                if (gui != null && gui != R.MISSING) R.set(gui, "toolHighlightTimer", 0); // no item name popup
            }
        }
        double f = ((Number) savedFov).doubleValue() / zoomLevel;
        optSet(opts, "fov", savedFov instanceof Integer ? (Object) Math.max(1, (int) Math.round(f)) : (Object) f);
    }

    private static void gamma(Object opts, boolean on) {
        if (on && savedGamma == null) {
            savedGamma = optGet(opts, "gamma");
            optSet(opts, "gamma", 15.0);
        } else if (!on && savedGamma != null) {
            optSet(opts, "gamma", savedGamma);
            savedGamma = null;
        }
    }

    // ------------------------------------------------------------------ layout

    static final int PAD = 3, GAP = 2, MARGIN = 4, LINE = 10;

    /** One box on screen. */
    abstract static class Block {
        int w, h;

        abstract void draw(int x, int y, boolean right);
    }

    static final class Line {
        final String text;
        final int color;
        final Object item;

        Line(String text, int color, Object item) {
            this.text = text;
            this.color = color;
            this.item = item;
        }
    }

    static class Text extends Block {
        final List<Line> lines;
        final boolean icons;

        Text(List<Line> lines) {
            this.lines = lines;
            boolean ic = false;
            for (Line l : lines) if (l.item != null) ic = true;
            this.icons = ic && Draw.canItems();
            int mw = 0;
            for (Line l : lines) mw = Math.max(mw, Draw.width(l.text) + (icons ? 18 : 0));
            w = mw + PAD * 2;
            h = lines.size() * lineH() - (lineH() - 9) + PAD * 2;
        }

        int lineH() {
            return icons ? 17 : LINE;
        }

        void draw(int x, int y, boolean right) {
            if (cfg.background) {
                // Soft dark tile with one-pixel stepped corners.
                Draw.fill(x, y + 1, x + w, y + h - 1, 0x9C0B1322);
                Draw.fill(x + 1, y, x + w - 1, y + 1, 0x9C0B1322);
                Draw.fill(x + 1, y + h - 1, x + w - 1, y + h, 0x9C0B1322);
            }
            int yy = y + PAD;
            for (Line l : lines) {
                int tw = Draw.width(l.text) + (icons ? 18 : 0);
                int xx = right ? x + w - PAD - tw : x + PAD;
                if (icons) {
                    if (l.item != null) Draw.item(l.item, xx, yy);
                    Draw.text(l.text, xx + 18, yy + 4, l.color);
                } else {
                    Draw.text(l.text, xx, yy, l.color);
                }
                yy += lineH();
            }
        }
    }

    private static void layout(Object mc, Object player, Cfg c, long now) {
        Map<String, List<Block>> at = new HashMap<String, List<Block>>();
        int white = 0xFF000000 | c.color;
        for (Mod m : c.mods) {
            if (!m.on) continue;
            Block b;
            try {
                b = build(m.id, mc, player, white, now);
            } catch (Throwable t) {
                if (errors++ < 5) Agent.info("HUD module " + m.id + ": " + t);
                b = null;
            }
            if (b == null) continue;
            List<Block> l = at.get(m.pos);
            if (l == null) at.put(m.pos, l = new ArrayList<Block>());
            l.add(b);
        }
        int W = Draw.screenW(), H = Draw.screenH();
        List<Block> centre = at.get("tc");
        if (centre != null) {
            int y = MARGIN;
            for (Block b : centre) {
                b.draw((W - b.w) / 2, y, false);
                y += b.h + GAP;
            }
        }
        for (char side : new char[] {'l', 'r'}) {
            boolean right = side == 'r';
            List<Block> top = at.get("t" + side), mid = at.get("m" + side), bottom = at.get("b" + side);
            int topEnd = MARGIN - GAP;
            if (top != null) topEnd = stack(top, MARGIN, 0, W, right);
            int bottomStart = H - MARGIN + GAP;
            if (bottom != null) {
                bottomStart = H - MARGIN - height(bottom);
                stack(bottom, bottomStart, 0, W, right);
            }
            if (mid != null) {
                int total = height(mid);
                int y = (H - total) / 2, dx = 0;
                if (y < topEnd + GAP * 3 || y + total > bottomStart - GAP) {
                    // below the top column if it fits there, else beside it
                    if (topEnd + GAP * 3 + total <= bottomStart - GAP) y = topEnd + GAP * 3;
                    else dx = Math.max(width(top), width(bottom)) + GAP * 2;
                }
                stack(mid, y, dx, W, right);
            }
        }
    }

    private static int width(List<Block> l) {
        int w = 0;
        if (l != null) for (Block b : l) w = Math.max(w, b.w);
        return w;
    }

    private static int height(List<Block> l) {
        int total = -GAP;
        for (Block b : l) total += b.h + GAP;
        return total;
    }

    /** Draws the blocks downwards from y; returns where the last one ends. */
    private static int stack(List<Block> l, int y, int dx, int W, boolean right) {
        for (Block b : l) {
            int x = right ? W - MARGIN - dx - b.w : MARGIN + dx;
            b.draw(x, y, right);
            y += b.h + GAP;
        }
        return y - GAP;
    }

    static Block one(String s, int color) {
        List<Line> l = new ArrayList<Line>(1);
        l.add(new Line(s, color, null));
        return new Text(l);
    }

    private static double[] lastPos;
    private static long lastPosAt;
    private static double speed;

    private static Block build(String id, Object mc, Object player, int color, long now) {
        if ("fps".equals(id)) return one(t("FPS: ", "帧率：") + fps, color);
        if ("cps".equals(id)) return one(t("CPS: ", "CPS：") + leftClicks.size() + " | " + rightClicks.size(), color);
        if ("keystrokes".equals(id)) return new Keys(mc, color);
        if ("coords".equals(id)) return coords(mc, player, color);
        if ("toggles".equals(id)) {
            List<Line> l = new ArrayList<Line>();
            if (sprintToggled) l.add(new Line(t("[Sprinting (Toggled)]", "[疾跑（切换）]"), color, null));
            if (sneakToggled) l.add(new Line(t("[Sneaking (Toggled)]", "[潜行（切换）]"), color, null));
            if (savedFov != null) l.add(new Line(t("[Zoom]", "[缩放]"), color, null));
            if (fullbrightOn && cfg.enabled) l.add(new Line(t("[Fullbright]", "[夜视]"), color, null));
            return l.isEmpty() ? null : new Text(l);
        }
        if ("clock".equals(id)) return one(new SimpleDateFormat("HH:mm").format(new Date(now)), color);
        if ("ping".equals(id)) {
            Integer ping = ping(mc, player);
            if (ping == null) return null;
            int col = ping < 80 ? 0xFF55FF55 : ping < 200 ? 0xFFFFFF55 : 0xFFFF5555;
            return one(t("Ping: ", "延迟：") + ping + " ms", ping == 0 ? color : col);
        }
        if ("server".equals(id)) {
            Object sd = R.tryCall(mc, "getCurrentServer");
            Object ip = sd != R.MISSING && sd != null ? R.tryGet(sd, "ip") : null;
            return one(ip instanceof String ? t("Server: ", "服务器：") + ip : t("Singleplayer", "单人游戏"), color);
        }
        if ("speed".equals(id)) {
            double[] p = Game.pos(player);
            if (lastPos == null || now - lastPosAt > 2000) {
                lastPos = p;
                lastPosAt = now;
            } else if (now - lastPosAt >= 250) {
                double d = Math.sqrt(Game.sq(p[0] - lastPos[0]) + Game.sq(p[2] - lastPos[2]));
                speed = speed * 0.5 + d * 1000.0 / (now - lastPosAt) * 0.5;
                lastPos = p;
                lastPosAt = now;
            }
            return one(t("Speed: ", "速度：") + String.format("%.2f", speed) + t(" m/s", " 格/秒"), color);
        }
        if ("day".equals(id)) {
            Object level = R.get(mc, "level");
            Object dt = level == null ? R.MISSING : R.tryCall(level, "getDayTime");
            if (!(dt instanceof Number)) return null;
            long day = ((Number) dt).longValue() / 24000L;
            return one(t("Day ", "第 ") + day + t("", " 天"), color);
        }
        if ("memory".equals(id)) {
            Runtime rt = Runtime.getRuntime();
            long used = (rt.totalMemory() - rt.freeMemory()) >> 20, max = rt.maxMemory() >> 20;
            return one(t("Memory: ", "内存：") + (used * 100 / Math.max(1, max)) + "% (" + used + "/" + max + " MB)", color);
        }
        if ("effects".equals(id)) return effects(player, color);
        if ("armor".equals(id)) return armor(player, color);
        if ("death".equals(id) || "session".equals(id) || "health".equals(id))
            return survival == null ? null : survival.build(id, mc, player, color, now);
        if ("block".equals(id)) {
            Object hit = R.get(mc, "hitResult");
            if (hit == null || !"BLOCK".equals(R.enumName(R.call(hit, "getType")))) return null;
            Object pos = R.call(hit, "getBlockPos");
            Object state = R.call(R.get(mc, "level"), "getBlockState", pos);
            Object name = R.tryCall(R.call(state, "getBlock"), "getName");
            String label = name == null || name == R.MISSING ? String.valueOf(Game.blockJson(state).get("id")) : Game.str(name);
            return one(t("Block: ", "方块：") + label + "  " + R.call(pos, "getX") + " / "
                    + R.call(pos, "getY") + " / " + R.call(pos, "getZ"), color);
        }
        if ("durability".equals(id)) {
            Object st = R.call(player, "getMainHandItem");
            if (st == null || !R.b(R.call(st, "isDamageableItem"))) return null;
            int max = R.i(R.call(st, "getMaxDamage")), left = max - R.i(R.call(st, "getDamageValue"));
            return left > Math.max(1, max / 10) ? null : one(t("Low durability: ", "耐久不足：")
                    + Game.str(R.call(st, "getHoverName")) + "  " + left + "/" + max, 0xFFFF6868);
        }
        if ("crosshair".equals(id)) {
            int x = Draw.screenW() / 2, y = Draw.screenH() / 2;
            // Bracket the vanilla reticle without obscuring its attack indicator.
            for (int d : new int[] {-1, 1}) {
                int xx = x + d * 10;
                Draw.fill(xx - 1, y - 4, xx + 2, y + 5, 0x99000000);
                Draw.fill(xx, y - 3, xx + 1, y + 4, color);
            }
            return null;
        }
        return Extras.build(id, mc, player, color, now);
    }

    private static Block coords(Object mc, Object player, int color) {
        double[] p = Game.pos(player);
        List<Line> l = new ArrayList<Line>(3);
        l.add(new Line("XYZ: " + (int) Math.floor(p[0]) + " / " + (int) Math.floor(p[1]) + " / " + (int) Math.floor(p[2]), color, null));
        float yaw = R.f(R.get(player, "yRot"));
        float y = ((yaw % 360) + 360) % 360;
        int i = (int) Math.floor((y + 45) / 90) % 4;
        String[] en = {"South (+Z)", "West (-X)", "North (-Z)", "East (+X)"};
        String[] cn = {"南 (+Z)", "西 (-X)", "北 (-Z)", "东 (+X)"};
        l.add(new Line(t("Facing: ", "朝向：") + (zh ? cn[i] : en[i]), color, null));
        Object level = R.get(mc, "level");
        String dim = level == null ? "" : Game.dimension(level);
        if (dim.endsWith("overworld")) {
            l.add(new Line(t("Nether: ", "下界：") + (int) Math.floor(p[0] / 8) + " / " + (int) Math.floor(p[2] / 8), 0xFFAAAAAA, null));
        } else if (dim.endsWith("the_nether")) {
            l.add(new Line(t("Overworld: ", "主世界：") + (int) Math.floor(p[0] * 8) + " / " + (int) Math.floor(p[2] * 8), 0xFFAAAAAA, null));
        }
        return new Text(l);
    }

    private static Integer ping(Object mc, Object player) {
        Object conn = R.tryCall(mc, "getConnection");
        if (conn == R.MISSING || conn == null) return null;
        Object uuid = R.call(player, "getUUID");
        Object info = R.tryCall(conn, "getPlayerInfo", uuid);
        if (info == R.MISSING || info == null) return null;
        Object lat = R.tryCall(info, "getLatency");
        return lat instanceof Integer ? (Integer) lat : null;
    }

    private static final String[] ROMAN = {"", " II", " III", " IV", " V", " VI", " VII", " VIII", " IX", " X"};

    private static Block effects(Object player, int color) {
        Object all = R.tryCall(player, "getActiveEffects");
        if (!(all instanceof Collection) || ((Collection<?>) all).isEmpty()) return null;
        List<Line> l = new ArrayList<Line>();
        for (Object inst : (Collection<?>) all) {
            Object eff = R.call(inst, "getEffect");
            if (R.isA(eff, "net.minecraft.core.Holder")) eff = R.call(eff, "value");
            String name = Game.str(R.call(eff, "getDisplayName"));
            int amp = R.i(R.call(inst, "getAmplifier"));
            int dur = R.i(R.call(inst, "getDuration"));
            Object inf = R.tryCall(inst, "isInfiniteDuration");
            String time;
            if (dur < 0 || Boolean.TRUE.equals(inf)) time = "∞";
            else if (dur >= 72000) time = "**:**";
            else {
                int s = dur / 20;
                time = (s / 60) + ":" + String.format("%02d", s % 60);
            }
            String lvl = amp > 0 && amp < ROMAN.length ? ROMAN[amp] : amp > 0 ? " " + (amp + 1) : "";
            int col = dur >= 0 && dur < 200 ? 0xFFFF5555 : color;
            l.add(new Line(name + lvl + "  " + time, col, null));
        }
        return new Text(l);
    }

    private static final String[] SLOTS = {"HEAD", "CHEST", "LEGS", "FEET", "MAINHAND"};

    private static Block armor(Object player, int color) {
        List<Line> l = new ArrayList<Line>();
        for (String s : SLOTS) {
            Object slot = R.trySget("net.minecraft.world.entity.EquipmentSlot", s);
            if (slot == R.MISSING || slot == null) continue;
            Object st = R.call(player, "getItemBySlot", slot);
            if (st == null || R.b(R.call(st, "isEmpty"))) continue;
            String text;
            int col = color;
            if (R.b(R.call(st, "isDamageableItem"))) {
                int max = R.i(R.call(st, "getMaxDamage"));
                int left = max - R.i(R.call(st, "getDamageValue"));
                text = left + "/" + max;
                double f = max > 0 ? (double) left / max : 1;
                col = f > 0.5 ? 0xFF55FF55 : f > 0.25 ? 0xFFFFFF55 : 0xFFFF5555;
            } else {
                int n = R.i(R.call(st, "getCount"));
                text = n > 1 ? "x" + n : "";
            }
            if (!Draw.canItems()) {
                String name = Game.str(R.call(st, "getHoverName"));
                text = text.isEmpty() ? name : name + "  " + text;
            }
            l.add(new Line(text, col, st));
        }
        return l.isEmpty() ? null : new Text(l);
    }

    /** WASD, mouse buttons with clicks per second, and the space bar. */
    static final class Keys extends Block {
        static final int K = 20;
        final Object opts;
        final int color;

        Keys(Object mc, int color) {
            this.opts = R.get(mc, "options");
            this.color = color;
            w = K * 3 + GAP * 2;
            h = K * 2 + 22 + 10 + GAP * 3;
        }

        void key(String field, String fallback, int x, int y, int kw, int kh, String extra) {
            Object km = Game.keyMapping(opts, field);
            boolean down = false;
            String label = fallback;
            if (km != null) {
                Object d = R.tryCall(km, "isDown");
                down = Boolean.TRUE.equals(d);
                if (fallback.length() == 1) {
                    String n = label(km);
                    if (n != null && !n.isEmpty() && n.length() <= 3) label = n.toUpperCase();
                }
            }
            Draw.fill(x, y, x + kw, y + kh, down ? 0xB0FFFFFF : 0x70000000);
            int tc = down ? 0xFF000000 : color;
            if (extra == null) {
                Draw.text(label, x + (kw - Draw.width(label)) / 2 + 1, y + (kh - 8) / 2, tc);
            } else {
                Draw.text(label, x + (kw - Draw.width(label)) / 2 + 1, y + 2, tc);
                Draw.text(extra, x + (kw - Draw.width(extra)) / 2 + 1, y + 12, tc);
            }
        }

        void draw(int x, int y, boolean right) {
            key("keyUp", "W", x + K + GAP, y, K, K, null);
            int y2 = y + K + GAP;
            key("keyLeft", "A", x, y2, K, K, null);
            key("keyDown", "S", x + K + GAP, y2, K, K, null);
            key("keyRight", "D", x + (K + GAP) * 2, y2, K, K, null);
            int y3 = y2 + K + GAP;
            int half = (w - GAP) / 2;
            key("keyAttack", "LMB", x, y3, half, 22, leftClicks.size() + " CPS");
            key("keyUse", "RMB", x + half + GAP, y3, w - half - GAP, 22, rightClicks.size() + " CPS");
            int y4 = y3 + 22 + GAP;
            Object km = Game.keyMapping(opts, "keyJump");
            boolean down = km != null && Boolean.TRUE.equals(R.tryCall(km, "isDown"));
            Draw.fill(x, y4, x + w, y4 + 10, down ? 0xB0FFFFFF : 0x70000000);
            Draw.fill(x + w / 2 - 12, y4 + 4, x + w / 2 + 12, y4 + 5, down ? 0xFF000000 : color);
        }
    }

    private static final Map<Object, String> labels = new HashMap<Object, String>();
    private static long labelsAt;

    static String label(Object km) {
        long now = System.currentTimeMillis();
        if (now - labelsAt > 2000) {
            labels.clear();
            labelsAt = now;
        }
        String s = labels.get(km);
        if (s == null) {
            Object n = R.tryCall(km, "getTranslatedKeyMessage");
            s = n == R.MISSING || n == null ? "" : Game.str(n);
            labels.put(km, s);
        }
        return s;
    }

    // -------------------------------------------------------------------- draw

    /** Text, boxes and items through the version's GUI API. */
    static final class Draw {
        static final int OLD = 0, POSE = 1, GRAPHICS = 2;
        static int mode;
        static Object g, font, win, mc;
        static Method mText, mFill, mWidth, mItem, mDeco, mW, mH;
        static boolean itemsBroken;

        static boolean begin(Object mc, Object arg) {
            Draw.mc = mc;
            font = R.get(mc, "font");
            win = Game.window();
            g = arg;
            if (arg != null && R.isA(arg, "net.minecraft.client.gui.GuiGraphics")) mode = GRAPHICS;
            else if (arg != null && R.isA(arg, "com.mojang.blaze3d.vertex.PoseStack")) mode = POSE;
            else mode = OLD;
            return font != null;
        }

        static int screenW() {
            if (mW == null) mW = R.find(win, "getGuiScaledWidth");
            return R.i(R.invokeRaw(mW, win));
        }

        static int screenH() {
            if (mH == null) mH = R.find(win, "getGuiScaledHeight");
            return R.i(R.invokeRaw(mH, win));
        }

        static int width(String s) {
            if (mWidth == null) mWidth = R.find(font, "width", s);
            return R.i(R.invokeRaw(mWidth, font, s));
        }

        static void text(String s, int x, int y, int color) {
            if (mode == GRAPHICS) {
                if (mText == null) mText = R.find(g, "drawString", font, s, x, y, color);
                R.invokeRaw(mText, g, font, s, x, y, color);
            } else if (mode == POSE) {
                if (mText == null) mText = R.find(font, "drawShadow", g, s, (float) x, (float) y, color);
                R.invokeRaw(mText, font, g, s, (float) x, (float) y, color);
            } else {
                if (mText == null) mText = R.find(font, "drawShadow", s, (float) x, (float) y, color);
                R.invokeRaw(mText, font, s, (float) x, (float) y, color);
            }
        }

        static void fill(int x1, int y1, int x2, int y2, int color) {
            if (mode == GRAPHICS) {
                if (mFill == null) mFill = R.find(g, "fill", x1, y1, x2, y2, color);
                R.invokeRaw(mFill, g, x1, y1, x2, y2, color);
            } else if (mode == POSE) {
                if (mFill == null) mFill = R.findStatic("net.minecraft.client.gui.GuiComponent", "fill", g, x1, y1, x2, y2, color);
                R.invokeRaw(mFill, null, g, x1, y1, x2, y2, color);
            } else {
                if (mFill == null) mFill = R.findStatic("net.minecraft.client.gui.GuiComponent", "fill", x1, y1, x2, y2, color);
                R.invokeRaw(mFill, null, x1, y1, x2, y2, color);
            }
        }

        static boolean canItems() {
            return mode == GRAPHICS && !itemsBroken;
        }

        static void item(Object stack, int x, int y) {
            try {
                if (mItem == null) {
                    mItem = R.find(g, "renderItem", stack, x, y);
                    mDeco = R.find(g, "renderItemDecorations", font, stack, x, y);
                }
                R.invokeRaw(mItem, g, stack, x, y);
                if (mDeco != null) R.invokeRaw(mDeco, g, font, stack, x, y);
            } catch (Throwable t) {
                itemsBroken = true;
                Agent.info("HUD items: " + t);
            }
        }
    }
}
