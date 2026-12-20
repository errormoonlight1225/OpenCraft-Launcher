package opencraft.agent;

import java.io.File;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.Base64;
import java.util.Collections;
import java.util.Comparator;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.Callable;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicLong;
import java.util.function.Consumer;

/**
 * What an MCP client can see and do in the game. Every action goes through
 * the same inputs a player has (key bindings, mouse look, inventory clicks,
 * chat), so it behaves the same in singleplayer and on servers.
 */
final class Game {
    private Game() {}

    static final long MAIN_TIMEOUT = 10000;

    // ---------------------------------------------------------------- lifecycle

    static void init() {
        Agent.later(new Runnable() {
            public void run() {
                try {
                    Object opts = R.get(Agent.mc, "options");
                    // Keep running when the window is not focused, which is the
                    // normal case while an AI is driving the game.
                    if (Agent.flag("rpc", true)) R.set(opts, "pauseOnLostFocus", false);
                } catch (Throwable t) {
                    Agent.info("init: " + t);
                }
            }
        });
        Thread t = new Thread(new Runnable() {
            public void run() {
                tickLoop();
            }
        }, "OpenCraft Agent ticker");
        t.setDaemon(true);
        t.start();
    }

    /** When the last tick was queued, 0 when it has run. The game drops queued
     *  tasks when it leaves a world, so a tick that never ran is queued again. */
    private static final AtomicLong tickQueued = new AtomicLong();

    private static void tickLoop() {
        while (true) {
            try {
                Thread.sleep(50);
            } catch (InterruptedException e) {
                return;
            }
            long now = System.currentTimeMillis();
            long q = tickQueued.get();
            if (q != 0 && now - q < 1000) continue;
            if (!tickQueued.compareAndSet(q, now)) continue;
            Agent.later(new Runnable() {
                public void run() {
                    try {
                        tick();
                    } catch (Throwable t) {
                        // keep ticking
                    } finally {
                        tickQueued.set(0);
                    }
                }
            });
        }
    }

    // ------------------------------------------------------------- input state

    /** key binding field name -> time (ms) until which it is held */
    static final Map<String, Long> held = new ConcurrentHashMap<String, Long>();
    static volatile Task task;
    static Boolean savedGrab;

    interface Task {
        /** Called every client tick on the main thread; return true when finished. */
        boolean tick() throws Exception;

        Object result();
    }

    private static void tick() throws Exception {
        long now = System.currentTimeMillis();
        Object opts = R.get(Agent.mc, "options");
        Hud.updateLang(opts);
        for (Iterator<Map.Entry<String, Long>> it = held.entrySet().iterator(); it.hasNext(); ) {
            Map.Entry<String, Long> e = it.next();
            Object km = keyMapping(opts, e.getKey());
            if (km == null) {
                it.remove();
                continue;
            }
            if (now < e.getValue()) {
                R.set(km, "isDown", true);
            } else {
                R.set(km, "isDown", false);
                it.remove();
            }
        }
        // Mining keeps going only while the mouse counts as grabbed; an AI
        // driving an unfocused window never grabs it, so pretend while needed.
        Object mouse = R.get(Agent.mc, "mouseHandler");
        boolean attacking = held.containsKey("keyAttack");
        if (attacking && savedGrab == null) {
            savedGrab = R.b(R.get(mouse, "mouseGrabbed"));
            R.set(mouse, "mouseGrabbed", true);
        } else if (attacking) {
            R.set(mouse, "mouseGrabbed", true);
        } else if (savedGrab != null) {
            R.set(mouse, "mouseGrabbed", savedGrab);
            savedGrab = null;
        }
        Task t = task;
        if (t != null) {
            boolean done;
            try {
                done = t.tick();
            } catch (Throwable e) {
                done = true;
                if (t instanceof Base) ((Base) t).fail(e.toString());
            }
            if (done) {
                if (t instanceof Base) ((Base) t).finish();
                if (task == t) task = null;
            }
        }
        WorldCapture.tick();
    }

    // Only resolve bindings exposed by the game's Controls menu. MCP input must
    // never be used as a reflective field name on Options.
    private static final String BINDING = "binding:";

    static Map<String, Object> bindings(Object opts) {
        Map<String, Object> out = new LinkedHashMap<String, Object>();
        Object keys = R.tryGet(opts, "keyMappings");
        if (keys instanceof Object[]) keys = java.util.Arrays.asList((Object[]) keys);
        if (!(keys instanceof Iterable)) return out;
        // Reuse built-in names so a single key cannot be held twice.
        Map<Object, String> fields = new java.util.IdentityHashMap<Object, String>();
        for (String field : KEYS.values()) {
            Object km = keyMapping(opts, field);
            if (km != null) fields.put(km, field);
        }
        for (Object km : (Iterable<?>) keys) {
            if (km == null) continue;
            Object id = R.tryCall(km, "getName");
            if (!(id instanceof String)) id = R.tryGet(km, "name");
            if (!(id instanceof String)) id = R.tryCall(km, "getId");
            if (!(id instanceof String) || ((String) id).isEmpty()) continue;
            String field = fields.containsKey(km) ? fields.get(km) : BINDING + id;
            out.put(field, km);
        }
        return out;
    }

    static List<Object> listBindings(Object opts, String query) {
        List<Object> out = new ArrayList<Object>();
        String search = query.toLowerCase(java.util.Locale.ROOT);
        for (Map.Entry<String, Object> entry : bindings(opts).entrySet()) {
            String key = entry.getKey();
            for (Map.Entry<String, String> alias : KEYS.entrySet()) {
                if (alias.getValue().equals(key)) key = alias.getKey();
            }
            Object km = entry.getValue();
            String label = Hud.label(km);
            if (!(key + " " + label).toLowerCase(java.util.Locale.ROOT).contains(search)) continue;
            out.add(Json.obj("key", key, "bound_to", label, "held_by_agent", held.containsKey(entry.getKey())));
        }
        return out;
    }

