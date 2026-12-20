package opencraft.agent;

import java.io.File;
import java.io.FileOutputStream;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.Collection;
import java.util.List;
import java.util.Map;

/**
 * More in-game features in the style of PvP clients: freelook, client-side
 * time and weather, waypoints, and the reach / combo / saturation / item
 * counter / resource pack / target / compass / waypoint HUD modules.
 *
 * {@link #beforeWorld} runs at the start of GameRenderer.renderLevel and
 * {@link #afterWorld} at the start of Gui.render, so a change made for the
 * world picture (the freelook camera) is undone before the next game tick.
 */
final class Extras {
    private Extras() {}

    private static int errors;

    private static void err(String what, Throwable t) {
        if (errors++ < 5) Agent.info("HUD " + what + ": " + t);
    }

    private static Object mc() {
        Object mc = Agent.mc;
        if (mc == null) {
            Object o = R.trySget("net.minecraft.client.Minecraft", "instance");
            mc = o == R.MISSING ? null : o;
        }
        return mc;
    }

    // ------------------------------------------------------- before the world

    static void beforeWorld() {
        try {
            Object mc = mc();
            if (mc == null) return;
            Object level = R.get(mc, "level");
            if (level == null) return;
            Hud.Cfg c = Hud.cfg;
            if (c.enabled) {
                time(level, c.time);
                weather(level, c.weather);
            }
            freelookApply(R.get(mc, "player"));
        } catch (Throwable t) {
            err("world", t);
        }
    }

    private static void time(Object level, String mode) {
        long t;
        if ("day".equals(mode)) t = 1000;
        else if ("noon".equals(mode)) t = 6000;
        else if ("sunset".equals(mode)) t = 12500;
        else if ("night".equals(mode)) t = 14000;
        else if ("midnight".equals(mode)) t = 18000;
        else return;
        Object cur = R.tryCall(level, "getDayTime");
        long base = cur instanceof Number ? ((Number) cur).longValue() / 24000L * 24000L : 0;
        R.tryCall(level, "setDayTime", base + t);
    }

    private static void weather(Object level, String mode) {
        float rain, thunder;
        if ("clear".equals(mode)) { rain = 0; thunder = 0; }
        else if ("rain".equals(mode)) { rain = 1; thunder = 0; }
        else if ("thunder".equals(mode)) { rain = 1; thunder = 1; }
        else return;
        R.set(level, "rainLevel", rain);
        R.set(level, "oRainLevel", rain);
        R.set(level, "thunderLevel", thunder);
        R.set(level, "oThunderLevel", thunder);
    }

    // ---------------------------------------------------------------- freelook

    private static boolean flHeld, flApplied;
    private static float moveYaw, movePitch, freeYaw, freePitch;
    private static Object savedCam;

    private static void setRot(Object p, float yaw, float pitch) {
        R.set(p, "yRot", yaw);
        R.set(p, "yRotO", yaw);
        R.set(p, "xRot", pitch);
        R.set(p, "xRotO", pitch);
    }

    /** The mouse turned the player since the last frame: move the free camera by that much. */
    private static void freelookApply(Object p) {
        if (!flHeld || p == null) return;
        float y = R.f(R.get(p, "yRot")), x = R.f(R.get(p, "xRot"));
        float baseY = flApplied ? freeYaw : moveYaw, baseX = flApplied ? freePitch : movePitch;
        freeYaw += y - baseY;
        freePitch = Math.max(-90, Math.min(90, freePitch + x - baseX));
        setRot(p, freeYaw, freePitch);
        flApplied = true;
    }

    /** Back to the direction the player moves in, before the game ticks again. */
    static void afterWorld(Object p) {
        if (flApplied && p != null) {
            try {
                setRot(p, moveYaw, movePitch);
            } catch (Throwable t) {
                err("freelook", t);
            }
        }
        flApplied = false;
    }

    private static Object camGet(Object opts) {
        Object v = R.tryGet(opts, "thirdPersonView");
        if (v instanceof Integer) return v;
        Object c = R.tryCall(opts, "getCameraType");
        return c == R.MISSING ? null : c;
    }

    private static void camSet(Object opts, Object v) {
        if (v instanceof Integer) R.set(opts, "thirdPersonView", v);
        else if (v != null) R.tryCall(opts, "setCameraType", v);
    }

    private static void camThird(Object opts) {
        if (camGet(opts) instanceof Integer) {
            R.set(opts, "thirdPersonView", 1);
            return;
        }
        Object e = R.trySget("net.minecraft.client.CameraType", "THIRD_PERSON_BACK");
        if (e != R.MISSING && e != null) R.tryCall(opts, "setCameraType", e);
    }

    // ------------------------------------------------------------------- input

    private static long lastHit, reachAt;
    private static double reach = -1;
    private static int combo;
    private static Object lastTarget;
    private static boolean wasHurt;

    static void input(Object mc, Object opts, Object screen, Object player, Hud.Cfg c, long now, boolean free) {
        try {
            boolean want = free && c.freelook && Hud.glfw(false, c.keyFreelook);
            if (want && !flHeld) {
                moveYaw = freeYaw = R.f(R.get(player, "yRot"));
                movePitch = freePitch = R.f(R.get(player, "xRot"));
                savedCam = camGet(opts);
                camThird(opts);
                flHeld = true;
            } else if (!want && flHeld) {
                if (player != null) setRot(player, moveYaw, movePitch);
                camSet(opts, savedCam);
                flHeld = false;
                flApplied = false;
            }
        } catch (Throwable t) {
            err("freelook", t);
            flHeld = false;
        }
        boolean wp = Hud.pressed(c.keyWaypoint);
        if (wp && free) {
            try {
                addWaypoint(mc, player);
            } catch (Throwable t) {
                err("waypoint", t);
            }
        }
        if (player != null) {
            Object ht = R.tryGet(player, "hurtTime");
            boolean hurt = ht instanceof Integer && (Integer) ht > 0;
            if (hurt && !wasHurt) combo = 0;
            wasHurt = hurt;
        }
        if (now - lastHit > 3000) combo = 0;
    }

    /** Left click: if it was on an entity, remember the distance and count the combo. */
    static void leftClick(Object mc, Object player, long now) {
        try {
            Object hit = R.get(mc, "hitResult");
            if (hit == null || player == null || !"ENTITY".equals(R.enumName(R.call(hit, "getType")))) return;
            Object e = R.call(hit, "getEntity");
            Object loc = R.call(hit, "getLocation");
            double[] p = Game.pos(player);
            double eye = R.d(R.call(player, "getEyeHeight"));
            reach = Math.sqrt(Game.sq(R.d(R.get(loc, "x")) - p[0]) + Game.sq(R.d(R.get(loc, "y")) - p[1] - eye) + Game.sq(R.d(R.get(loc, "z")) - p[2]));
            reachAt = now;
            combo = now - lastHit < 3000 ? combo + 1 : 1;
            lastHit = now;
            lastTarget = e;
        } catch (Throwable t) {
            err("reach", t);
        }
    }

    // --------------------------------------------------------------- waypoints

    static final class Wp {
        final String name, world, dim;
        final int x, y, z;

        Wp(String name, String world, String dim, int x, int y, int z) {
            this.name = name;
            this.world = world;
            this.dim = dim;
            this.x = x;
            this.y = y;
            this.z = z;
        }
    }

    private static File wpFile;
    private static long wpStamp = -1;
    static volatile List<Wp> waypoints = new ArrayList<Wp>();

    static void init(File dir) {
        if (dir == null) return;
        wpFile = new File(dir, "waypoints.json");
        reload();
    }