    static Object keyMapping(Object opts, String name) {
        if (name.startsWith(BINDING)) return bindings(opts).get(name);
        if (name.startsWith("keyHotbarSlots.")) {
            Object slots = R.tryGet(opts, "keyHotbarSlots");
            if (!(slots instanceof Object[])) return null;
            Object[] arr = (Object[]) slots;
            int i = Integer.parseInt(name.substring("keyHotbarSlots.".length()));
            return i >= 0 && i < arr.length ? arr[i] : null;
        }
        Object v = R.tryGet(opts, name);
        if (v == R.MISSING && "keyShift".equals(name)) v = R.tryGet(opts, "keySneak");
        if (v == R.MISSING && "keySwapOffhand".equals(name)) v = R.tryGet(opts, "keySwapHands");
        return v == R.MISSING ? null : v;
    }

    static final Map<String, String> KEYS = new LinkedHashMap<String, String>();

    static {
        KEYS.put("forward", "keyUp");
        KEYS.put("back", "keyDown");
        KEYS.put("left", "keyLeft");
        KEYS.put("right", "keyRight");
        KEYS.put("jump", "keyJump");
        KEYS.put("sneak", "keyShift");
        KEYS.put("sprint", "keySprint");
        KEYS.put("attack", "keyAttack");
        KEYS.put("use", "keyUse");
        KEYS.put("drop", "keyDrop");
        KEYS.put("inventory", "keyInventory");
        KEYS.put("chat", "keyChat");
        KEYS.put("command", "keyCommand");
        KEYS.put("social", "keySocialInteractions");
        KEYS.put("swap_hands", "keySwapOffhand");
        KEYS.put("pick_block", "keyPickItem");
        KEYS.put("player_list", "keyPlayerList");
        KEYS.put("perspective", "keyTogglePerspective");
        KEYS.put("advancements", "keyAdvancements");
        for (int i = 1; i <= 9; i++) KEYS.put("hotbar" + i, "keyHotbarSlots." + (i - 1));
    }

    static String keyField(String name) {
        if (name.startsWith(BINDING) && name.length() > BINDING.length()) return name;
        String f = KEYS.get(name);
        if (f == null) throw new IllegalArgumentException("unknown key '" + name + "', use one of " + KEYS.keySet());
        return f;
    }

    /** One click of a key binding (what a quick tap does), held for one tick. */
    static void press(String field) {
        Object km = keyMapping(R.get(Agent.mc, "options"), field);
        if (km == null) throw new R.Missing("key " + field);
        Object c = R.get(km, "clickCount");
        R.set(km, "clickCount", R.i(c) + 1);
        R.set(km, "isDown", true);
        held.put(field, System.currentTimeMillis() + 60);
    }

    static void hold(String field, long ms) {
        Object km = keyMapping(R.get(Agent.mc, "options"), field);
        if (km == null) throw new R.Missing("key " + field);
        R.set(km, "isDown", true);
        held.put(field, System.currentTimeMillis() + ms);
    }

    static void release(String field) {
        Long had = held.remove(field);
        Object km = keyMapping(R.get(Agent.mc, "options"), field);
        if (km != null && had != null) R.set(km, "isDown", false);
    }

    static void releaseAll() {
        for (String k : new ArrayList<String>(held.keySet())) release(k);
    }

    // ------------------------------------------------------------- dispatching

    static Object dispatch(final String cmd, final Map<String, Object> a) throws Exception {
        if ("ping".equals(cmd)) return Json.obj("agent", Agent.VERSION, "version", Agent.str("version"));
        if ("screenshot".equals(cmd)) return screenshot();
        if ("wait".equals(cmd)) {
            Thread.sleep(Math.min(30000, num(a, "ms", 1000).longValue()));
            return "ok";
        }
        if ("walk_to".equals(cmd) || "break_block".equals(cmd) || "follow".equals(cmd) || "use_block".equals(cmd)) return runTask(cmd, a);
        if (cmd.startsWith("worlddl_")) return WorldCapture.command(cmd, a);
        return Agent.onMain(new Callable<Object>() {
            public Object call() throws Exception {
                return mainCommand(cmd, a);
            }
        }, MAIN_TIMEOUT);
    }

    static Number num(Map<String, Object> a, String k, Number def) {
        Object v = a.get(k);
        if (v instanceof Number) return (Number) v;
        if (v instanceof String) {
            try {
                return Double.parseDouble((String) v);
            } catch (NumberFormatException ignored) {
            }
        }
        if (def == null) throw new IllegalArgumentException("missing number argument '" + k + "'");
        return def;
    }

    static String text(Map<String, Object> a, String k, String def) {
        Object v = a.get(k);
        if (v != null) return String.valueOf(v);
        if (def == null) throw new IllegalArgumentException("missing argument '" + k + "'");
        return def;
    }

    static boolean bool(Map<String, Object> a, String k, boolean def) {
        Object v = a.get(k);
        return v instanceof Boolean ? (Boolean) v : def;
    }

    /** com.mojang.blaze3d.platform.Window (a field before 1.15). */
    static Object window() {
        Object w = R.tryCall(Agent.mc, "getWindow");
        return w != R.MISSING ? w : R.get(Agent.mc, "window");
    }

    static Object player() {
        Object p = R.get(Agent.mc, "player");
        if (p == null) throw new IllegalStateException("not in a world (on the title screen or loading)");
        return p;
    }

    static Object level() {
        Object l = R.get(Agent.mc, "level");
        if (l == null) throw new IllegalStateException("not in a world (on the title screen or loading)");
        return l;
    }

    static Object mainCommand(String cmd, Map<String, Object> a) throws Exception {
        if ("state".equals(cmd)) return state();
        if ("inventory".equals(cmd)) return inventory();
        if ("screen".equals(cmd)) return screen(bool(a, "all", false));
        if ("click_slot".equals(cmd)) return clickSlot(a);
        if ("close_screen".equals(cmd)) return closeScreen();
        if ("bindings".equals(cmd)) return listBindings(R.get(Agent.mc, "options"), text(a, "query", ""));
        if ("key".equals(cmd)) return key(a);
        if ("release_all".equals(cmd)) {
            releaseAll();
            task = null;
            return "ok";
        }
        if ("look".equals(cmd)) {
            Object p = player();
            look(p, num(a, "yaw", null).floatValue(), num(a, "pitch", null).floatValue());
            return rotation(p);
        }
        if ("turn".equals(cmd)) {
            Object p = player();
            look(p, R.f(R.get(p, "yRot")) + num(a, "yaw", 0).floatValue(), R.f(R.get(p, "xRot")) + num(a, "pitch", 0).floatValue());
            return rotation(p);
        }
        if ("look_at".equals(cmd)) {
            Object p = player();
            lookAt(p, num(a, "x", null).doubleValue(), num(a, "y", null).doubleValue(), num(a, "z", null).doubleValue());
            return rotation(p);
        }
        if ("attack_entity".equals(cmd)) return attackEntity(a);
        if ("select_slot".equals(cmd)) {
            int s = num(a, "slot", null).intValue();
            if (s < 1 || s > 9) throw new IllegalArgumentException("slot must be 1-9");
            press("keyHotbarSlots." + (s - 1));
            return "ok";
        }
        if ("chat".equals(cmd)) return chat(text(a, "message", null));
        if ("command".equals(cmd)) return command(text(a, "command", null));
        if ("chat_log".equals(cmd)) return chatLog(num(a, "limit", 30).intValue());
        if ("entities".equals(cmd)) return entities(num(a, "radius", 32).doubleValue(), num(a, "limit", 40).intValue());
        if ("blocks".equals(cmd)) return blocks(a);
        if ("block_at".equals(cmd)) {
            Object st = blockState(num(a, "x", null).intValue(), num(a, "y", null).intValue(), num(a, "z", null).intValue());
            return blockJson(st);
        }
        if ("respawn".equals(cmd)) {
            R.call(player(), "respawn");
            R.call(Agent.mc, "setScreen", (Object) null);
            return "ok";
        }
        if ("click_widget".equals(cmd) || "click_screen".equals(cmd) || "type_text".equals(cmd) || "screen_key".equals(cmd)
                || "scroll_screen".equals(cmd) || "pause_menu".equals(cmd)) return Gui.command(cmd, a);
        if ("message".equals(cmd)) {
            toast(text(a, "text", null));
            return "ok";
        }
        throw new IllegalArgumentException("unknown command " + cmd);
    }

    // ----------------------------------------------------------------- reading

    static Map<String, Object> vec(Object v) {
        return Json.obj("x", R.d(R.get(v, "x")), "y", R.d(R.get(v, "y")), "z", R.d(R.get(v, "z")));
    }

    static double[] pos(Object entity) {
        Object v = R.call(entity, "position");
        return new double[] {R.d(R.get(v, "x")), R.d(R.get(v, "y")), R.d(R.get(v, "z"))};
    }

    static Map<String, Object> rotation(Object p) {
        return Json.obj("yaw", R.f(R.get(p, "yRot")), "pitch", R.f(R.get(p, "xRot")));
    }

    static String str(Object component) {
        if (component == null) return null;
        Object s = R.tryCall(component, "getString");
        return s == R.MISSING ? String.valueOf(component) : (String) s;
    }

    static String dimension(Object level) {
        Object k = R.tryCall(level, "dimension");
        if (k != R.MISSING && k != null) return keyId(k);
        // 1.14 / 1.15: Level.dimension is a Dimension with a DimensionType
        Object d = R.tryGet(level, "dimension");
        if (d != R.MISSING && d != null) {
            Object type = R.tryCall(d, "getType");
            if (type != R.MISSING && type != null) {
                Object name = R.trySCall("net.minecraft.world.level.dimension.DimensionType", "getName", type);
                if (name != R.MISSING && name != null) return name.toString();
            }
        }
        return "unknown";
    }

    /** "ResourceKey[minecraft:dimension / minecraft:overworld]" -> "minecraft:overworld" */
    static String keyId(Object key) {
        String s = String.valueOf(key);
        int slash = s.lastIndexOf(" / ");
        if (slash >= 0) s = s.substring(slash + 3);
        if (s.endsWith("]")) s = s.substring(0, s.length() - 1);
        return s;
    }

    private static Object itemRegistry;

    static String itemId(Object item) {
        if (itemRegistry == null) {
            Object r = R.trySget("net.minecraft.core.registries.BuiltInRegistries", "ITEM");
            if (r == R.MISSING) r = R.trySget("net.minecraft.core.Registry", "ITEM");
            itemRegistry = r;
        }
        if (itemRegistry != R.MISSING && itemRegistry != null) {
            Object k = R.tryCall(itemRegistry, "getKey", item);
            if (k != R.MISSING && k != null) return k.toString();
        }
        return String.valueOf(item);
    }

    static Map<String, Object> stack(Object st) {
        if (st == null || R.b(R.call(st, "isEmpty"))) return null;
        Map<String, Object> m = Json.obj(
                "id", itemId(R.call(st, "getItem")),
                "count", R.i(R.call(st, "getCount")),
                "name", str(R.call(st, "getHoverName")));
        int max = R.i(R.call(st, "getMaxDamage"));
        if (max > 0) m.put("durability", max - R.i(R.call(st, "getDamageValue")) + "/" + max);
        return m;
    }

    static Object inventoryOf(Object p) {
        Object inv = R.tryCall(p, "getInventory");
        return inv != R.MISSING ? inv : R.get(p, "inventory");
    }

    static int selectedSlot(Object inv) {
        Object s = R.tryCall(inv, "getSelectedSlot");
        if (s == R.MISSING) s = R.get(inv, "selected");
        return R.i(s);
    }