    /** Re-read waypoints.json when it changed (the launcher can rename and delete). */
    @SuppressWarnings("unchecked")
    static void reload() {
        File f = wpFile;
        if (f == null) return;
        long stamp = f.isFile() ? f.lastModified() ^ f.length() : 0;
        if (stamp == wpStamp) return;
        wpStamp = stamp;
        List<Wp> l = new ArrayList<Wp>();
        try {
            if (stamp != 0) {
                Object v = Json.parse(new String(Files.readAllBytes(f.toPath()), Agent.UTF8));
                if (v instanceof List) {
                    for (Object o : (List<Object>) v) {
                        if (!(o instanceof Map)) continue;
                        Map<String, Object> m = (Map<String, Object>) o;
                        l.add(new Wp(String.valueOf(m.get("name")), String.valueOf(m.get("world")), String.valueOf(m.get("dim")),
                                n(m.get("x")), n(m.get("y")), n(m.get("z"))));
                    }
                }
            }
        } catch (Throwable t) {
            Agent.info("waypoints.json: " + t);
        }
        waypoints = l;
    }

    private static int n(Object o) {
        return o instanceof Number ? ((Number) o).intValue() : 0;
    }

    private static synchronized void save(List<Wp> l) {
        if (wpFile == null) return;
        List<Object> out = new ArrayList<Object>();
        for (Wp w : l) out.add(Json.obj("name", w.name, "world", w.world, "dim", w.dim, "x", w.x, "y", w.y, "z", w.z));
        try {
            File tmp = new File(wpFile.getPath() + ".tmp");
            FileOutputStream o = new FileOutputStream(tmp);
            try {
                o.write(Json.write(out).getBytes(Agent.UTF8));
            } finally {
                o.close();
            }
            if (!tmp.renameTo(wpFile)) {
                wpFile.delete();
                tmp.renameTo(wpFile);
            }
            wpStamp = wpFile.lastModified() ^ wpFile.length();
        } catch (Throwable t) {
            Agent.info("waypoints.json: " + t);
        }
    }

    private static String worldKey;
    private static long worldKeyAt;

    /** "server:<address>" or "world:<singleplayer world name>". */
    static String worldKey(Object mc) {
        long now = System.currentTimeMillis();
        if (worldKey != null && now - worldKeyAt < 2000) return worldKey;
        String k = "unknown";
        Object sd = R.tryCall(mc, "getCurrentServer");
        Object ip = sd != R.MISSING && sd != null ? R.tryGet(sd, "ip") : null;
        if (ip instanceof String) {
            k = "server:" + ip;
        } else {
            Object srv = R.tryCall(mc, "getSingleplayerServer");
            if (srv != R.MISSING && srv != null) {
                Object wd = R.tryCall(srv, "getWorldData");
                Object name = wd != R.MISSING && wd != null ? R.tryCall(wd, "getLevelName") : null;
                if (!(name instanceof String)) name = R.tryCall(srv, "getLevelName"); // 1.14 / 1.15
                if (name instanceof String) k = "world:" + name;
            }
        }
        worldKey = k;
        worldKeyAt = now;
        return k;
    }

    private static void addWaypoint(Object mc, Object player) {
        if (player == null) return;
        Object level = R.get(mc, "level");
        if (level == null) return;
        double[] p = Game.pos(player);
        String world = worldKey(mc), dim = Game.dimension(level);
        List<Wp> l = new ArrayList<Wp>(waypoints);
        int n = 1;
        for (Wp w : l) if (w.world.equals(world)) n++;
        String name = Hud.t("Waypoint ", "路径点 ") + n;
        l.add(new Wp(name, world, dim, (int) Math.floor(p[0]), (int) Math.floor(p[1]), (int) Math.floor(p[2])));
        waypoints = l;
        save(l);
        Hud.actionbar(player, Hud.t("Waypoint added: ", "已添加路径点：") + name + " (" + (int) Math.floor(p[0]) + ", " + (int) Math.floor(p[1]) + ", " + (int) Math.floor(p[2]) + ")");
    }

    // ----------------------------------------------------------------- modules

    private static final String[] ARROWS = {"↑", "↗", "→", "↘", "↓", "↙", "←", "↖"};