    private static Map<String, Object> state() {
        Object p = R.get(Agent.mc, "player");
        Map<String, Object> m = new LinkedHashMap<String, Object>();
        Object screen = R.get(Agent.mc, "screen");
        m.put("screen", screen == null ? null : screenName(screen));
        if (p == null) {
            m.put("in_world", false);
            return m;
        }
        m.put("in_world", true);
        Object level = level();
        double[] xyz = pos(p);
        m.put("position", Json.obj("x", xyz[0], "y", xyz[1], "z", xyz[2]));
        m.put("block_position", Json.obj("x", (int) Math.floor(xyz[0]), "y", (int) Math.floor(xyz[1]), "z", (int) Math.floor(xyz[2])));
        m.put("rotation", rotation(p));
        m.put("facing", facing(R.f(R.get(p, "yRot"))));
        m.put("dimension", dimension(level));
        m.put("health", R.f(R.call(p, "getHealth")));
        m.put("max_health", R.f(R.call(p, "getMaxHealth")));
        Object food = R.call(p, "getFoodData");
        m.put("food", R.i(R.call(food, "getFoodLevel")));
        m.put("saturation", R.f(R.call(food, "getSaturationLevel")));
        m.put("xp_level", R.i(R.get(p, "experienceLevel")));
        Object og = R.tryCall(p, "onGround");
        m.put("on_ground", og != R.MISSING ? R.b(og) : R.b(R.get(p, "onGround")));
        Object water = R.tryCall(p, "isInWater");
        if (water != R.MISSING) m.put("in_water", R.b(water));
        Object gm = R.get(Agent.mc, "gameMode");
        if (gm != null) m.put("game_mode", R.enumName(R.call(gm, "getPlayerMode")).toLowerCase());
        m.put("dead", R.f(R.call(p, "getHealth")) <= 0);
        long day = ((Number) R.call(level, "getDayTime")).longValue();
        m.put("time_of_day", day % 24000);
        m.put("raining", R.b(R.call(level, "isRaining")));
        Object inv = inventoryOf(p);
        int sel = selectedSlot(inv);
        m.put("selected_slot", sel + 1);
        m.put("held_item", stack(R.call(inv, "getItem", sel)));
        m.put("looking_at", target());
        Object server = R.tryCall(Agent.mc, "getSingleplayerServer");
        m.put("singleplayer", server != null && server != R.MISSING);
        m.put("world_download", WorldCapture.statusLine());
        return m;
    }

    static String facing(float yaw) {
        float y = ((yaw % 360) + 360) % 360;
        String[] d = {"south (+z)", "west (-x)", "north (-z)", "east (+x)"};
        return d[(int) Math.floor((y + 45) / 90) % 4];
    }

    static Object target() {
        Object hit = R.get(Agent.mc, "hitResult");
        if (hit == null) return null;
        String type = R.enumName(R.call(hit, "getType"));
        if ("BLOCK".equals(type)) {
            Object bp = R.call(hit, "getBlockPos");
            Map<String, Object> m = blockJson(R.call(level(), "getBlockState", bp));
            m.put("x", R.i(R.call(bp, "getX")));
            m.put("y", R.i(R.call(bp, "getY")));
            m.put("z", R.i(R.call(bp, "getZ")));
            m.put("face", R.enumName(R.call(hit, "getDirection")).toLowerCase());
            m.put("type", "block");
            return m;
        }
        if ("ENTITY".equals(type)) {
            Map<String, Object> m = entityJson(R.call(hit, "getEntity"), null);
            m.put("type", "entity");
            return m;
        }
        return null;
    }

    static String screenName(Object screen) {
        String n = R.simple(screen);
        String title = str(R.tryCall(screen, "getTitle") == R.MISSING ? null : R.call(screen, "getTitle"));
        return title == null || title.isEmpty() ? n : n + ": " + title;
    }

    private static Map<String, Object> inventory() {
        Object p = player();
        Object inv = inventoryOf(p);
        int n = R.i(R.call(inv, "getContainerSize"));
        List<Object> items = new ArrayList<Object>();
        for (int i = 0; i < n; i++) {
            Map<String, Object> s = stack(R.call(inv, "getItem", i));
            if (s == null) continue;
            s.put("slot", i);
            s.put("where", i < 9 ? "hotbar " + (i + 1) : i < 36 ? "main" : i < 40 ? "armor" : i == 40 ? "offhand" : "other");
            items.add(s);
        }
        return Json.obj("selected_hotbar_slot", selectedSlot(inv) + 1, "items", items,
                "note", "slot numbers here are inventory indexes; use the 'screen' tool for click_slot numbers");
    }

    private static Map<String, Object> screen(boolean all) {
        Object screen = R.get(Agent.mc, "screen");
        Map<String, Object> m = new LinkedHashMap<String, Object>();
        m.put("screen", screen == null ? null : screenName(screen));
        if (screen != null) {
            m.put("widgets", Gui.describe(screen));
            m.put("gui_scale", Gui.guiScale());
        }
        Object p = R.get(Agent.mc, "player");
        if (p == null) return m;
        Object menu = R.get(p, "containerMenu");
        if (menu == null) return m;
        Object invMenu = R.tryGet(p, "inventoryMenu");
        m.put("menu", R.simple(menu));
        m.put("open_container", menu != invMenu);
        Object invCls = R.clsOrNull("net.minecraft.world.entity.player.Inventory");
        List<?> slots = (List<?>) R.get(menu, "slots");
        List<Object> out = new ArrayList<Object>();
        for (int i = 0; i < slots.size(); i++) {
            Object slot = slots.get(i);
            Map<String, Object> s = stack(R.call(slot, "getItem"));
            if (s == null && !all) continue;
            if (s == null) s = Json.obj("id", "minecraft:air");
            Object c = R.get(slot, "container");
            boolean playerInv = invCls != null && ((Class<?>) invCls).isInstance(c);
            Map<String, Object> e = Json.obj("slot", i, "in", playerInv ? "player" : "container");
            e.putAll(s);
            out.add(e);
        }
        m.put("slots_total", slots.size());
        m.put("slots", out);
        Object carried = R.tryCall(menu, "getCarried");
        if (carried != R.MISSING) m.put("cursor", stack(carried));
        return m;
    }