    static String arrow(double dx, double dz, float yaw) {
        float to = (float) Math.toDegrees(Math.atan2(-dx, dz));
        return ARROWS[((int) Math.round(wrap(to - yaw) / 45.0) + 8) % 8];
    }

    private static float wrap(float d) {
        d %= 360;
        if (d >= 180) d -= 360;
        if (d < -180) d += 360;
        return d;
    }

    private static List<Hud.Line> lines() {
        return new ArrayList<Hud.Line>();
    }

    private static long itemsAt, packsAt;
    private static Hud.Block itemsCache, packsCache;

    static Hud.Block build(String id, Object mc, Object player, int color, long now) {
        if ("reach".equals(id)) {
            return Hud.one(Hud.t("Reach: ", "攻击距离：") + (reach < 0 ? "-" : String.format("%.2f", reach) + Hud.t(" blocks", " 格")), color);
        }
        if ("combo".equals(id)) {
            return Hud.one(combo > 0 ? Hud.t("Combo: ", "连击：") + combo : Hud.t("No combo", "无连击"), color);
        }
        if ("saturation".equals(id)) {
            Object food = R.call(player, "getFoodData");
            float sat = R.f(R.call(food, "getSaturationLevel"));
            return Hud.one(Hud.t("Saturation: ", "饱和度：") + String.format("%.1f", sat), color);
        }
        if ("items".equals(id)) {
            if (now - itemsAt > 300) {
                itemsAt = now;
                itemsCache = items(player, color);
            }
            return itemsCache;
        }
        if ("packs".equals(id)) {
            if (now - packsAt > 2000) {
                packsAt = now;
                packsCache = packs(mc, color);
            }
            return packsCache;
        }
        if ("target".equals(id)) return target(mc, color, now);
        if ("compass".equals(id)) return new Compass(R.f(R.get(player, "yRot")), color);
        if ("waypoints".equals(id)) return waypointList(mc, player, color);
        return null;
    }

    private static Hud.Block items(Object player, int color) {
        Object held = R.call(player, "getMainHandItem");
        if (held == null || R.b(R.call(held, "isEmpty"))) return null;
        String heldId = Game.itemId(R.call(held, "getItem"));
        boolean bow = heldId.endsWith(":bow") || heldId.endsWith(":crossbow");
        Object inv = Game.inventoryOf(player);
        int size = R.i(R.call(inv, "getContainerSize"));
        int total = 0;
        for (int i = 0; i < size; i++) {
            Object st = R.call(inv, "getItem", i);
            if (st == null || R.b(R.call(st, "isEmpty"))) continue;
            String sid = Game.itemId(R.call(st, "getItem"));
            if (bow ? sid.contains("arrow") : sid.equals(heldId)) total += R.i(R.call(st, "getCount"));
        }
        String label = bow ? Hud.t("Arrows", "箭") : Game.str(R.call(held, "getHoverName"));
        return Hud.one(label + Hud.t(": ", "：") + total, bow && total == 0 ? 0xFFFF5555 : color);
    }

    private static Hud.Block packs(Object mc, int color) {
        Object repo = R.tryCall(mc, "getResourcePackRepository");
        if (repo == R.MISSING || repo == null) return null;
        Object sel = R.tryCall(repo, "getSelectedPacks");
        if (!(sel instanceof Collection)) return null;
        List<Hud.Line> l = lines();
        for (Object pack : (Collection<?>) sel) {
            Object pid = R.tryCall(pack, "getId");
            String id = pid instanceof String ? (String) pid : "";
            if (id.equals("vanilla") || id.startsWith("fabric") || id.equals("mod_resources") || id.startsWith("builtin/")) continue;
            String title = Game.str(R.call(pack, "getTitle"));
            l.add(0, new Hud.Line(title, color, null)); // the game lists the top pack last
        }
        if (l.isEmpty()) return null;
        l.add(0, new Hud.Line(Hud.t("Resource packs", "资源包"), 0xFFAAAAAA, null));
        return new Hud.Text(l);
    }