    private static Object clickSlot(Map<String, Object> a) {
        Object p = player();
        Object menu = R.get(p, "containerMenu");
        int slot = num(a, "slot", null).intValue();
        int button = num(a, "button", 0).intValue();
        String mode = text(a, "mode", "PICKUP").toUpperCase();
        Object type = R.trySget("net.minecraft.world.inventory.ClickType", mode);
        if (type == R.MISSING) throw new IllegalArgumentException("mode must be PICKUP, QUICK_MOVE, SWAP, CLONE, THROW, QUICK_CRAFT or PICKUP_ALL");
        int id = R.i(R.get(menu, "containerId"));
        R.call(R.get(Agent.mc, "gameMode"), "handleInventoryMouseClick", id, slot, button, type, p);
        return screen(false);
    }

    private static Object closeScreen() {
        Object p = R.get(Agent.mc, "player");
        Object screen = R.get(Agent.mc, "screen");
        if (p != null && screen != null && R.get(p, "containerMenu") != R.tryGet(p, "inventoryMenu")) R.call(p, "closeContainer");
        else if (p != null && screen != null && R.isA(screen, "net.minecraft.client.gui.screens.inventory.AbstractContainerScreen")) R.call(p, "closeContainer");
        R.call(Agent.mc, "setScreen", (Object) null);
        return "ok";
    }

    private static Object key(Map<String, Object> a) {
        String f = keyField(text(a, "key", null));
        String action = text(a, "action", "press");
        if ("press".equals(action)) press(f);
        else if ("hold".equals(action)) hold(f, Math.min(60000, num(a, "ms", 1000).longValue()));
        else if ("down".equals(action)) hold(f, 600000);
        else if ("up".equals(action)) release(f);
        else throw new IllegalArgumentException("action must be press, hold, down or up");
        return "ok";
    }

    // --------------------------------------------------------------- looking

    static void look(Object p, float yaw, float pitch) {
        pitch = Math.max(-90f, Math.min(90f, pitch));
        R.set(p, "yRot", yaw);
        R.set(p, "xRot", pitch);
        R.set(p, "yRotO", yaw);
        R.set(p, "xRotO", pitch);
        R.set(p, "yHeadRot", yaw);
    }

    static void lookAt(Object p, double x, double y, double z) {
        double[] xyz = pos(p);
        Object eye = R.tryCall(p, "getEyeY");
        double ey = eye != R.MISSING ? R.d(eye) : xyz[1] + R.f(R.call(p, "getEyeHeight"));
        double dx = x - xyz[0], dy = y - ey, dz = z - xyz[2];
        double h = Math.sqrt(dx * dx + dz * dz);
        float yaw = (float) Math.toDegrees(Math.atan2(-dx, dz));
        float pitch = (float) -Math.toDegrees(Math.atan2(dy, h));
        // keep the yaw continuous with the current one so it does not spin
        float cur = R.f(R.get(p, "yRot"));
        yaw = cur + wrap(yaw - cur);
        look(p, yaw, pitch);
    }

    static float wrap(float d) {
        d %= 360f;
        if (d >= 180f) d -= 360f;
        if (d < -180f) d += 360f;
        return d;
    }

    // ------------------------------------------------------------ interacting

    private static Object attackEntity(Map<String, Object> a) {
        Object p = player();
        int id = num(a, "id", null).intValue();
        Object e = R.call(level(), "getEntity", id);
        if (e == null) throw new IllegalArgumentException("no entity with id " + id);
        double[] xyz = pos(e);
        double[] me = pos(p);
        double d = Math.sqrt(sq(xyz[0] - me[0]) + sq(xyz[1] - me[1]) + sq(xyz[2] - me[2]));
        if (d > 4.5) throw new IllegalStateException(String.format("entity is %.1f blocks away, out of reach", d));
        Object h = R.tryCall(e, "getBbHeight");
        double hh = h == R.MISSING ? 1 : R.d(h);
        lookAt(p, xyz[0], xyz[1] + hh * 0.6, xyz[2]);
        final boolean use = "use".equals(text(a, "action", "attack"));
        Agent.later(new Runnable() {
            public void run() {
                press(use ? "keyUse" : "keyAttack");
            }
        });
        return "ok";
    }

    static double sq(double v) {
        return v * v;
    }

    // ----------------------------------------------------------------- chat

    static Object component(String s) {
        Object c = R.trySCall("net.minecraft.network.chat.Component", "literal", s);
        if (c == R.MISSING) c = R.make("net.minecraft.network.chat.TextComponent", s);
        return c;
    }

    static void toast(final String s) {
        Object p = R.get(Agent.mc, "player");
        if (p != null) R.call(p, "displayClientMessage", component("[OpenCraft] " + s), false);
    }

    private static Object chat(String msg) {
        if (msg.startsWith("/")) return command(msg.substring(1));
        Object p = player();
        Object conn = R.tryGet(p, "connection");
        if (conn != R.MISSING && R.tryCall(conn, "sendChat", msg) != R.MISSING) return "sent";
        if (R.tryCall(p, "chatSigned", msg, null) != R.MISSING) return "sent";
        R.call(p, "chat", msg);
        return "sent";
    }

    private static Object command(String cmd) {
        if (cmd.startsWith("/")) cmd = cmd.substring(1);
        Object p = player();
        Object conn = R.tryGet(p, "connection");
        if (conn != R.MISSING && R.tryCall(conn, "sendCommand", cmd) != R.MISSING) return "sent";
        if (R.tryCall(p, "commandSigned", cmd, null) != R.MISSING) return "sent";
        if (R.tryCall(p, "command", cmd) != R.MISSING) return "sent";
        R.call(p, "chat", "/" + cmd);
        return "sent";
    }