    private static Hud.Block target(Object mc, int color, long now) {
        Object e = null;
        Object hit = R.get(mc, "hitResult");
        if (hit != null && "ENTITY".equals(R.enumName(R.call(hit, "getType")))) e = R.call(hit, "getEntity");
        if (e == null && lastTarget != null && now - lastHit < 3000) e = lastTarget;
        if (e == null || !R.b(R.call(e, "isAlive"))) return null;
        List<Hud.Line> l = lines();
        l.add(new Hud.Line(Game.str(R.call(e, "getDisplayName")), color, null));
        if (R.isA(e, "net.minecraft.world.entity.LivingEntity")) {
            float hp = R.f(R.call(e, "getHealth")), max = R.f(R.call(e, "getMaxHealth"));
            float f = max > 0 ? hp / max : 1;
            int col = f > 0.5 ? 0xFF55FF55 : f > 0.25 ? 0xFFFFFF55 : 0xFFFF5555;
            l.add(new Hud.Line("❤ " + String.format("%.1f / %.1f", hp, max), col, null));
        }
        return new Hud.Text(l);
    }

    private static Hud.Block waypointList(Object mc, Object player, int color) {
        List<Wp> all = waypoints;
        if (all.isEmpty()) return null;
        Object level = R.get(mc, "level");
        if (level == null) return null;
        String world = worldKey(mc), dim = Game.dimension(level);
        double[] p = Game.pos(player);
        float yaw = R.f(R.get(player, "yRot"));
        List<Object[]> near = new ArrayList<Object[]>();
        for (Wp w : all) {
            if (!w.world.equals(world) || !w.dim.equals(dim)) continue;
            double dx = w.x + 0.5 - p[0], dy = w.y - p[1], dz = w.z + 0.5 - p[2];
            near.add(new Object[] {w, Math.sqrt(dx * dx + dy * dy + dz * dz), dx, dz});
        }
        if (near.isEmpty()) return null;
        java.util.Collections.sort(near, new java.util.Comparator<Object[]>() {
            public int compare(Object[] a, Object[] b) {
                return Double.compare((Double) a[1], (Double) b[1]);
            }
        });
        List<Hud.Line> l = lines();
        for (int i = 0; i < Math.min(5, near.size()); i++) {
            Object[] o = near.get(i);
            Wp w = (Wp) o[0];
            double dx = (Double) o[2], dz = (Double) o[3];
            l.add(new Hud.Line(w.name + "  " + arrow(dx, dz, yaw) + " " + Math.round((Double) o[1]) + "m", color, null));
        }
        return new Hud.Text(l);
    }

    /** A compass strip, centred on where the player looks. */
    static final class Compass extends Hud.Block {
        static final String[] EN = {"S", "SW", "W", "NW", "N", "NE", "E", "SE"};
        static final String[] CN = {"南", "西南", "西", "西北", "北", "东北", "东", "东南"};
        final float yaw;
        final int color;

        Compass(float yaw, int color) {
            this.yaw = yaw;
            this.color = color;
            w = 180;
            h = 15;
        }

        void draw(int x, int y, boolean right) {
            if (Hud.cfg.background) Hud.Draw.fill(x, y, x + w, y + h, 0x70000000);
            int cx = x + w / 2;
            float scale = (w / 2f - 8) / 90f;
            for (int a = 0; a < 360; a += 15) {
                float rel = wrap(a - yaw);
                if (Math.abs(rel) > 90) continue;
                int px = cx + Math.round(rel * scale);
                if (a % 45 == 0) {
                    String s = Hud.t(EN[a / 45], CN[a / 45]);
                    boolean main = a % 90 == 0;
                    Hud.Draw.text(s, px - Hud.Draw.width(s) / 2 + 1, y + 4, main ? color : 0xFFAAAAAA);
                } else {
                    Hud.Draw.fill(px, y + h - 4, px + 1, y + h - 1, 0xFFAAAAAA);
                }
            }
            Hud.Draw.fill(cx, y, cx + 1, y + 3, 0xFFFF5555);
        }
    }
}