    private static Object chatLog(int limit) {
        Object chat = R.call(R.get(Agent.mc, "gui"), "getChat");
        List<?> all = (List<?>) R.get(chat, "allMessages");
        List<Object> out = new ArrayList<Object>();
        // newest first in the game's list; return oldest -> newest
        int n = Math.min(limit, all.size());
        for (int i = n - 1; i >= 0; i--) {
            Object gm = all.get(i);
            Object c = R.tryCall(gm, "content");
            if (c == R.MISSING) c = R.tryCall(gm, "getMessage");
            if (c == R.MISSING) c = R.getAny(gm, "content", "message");
            out.add(str(c));
        }
        return out;
    }

    // ------------------------------------------------------------- the world

    static Map<String, Object> entityJson(Object e, double[] from) {
        double[] xyz = pos(e);
        Map<String, Object> m = Json.obj(
                "id", R.i(R.call(e, "getId")),
                "type", String.valueOf(R.scall("net.minecraft.world.entity.EntityType", "getKey", R.call(e, "getType"))),
                "name", str(R.call(e, "getName")),
                "x", xyz[0], "y", xyz[1], "z", xyz[2]);
        if (from != null) m.put("distance", Math.sqrt(sq(xyz[0] - from[0]) + sq(xyz[1] - from[1]) + sq(xyz[2] - from[2])));
        if (R.isA(e, "net.minecraft.world.entity.LivingEntity")) m.put("health", R.f(R.call(e, "getHealth")));
        if (R.isA(e, "net.minecraft.world.entity.item.ItemEntity")) {
            Object st = R.tryCall(e, "getItem");
            if (st != R.MISSING) m.put("item", stack(st));
        }
        return m;
    }

    private static Object entities(double radius, int limit) {
        Object p = player();
        final double[] me = pos(p);
        List<Map<String, Object>> out = new ArrayList<Map<String, Object>>();
        for (Object e : (Iterable<?>) R.call(level(), "entitiesForRendering")) {
            if (e == p) continue;
            double[] xyz = pos(e);
            if (sq(xyz[0] - me[0]) + sq(xyz[1] - me[1]) + sq(xyz[2] - me[2]) > radius * radius) continue;
            out.add(entityJson(e, me));
        }
        Collections.sort(out, new Comparator<Map<String, Object>>() {
            public int compare(Map<String, Object> a, Map<String, Object> b) {
                return Double.compare((Double) a.get("distance"), (Double) b.get("distance"));
            }
        });
        return out.size() > limit ? new ArrayList<Object>(out.subList(0, limit)) : out;
    }

    static Object blockPos(int x, int y, int z) {
        return R.make("net.minecraft.core.BlockPos", x, y, z);
    }

    static Object blockState(int x, int y, int z) {
        return R.call(level(), "getBlockState", blockPos(x, y, z));
    }

    /** "Block{minecraft:oak_log}[axis=y]" -> {id, properties} */
    static Map<String, Object> blockJson(Object state) {
        String s = String.valueOf(state);
        String id = s;
        String props = null;
        int a = s.indexOf('{'), b = s.indexOf('}');
        if (a >= 0 && b > a) {
            id = s.substring(a + 1, b);
            int pa = s.indexOf('[', b);
            if (pa >= 0 && s.endsWith("]")) props = s.substring(pa + 1, s.length() - 1);
        }
        Map<String, Object> m = Json.obj("id", id);
        if (props != null && !props.isEmpty()) m.put("properties", props);
        return m;
    }

    static boolean isAir(String id) {
        return id.endsWith(":air") || id.endsWith(":cave_air") || id.endsWith(":void_air");
    }

    private static Object blocks(Map<String, Object> a) {
        Object p = player();
        int r = Math.max(1, Math.min(16, num(a, "radius", 6).intValue()));
        int limit = num(a, "limit", 100).intValue();
        String filter = text(a, "filter", "").toLowerCase();
        String[] filters = filter.isEmpty() ? new String[0] : filter.split("[,\\s]+");
        double[] me = pos(p);
        int cx = (int) Math.floor(me[0]), cy = (int) Math.floor(me[1]), cz = (int) Math.floor(me[2]);
        Object level = level();
        Map<String, String> names = new java.util.HashMap<String, String>();
        List<Map<String, Object>> out = new ArrayList<Map<String, Object>>();
        Map<String, Integer> counts = new java.util.TreeMap<String, Integer>();
        for (int dy = -r; dy <= r; dy++)
            for (int dx = -r; dx <= r; dx++)
                for (int dz = -r; dz <= r; dz++) {
                    Object st = R.call(level, "getBlockState", blockPos(cx + dx, cy + dy, cz + dz));
                    String key = String.valueOf(st);
                    String id = names.get(key);
                    if (id == null) {
                        id = (String) blockJson(st).get("id");
                        names.put(key, id);
                    }
                    if (isAir(id)) continue;
                    if (filters.length > 0) {
                        boolean ok = false;
                        for (String f : filters) if (id.contains(f)) ok = true;
                        if (!ok) continue;
                    }
                    Integer c = counts.get(id);
                    counts.put(id, c == null ? 1 : c + 1);
                    if (filters.length == 0) continue;
                    Map<String, Object> m = Json.obj("id", id, "x", cx + dx, "y", cy + dy, "z", cz + dz,
                            "distance", Math.sqrt(sq(cx + dx + 0.5 - me[0]) + sq(cy + dy + 0.5 - me[1]) + sq(cz + dz + 0.5 - me[2])));
                    out.add(m);
                }
        Map<String, Object> res = new LinkedHashMap<String, Object>();
        res.put("center", Json.obj("x", cx, "y", cy, "z", cz));
        res.put("radius", r);
        res.put("counts", counts);
        if (filters.length > 0) {
            Collections.sort(out, new Comparator<Map<String, Object>>() {
                public int compare(Map<String, Object> x, Map<String, Object> y) {
                    return Double.compare((Double) x.get("distance"), (Double) y.get("distance"));
                }
            });
            res.put("nearest", out.size() > limit ? new ArrayList<Object>(out.subList(0, limit)) : out);
        }
        return res;
    }

    // ------------------------------------------------------------ screenshot

    private static Object screenshot() throws Exception {
        final Object[] img = new Object[1];
        final CountDownLatch ready = new CountDownLatch(1);
        Agent.onMain(new Callable<Object>() {
            public Object call() {
                Object target = R.call(Agent.mc, "getMainRenderTarget");
                Object r = R.trySCall("net.minecraft.client.Screenshot", "takeScreenshot", target);
                if (r == R.MISSING) {
                    Object win = Game.window();
                    r = R.trySCall("net.minecraft.client.Screenshot", "takeScreenshot",
                            R.call(win, "getWidth"), R.call(win, "getHeight"), target);
                }
                if (r == R.MISSING) {
                    // 1.21.5+: the GPU read-back finishes later and calls us back
                    Consumer<Object> cb = new Consumer<Object>() {
                        public void accept(Object image) {
                            img[0] = image;
                            ready.countDown();
                        }
                    };
                    R.scall("net.minecraft.client.Screenshot", "takeScreenshot", target, cb);
                    return null;
                }
                img[0] = r;
                ready.countDown();
                return null;
            }
        }, MAIN_TIMEOUT);
        if (!ready.await(MAIN_TIMEOUT, TimeUnit.MILLISECONDS)) throw new IllegalStateException("screenshot timed out");
        final File f = File.createTempFile("ocagent", ".png");
        try {
            final Object image = img[0];
            int w = R.i(R.call(image, "getWidth")), h = R.i(R.call(image, "getHeight"));
            try {
                R.call(image, "writeToFile", f);
            } finally {
                R.tryCall(image, "close");
            }
            byte[] png = Files.readAllBytes(f.toPath());
            return Json.obj("width", w, "height", h, "png", Base64.getEncoder().encodeToString(png));
        } finally {
            f.delete();
        }
    }

    // ------------------------------------------------------ multi-tick actions

    abstract static class Base implements Task {
        final CountDownLatch done = new CountDownLatch(1);
        volatile Object result;
        volatile String error;
        int ticks;

        void fail(String e) {
            error = e;
        }

        void finish() {
            done.countDown();
        }

        public Object result() {
            return result;
        }

        void cancel(String why) {
            error = why;
            done.countDown();
        }
    }

    private static Object runTask(String cmd, Map<String, Object> a) throws Exception {
        final Base t;
        long timeout = Math.min(120000, num(a, "timeout_ms", 30000).longValue());
        if ("walk_to".equals(cmd)) t = new WalkTo(a, timeout);
        else if ("break_block".equals(cmd)) t = new BreakBlock(a, timeout);
        else if ("use_block".equals(cmd)) t = new UseBlock(a);
        else t = new Follow(a, timeout);
        Agent.onMain(new Callable<Object>() {
            public Object call() {
                player();
                Task old = task;
                if (old instanceof Base) ((Base) old).cancel("replaced by a new action");
                releaseAll();
                task = t;
                return null;
            }
        }, MAIN_TIMEOUT);
        if (!t.done.await(timeout + 3000, TimeUnit.MILLISECONDS)) {
            t.cancel("timed out");
            Agent.later(new Runnable() {
                public void run() {
                    if (task == t) {
                        task = null;
                        releaseAll();
                    }
                }
            });
        }
        if (t.error != null) throw new IllegalStateException(t.error);
        return t.result;
    }

    static final class WalkTo extends Base {
        final double x, z;
        final Double y;
        final boolean sprint;
        final long deadline;
        final double tol;
        double lastX, lastZ;
        int stuck;

        WalkTo(Map<String, Object> a, long timeout) {
            x = num(a, "x", null).doubleValue();
            z = num(a, "z", null).doubleValue();
            y = a.get("y") instanceof Number ? ((Number) a.get("y")).doubleValue() : null;
            sprint = bool(a, "sprint", false);
            tol = num(a, "tolerance", 0.6).doubleValue();
            deadline = System.currentTimeMillis() + timeout;
        }

        public boolean tick() {
            Object p = player();
            double[] me = pos(p);
            double dx = x - me[0], dz = z - me[2];
            double dist = Math.sqrt(dx * dx + dz * dz);
            ticks++;
            if (dist <= tol) {
                releaseAll();
                result = Json.obj("arrived", true, "x", me[0], "y", me[1], "z", me[2], "ticks", ticks);
                return true;
            }
            if (System.currentTimeMillis() > deadline) {
                releaseAll();
                error = String.format("did not arrive in time; stopped at %.1f %.1f %.1f, %.1f blocks from target", me[0], me[1], me[2], dist);
                return true;
            }
            float yaw = (float) Math.toDegrees(Math.atan2(-dx, dz));
            float cur = R.f(R.get(p, "yRot"));
            look(p, cur + wrap(yaw - cur), R.f(R.get(p, "xRot")) * 0.8f);
            hold("keyUp", 200);
            if (sprint) hold("keySprint", 200);
            boolean collided = R.b(R.get(p, "horizontalCollision"));
            Object water = R.tryCall(p, "isInWater");
            if (collided || (water != R.MISSING && R.b(water)) || (y != null && y > me[1] + 0.5 && dist < 1.5)) hold("keyJump", 120);
            if (ticks % 40 == 0) {
                double moved = Math.sqrt(sq(me[0] - lastX) + sq(me[2] - lastZ));
                if (moved < 0.3) stuck++;
                else stuck = 0;
                lastX = me[0];
                lastZ = me[2];
                if (stuck >= 2) {
                    releaseAll();
                    error = String.format("stuck at %.1f %.1f %.1f (%.1f blocks from target); look around with a screenshot and try another route",
                            me[0], me[1], me[2], dist);
                    return true;
                }
            }
            return false;
        }
    }

    static final class Follow extends Base {
        final int id;
        final double keep;
        final long deadline;

        Follow(Map<String, Object> a, long timeout) {
            id = num(a, "id", null).intValue();
            keep = num(a, "distance", 2).doubleValue();
            deadline = System.currentTimeMillis() + timeout;
        }

        public boolean tick() {
            Object p = player();
            Object e = R.call(level(), "getEntity", id);
            if (e == null) {
                releaseAll();
                error = "entity " + id + " is gone";
                return true;
            }
            double[] me = pos(p), it = pos(e);
            double dist = Math.sqrt(sq(it[0] - me[0]) + sq(it[2] - me[2]));
            if (System.currentTimeMillis() > deadline) {
                releaseAll();
                result = Json.obj("followed_ms", ticks * 50, "distance", dist);
                return true;
            }
            ticks++;
            lookAt(p, it[0], it[1] + 1.5, it[2]);
            if (dist > keep) {
                hold("keyUp", 200);
                if (R.b(R.get(p, "horizontalCollision"))) hold("keyJump", 120);
            } else {
                release("keyUp");
            }
            return false;
        }
    }

    /** Which block the crosshair is on, or null. */
    static int[] targetBlock() {
        Object hit = R.get(Agent.mc, "hitResult");
        if (hit == null || !"BLOCK".equals(R.enumName(R.call(hit, "getType")))) return null;
        Object bp = R.call(hit, "getBlockPos");
        return new int[] {R.i(R.call(bp, "getX")), R.i(R.call(bp, "getY")), R.i(R.call(bp, "getZ"))};
    }

    static String blockedBy(int[] t) {
        if (t == null) return "nothing is under the crosshair (too far away?)";
        return "another block is in the way: " + blockJson(blockState(t[0], t[1], t[2])).get("id") + " at " + t[0] + " " + t[1] + " " + t[2];
    }

    static final class UseBlock extends Base {
        final int x, y, z;
        final double ox, oy, oz;
        final boolean sneak;
        int pressedAt = -1;

        UseBlock(Map<String, Object> a) {
            x = num(a, "x", null).intValue();
            y = num(a, "y", null).intValue();
            z = num(a, "z", null).intValue();
            sneak = bool(a, "sneak", false);
            String face = text(a, "face", "");
            double fx = 0.5, fy = 0.5, fz = 0.5;
            if ("up".equals(face) || "top".equals(face)) fy = 0.98;
            else if ("down".equals(face) || "bottom".equals(face)) fy = 0.02;
            else if ("north".equals(face)) fz = 0.02;
            else if ("south".equals(face)) fz = 0.98;
            else if ("west".equals(face)) fx = 0.02;
            else if ("east".equals(face)) fx = 0.98;
            ox = fx;
            oy = fy;
            oz = fz;
        }

        public boolean tick() {
            Object p = player();
            ticks++;
            if (ticks == 1) {
                double[] me = pos(p);
                double d = Math.sqrt(sq(x + 0.5 - me[0]) + sq(y + 0.5 - me[1] - 1.5) + sq(z + 0.5 - me[2]));
                if (d > 5.0) {
                    error = String.format("block is %.1f blocks away, out of reach (walk closer first)", d);
                    return true;
                }
                lookAt(p, x + ox, y + oy, z + oz);
                if (sneak) hold("keyShift", 400);
                return false;
            }
            if (pressedAt < 0) {
                int[] t = targetBlock();
                if (t == null || t[0] != x || t[1] != y || t[2] != z) {
                    if (ticks < 4) return false;
                    releaseAll();
                    error = blockedBy(t);
                    return true;
                }
                press("keyUse");
                pressedAt = ticks;
                return false;
            }
            if (ticks - pressedAt < 4) return false;
            Object screen = R.get(Agent.mc, "screen");
            result = Json.obj("used", blockJson(blockState(x, y, z)).get("id"), "screen_now", screen == null ? null : screenName(screen));
            return true;
        }
    }

    static final class BreakBlock extends Base {
        final int x, y, z;
        final long deadline;
        String startId;
        boolean started;
        int miss;

        BreakBlock(Map<String, Object> a, long timeout) {
            x = num(a, "x", null).intValue();
            y = num(a, "y", null).intValue();
            z = num(a, "z", null).intValue();
            deadline = System.currentTimeMillis() + timeout;
        }

        public boolean tick() {
            Object p = player();
            String id = (String) blockJson(blockState(x, y, z)).get("id");
            ticks++;
            if (startId == null) {
                startId = id;
                if (isAir(id)) {
                    error = "there is no block at " + x + " " + y + " " + z;
                    return true;
                }
                double[] me = pos(p);
                double d = Math.sqrt(sq(x + 0.5 - me[0]) + sq(y + 0.5 - me[1] - 1.5) + sq(z + 0.5 - me[2]));
                if (d > 5.0) {
                    error = String.format("block is %.1f blocks away, out of reach (walk closer first)", d);
                    return true;
                }
                lookAt(p, x + 0.5, y + 0.5, z + 0.5);
                return false;
            }
            if (!id.equals(startId)) {
                releaseAll();
                result = Json.obj("broken", startId, "now", id, "ticks", ticks);
                return true;
            }
            if (System.currentTimeMillis() > deadline) {
                releaseAll();
                error = "block was not broken in time (wrong tool, unbreakable, or protected?)";
                return true;
            }
            lookAt(p, x + 0.5, y + 0.5, z + 0.5);
            int[] t = targetBlock();
            if (t == null || t[0] != x || t[1] != y || t[2] != z) {
                // the crosshair can lag a frame behind; only give up when it stays off
                if (++miss < 4) return false;
                releaseAll();
                error = blockedBy(t);
                return true;
            }
            miss = 0;
            if (!started) {
                // a fresh click starts the swing, holding the button keeps mining
                press("keyAttack");
                started = true;
            }
            hold("keyAttack", 200);
            return false;
        }
    }
}
