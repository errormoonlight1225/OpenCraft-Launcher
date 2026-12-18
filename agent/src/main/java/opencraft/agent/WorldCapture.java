package opencraft.agent;

import java.io.ByteArrayOutputStream;
import java.io.DataOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.RandomAccessFile;
import java.lang.reflect.Method;
import java.text.SimpleDateFormat;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Date;
import java.util.HashMap;
import java.util.IdentityHashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.Callable;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.ThreadFactory;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicReferenceArray;
import java.util.zip.Deflater;
import java.util.zip.DeflaterOutputStream;
import java.util.zip.GZIPOutputStream;

/**
 * World download without a mod loader (1.18 and later): while running, the
 * chunks the client has loaded are copied every few seconds and, when it
 * stops, written as a singleplayer world with void generation around them.
 * Containers keep their items if the player opened them while capturing.
 */
final class WorldCapture {
    private WorldCapture() {}

    static final int F9 = 298;
    static final long RESCAN_MS = 20000;

    static volatile boolean active;
    static volatile String status = "off";
    static volatile String lastSave;
    static String worldName;
    static String serverName;
    static long startedAt;
    static int dataVersion;
    static boolean prevF9;
    static int tickNo;
    static int[] lastTarget;
    static double[] spawn = {0, 64, 0};
    static String spawnDim = "minecraft:overworld";

    /** dimension id -> chunk key -> compressed chunk NBT (zlib) */
    static final Map<String, Map<Long, byte[]>> chunks = new ConcurrentHashMap<String, Map<Long, byte[]>>();
    /** dimension id -> chunk key -> when it was last copied (main thread only) */
    static final Map<String, Map<Long, Long>> copiedAt = new HashMap<String, Map<Long, Long>>();
    /** "dim|x|y|z" -> copies of the item stacks seen in that container (main thread only) */
    static final Map<String, Object[]> containers = new HashMap<String, Object[]>();
    static final AtomicInteger pending = new AtomicInteger();

    static final ExecutorService worker = Executors.newSingleThreadExecutor(new ThreadFactory() {
        public Thread newThread(Runnable r) {
            Thread t = new Thread(r, "OpenCraft Agent world writer");
            t.setDaemon(true);
            t.setPriority(Thread.MIN_PRIORITY);
            return t;
        }
    });

    static boolean supported() {
        return R.clsOrNull("net.minecraft.world.level.chunk.LevelChunkSection") != null
                && R.clsOrNull("net.minecraft.core.Holder") != null;
    }

    static String statusLine() {
        if (!active) return lastSave != null ? "saved to " + lastSave : status;
        return status;
    }

    // ------------------------------------------------------------- commands

    static Object command(String cmd, final Map<String, Object> a) throws Exception {
        if ("worlddl_status".equals(cmd)) {
            return Agent.onMain(new Callable<Object>() {
                public Object call() {
                    return statusJson();
                }
            }, Game.MAIN_TIMEOUT);
        }
        if ("worlddl_start".equals(cmd)) {
            return Agent.onMain(new Callable<Object>() {
                public Object call() {
                    start(Game.text(a, "name", ""));
                    return statusJson();
                }
            }, Game.MAIN_TIMEOUT);
        }
        if ("worlddl_stop".equals(cmd)) {
            Agent.onMain(new Callable<Object>() {
                public Object call() {
                    stop();
                    return null;
                }
            }, 30000);
            // wait for the writer to finish
            for (int i = 0; i < 1200 && (pending.get() > 0 || "saving".equals(status)); i++) Thread.sleep(100);
            return Agent.onMain(new Callable<Object>() {
                public Object call() {
                    return statusJson();
                }
            }, Game.MAIN_TIMEOUT);
        }
        throw new IllegalArgumentException("unknown command " + cmd);
    }

    static Map<String, Object> statusJson() {
        int n = 0;
        for (Map<Long, byte[]> m : chunks.values()) n += m.size();
        Map<String, Object> j = Json.obj("active", active, "status", statusLine(), "chunks", n, "containers", containers.size());
        if (lastSave != null) j.put("last_save", lastSave);
        j.put("supported", supported());
        return j;
    }

    // ------------------------------------------------------------ lifecycle

    static void start(String name) {
        if (!supported()) throw new IllegalStateException("world download needs Minecraft 1.18 or later");
        if (active) return;
        Game.level();
        chunks.clear();
        copiedAt.clear();
        containers.clear();
        lastSave = null;
        dataVersion = dataVersion();
        Object server = R.tryCall(Agent.mc, "getCurrentServer");
        serverName = server != null && server != R.MISSING ? String.valueOf(R.get(server, "ip")) : "Singleplayer";
        String stamp = new SimpleDateFormat("yyyy-MM-dd HH-mm").format(new Date());
        worldName = (name == null || name.trim().isEmpty() ? serverName : name.trim()) + " " + stamp;
        startedAt = System.currentTimeMillis();
        active = true;
        status = "capturing";
        Game.toast(Hud.t("World download started: walk to the areas you want to keep; opened chests are saved with their items. Press F9 to stop and save.", "地图下载已开始：走到想保存的区域，打开过的箱子会连同物品一起保存。按 F9 停止并保存。"));
    }

    static void stop() {
        if (!active) return;
        Object level = R.get(Agent.mc, "level");
        if (level != null) {
            try {
                trackContainers(level);
                scan(level, true);
            } catch (Throwable t) {
                Agent.info("final scan: " + t);
            }
            Object p = R.get(Agent.mc, "player");
            if (p != null) {
                spawn = Game.pos(p);
                spawnDim = Game.dimension(level);
            }
        }
        active = false;
        status = "saving";
        final String name = worldName;
        pending.incrementAndGet();
        worker.submit(new Runnable() {
            public void run() {
                try {
                    File dir = write(name);
                    lastSave = dir.getName();
                    status = "off";
                    Agent.later(new Runnable() {
                        public void run() {
                            try {
                                Game.toast(Hud.t("World saved as the singleplayer world \"" + lastSave + "\".", "地图已保存为单人存档「" + lastSave + "」。"));
                            } catch (Throwable ignored) {
                            }
                        }
                    });
                } catch (Throwable t) {
                    status = "save failed: " + t;
                    Agent.info("save failed: " + t);
                    t.printStackTrace(Agent.log);
                } finally {
                    pending.decrementAndGet();
                }
            }
        });
    }

    /** Called from the agent ticker on the main thread. */
    static void tick() {
        tickNo++;
        if (Agent.flag("worlddl", true)) {
            boolean down = f9Down();
            if (down && !prevF9) {
                try {
                    if (active) stop();
                    else if (R.get(Agent.mc, "player") != null) start("");
                } catch (Throwable t) {
                    try {
                        Game.toast(Hud.t("World download: ", "地图下载：") + t.getMessage());
                    } catch (Throwable ignored) {
                    }
                }
            }
            prevF9 = down;
        }
        if (!active) return;
        Object level = R.get(Agent.mc, "level");
        if (level == null) {
            // left the world: save what we have
            stop();
            return;
        }
        try {
            trackContainers(level);
            if (tickNo % 10 == 0 && pending.get() < 64) scan(level, false);
            if (tickNo % 100 == 0) {
                Object p = R.get(Agent.mc, "player");
                int n = 0;
                for (Map<Long, byte[]> m : chunks.values()) n += m.size();
                if (p != null) R.call(p, "displayClientMessage", Game.component(Hud.t("Downloading world: " + n + " chunks, "
                        + containers.size() + " containers · F9 to stop and save", "地图下载中：" + n + " 个区块，"
                        + containers.size() + " 个容器 · F9 停止并保存")), true);
            }
        } catch (Throwable t) {
            status = "error: " + t;
            Agent.info("capture: " + t);
        }
    }

    static boolean f9Down() {
        try {
            Object win = Game.window();
            Object h = R.tryCall(win, "getWindow");
            if (!(h instanceof Long)) h = R.tryCall(win, "handle");
            if (!(h instanceof Long)) return false;
            Object r = R.trySCall("org.lwjgl.glfw.GLFW", "glfwGetKey", h, F9);
            return r instanceof Integer && (Integer) r == 1;
        } catch (Throwable t) {
            return false;
        }
    }

    static int dataVersion() {
        Object v = R.scall("net.minecraft.SharedConstants", "getCurrentVersion");
        Object dv = R.tryCall(v, "getDataVersion");
        if (dv == R.MISSING) dv = R.tryCall(v, "dataVersion");
        if (dv != R.MISSING) {
            Object n = R.tryCall(dv, "getVersion");
            if (n == R.MISSING) n = R.tryCall(dv, "version");
            if (n instanceof Integer) return (Integer) n;
        }
        Object n = R.tryCall(v, "getWorldVersion");
        if (n instanceof Integer) return (Integer) n;
        throw new IllegalStateException("cannot read the data version");
    }

    // ----------------------------------------------------------- containers

    static String posKey(String dim, int x, int y, int z) {
        return dim + "|" + x + "|" + y + "|" + z;
    }

    static void trackContainers(Object level) {
        Object screen = R.get(Agent.mc, "screen");
        Object p = R.get(Agent.mc, "player");
        if (p == null) return;
        if (screen == null) {
            lastTarget = Game.targetBlock();
            return;
        }
        if (lastTarget == null) return;
        Object menu = R.get(p, "containerMenu");
        if (menu == null || menu == R.tryGet(p, "inventoryMenu")) return;
        Class<?> inv = R.clsOrNull("net.minecraft.world.entity.player.Inventory");
        List<?> slots = (List<?>) R.get(menu, "slots");
        List<Object> items = new ArrayList<Object>();
        for (Object slot : slots) {
            Object c = R.get(slot, "container");
            if (inv != null && inv.isInstance(c)) continue;
            items.add(R.call(R.call(slot, "getItem"), "copy"));
        }
        if (items.isEmpty()) return;
        String dim = Game.dimension(level);
        int x = lastTarget[0], y = lastTarget[1], z = lastTarget[2];
        Map<String, Object> st = Game.blockJson(Game.blockState(x, y, z));
        String props = (String) st.get("properties");
        String type = prop(props, "type");
        if (items.size() == 54 && ("left".equals(type) || "right".equals(type))) {
            // A double chest: the first 27 slots belong to the right half.
            int[] other = neighbour(x, y, z, prop(props, "facing"), type);
            int[] right = "right".equals(type) ? new int[] {x, y, z} : other;
            int[] left = "right".equals(type) ? other : new int[] {x, y, z};
            putContainer(dim, right, items.subList(0, 27).toArray());
            putContainer(dim, left, items.subList(27, 54).toArray());
        } else {
            putContainer(dim, lastTarget, items.toArray());
        }
    }

    static void putContainer(String dim, int[] pos, Object[] items) {
        String k = posKey(dim, pos[0], pos[1], pos[2]);
        Object[] old = containers.get(k);
        containers.put(k, items);
        boolean changed = old == null || old.length != items.length;
        for (int i = 0; !changed && i < items.length; i++) changed = !String.valueOf(items[i]).equals(String.valueOf(old[i]));
        if (changed) markDirty(dim, pos[0] >> 4, pos[2] >> 4);
    }

    static void markDirty(String dim, int cx, int cz) {
        Map<Long, Long> m = copiedAt.get(dim);
        if (m != null) m.remove(key(cx, cz));
    }

    static String prop(String props, String name) {
        if (props == null) return null;
        for (String kv : props.split(",")) {
            int e = kv.indexOf('=');
            if (e > 0 && kv.substring(0, e).equals(name)) return kv.substring(e + 1);
        }
        return null;
    }

    /** The other half of a double chest (ChestBlock.getConnectedDirection). */
    static int[] neighbour(int x, int y, int z, String facing, String type) {
        String[] order = {"north", "east", "south", "west"};
        int i = Arrays.asList(order).indexOf(facing);
        if (i < 0) i = 0;
        String dir = "left".equals(type) ? order[(i + 1) % 4] : order[(i + 3) % 4];
        if ("north".equals(dir)) return new int[] {x, y, z - 1};
        if ("south".equals(dir)) return new int[] {x, y, z + 1};
        if ("east".equals(dir)) return new int[] {x + 1, y, z};
        return new int[] {x - 1, y, z};
    }

    // ------------------------------------------------------------- scanning

    static long key(int cx, int cz) {
        return ((long) cx << 32) | (cz & 0xffffffffL);
    }

    static void scan(Object level, boolean all) throws Exception {
        String dim = Game.dimension(level);
        Map<Long, Long> seen = copiedAt.get(dim);
        if (seen == null) {
            seen = new HashMap<Long, Long>();
            copiedAt.put(dim, seen);
        }
        Object storage = R.get(R.call(level, "getChunkSource"), "storage");
        AtomicReferenceArray<?> arr = (AtomicReferenceArray<?>) R.get(storage, "chunks");
        long now = System.currentTimeMillis();
        long budget = System.nanoTime() + (all ? 3000000000L : 8000000L);
        for (int i = 0; i < arr.length(); i++) {
            Object chunk = arr.get(i);
            if (chunk == null) continue;
            Object pos = R.call(chunk, "getPos");
            int cx = R.i(R.get(pos, "x")), cz = R.i(R.get(pos, "z"));
            long k = key(cx, cz);
            Long at = seen.get(k);
            if (at != null && now - at < RESCAN_MS && !all) continue;
            if (System.nanoTime() > budget) break;
            final Snapshot s = snapshot(level, dim, chunk, cx, cz);
            seen.put(k, now);
            pending.incrementAndGet();
            worker.submit(new Runnable() {
                public void run() {
                    try {
                        byte[] nbt = encode(s);
                        Map<Long, byte[]> m = chunks.get(s.dim);
                        if (m == null) {
                            m = new ConcurrentHashMap<Long, byte[]>();
                            chunks.put(s.dim, m);
                        }
                        m.put(key(s.cx, s.cz), nbt);
                    } catch (Throwable t) {
                        Agent.info("encode " + s.cx + "," + s.cz + ": " + t);
                    } finally {
                        pending.decrementAndGet();
                    }
                }
            });
        }
    }

    static final class Snapshot {
        String dim;
        int cx, cz, minSection;
        Object[] sectionRefs;
        List<byte[]> blockEntities = new ArrayList<byte[]>();
    }

    static Method mGetState, mOnlyAir, mBiome;
    static final Integer[] SMALL = new Integer[16];

    static {
        for (int i = 0; i < 16; i++) SMALL[i] = i;
    }

    static Snapshot snapshot(Object level, String dim, Object chunk, int cx, int cz) throws Exception {
        Snapshot s = new Snapshot();
        s.dim = dim;
        s.cx = cx;
        s.cz = cz;
        s.minSection = minSection(chunk);
        // Block and biome data are read on the writer thread: section reads
        // do not lock and the palettes are swapped atomically on resize.
        s.sectionRefs = ((Object[]) R.call(chunk, "getSections")).clone();
        // block entities, with the items of containers the player opened
        Map<?, ?> bes = (Map<?, ?>) R.call(chunk, "getBlockEntities");
        Object registries = null;
        for (Object be : new ArrayList<Object>(bes.values())) {
            try {
                Object bp = R.call(be, "getBlockPos");
                int x = R.i(R.call(bp, "getX")), y = R.i(R.call(bp, "getY")), z = R.i(R.call(bp, "getZ"));
                Object[] items = containers.get(posKey(dim, x, y, z));
                if (items != null && R.isA(be, "net.minecraft.world.Container")) {
                    int size = R.i(R.call(be, "getContainerSize"));
                    for (int i = 0; i < Math.min(size, items.length); i++) R.call(be, "setItem", i, R.call(items[i], "copy"));
                }
                Object tag = R.tryCall(be, "saveWithFullMetadata");
                if (tag == R.MISSING) {
                    if (registries == null) registries = R.call(level, "registryAccess");
                    tag = R.call(be, "saveWithFullMetadata", registries);
                }
                s.blockEntities.add(payload(tag));
            } catch (Throwable t) {
                Agent.info("block entity: " + t);
            }
        }
        return s;
    }

    static int minSection(Object chunk) {
        Object v = R.tryCall(chunk, "getMinSectionY");
        if (v == R.MISSING) v = R.tryCall(chunk, "getMinSection");
        if (v instanceof Integer) return (Integer) v;
        v = R.tryCall(chunk, "getMinY");
        if (v == R.MISSING) v = R.tryCall(chunk, "getMinBuildHeight");
        return R.i(v) >> 4;
    }

    /** The game's own NBT encoding of a compound, minus the root type and name. */
    static byte[] payload(Object compoundTag) throws IOException {
        ByteArrayOutputStream bytes = new ByteArrayOutputStream(512);
        DataOutputStream out = new DataOutputStream(bytes);
        R.scall("net.minecraft.nbt.NbtIo", "write", compoundTag, out);
        out.flush();
        byte[] all = bytes.toByteArray();
        // type (1) + empty name (2)
        return Arrays.copyOfRange(all, 3, all.length);
    }

    // ------------------------------------------------------------- encoding

    /** BlockState -> palette entry; only touched on the writer thread. */
    static final Map<Object, Map<String, Object>> paletteEntries = new IdentityHashMap<Object, Map<String, Object>>();
    static final Map<Object, String> biomeIds = new IdentityHashMap<Object, String>();

    static Map<String, Object> paletteEntry(Object state) {
        Map<String, Object> e = paletteEntries.get(state);
        if (e != null) return e;
        Map<String, Object> j = Game.blockJson(state);
        e = new LinkedHashMap<String, Object>();
        e.put("Name", j.get("id"));
        String props = (String) j.get("properties");
        if (props != null) {
            Map<String, Object> p = new LinkedHashMap<String, Object>();
            for (String kv : props.split(",")) {
                int eq = kv.indexOf('=');
                if (eq > 0) p.put(kv.substring(0, eq), kv.substring(eq + 1));
            }
            e.put("Properties", p);
        }
        paletteEntries.put(state, e);
        return e;
    }

    static String biomeId(Object holder) {
        String id = biomeIds.get(holder);
        if (id != null) return id;
        id = "minecraft:plains";
        Object k = R.tryCall(holder, "unwrapKey");
        if (k instanceof java.util.Optional && ((java.util.Optional<?>) k).isPresent()) id = Game.keyId(((java.util.Optional<?>) k).get());
        biomeIds.put(holder, id);
        return id;
    }

    static int ceilLog2(int n) {
        return 32 - Integer.numberOfLeadingZeros(n - 1);
    }

    /** Values never straddle two longs (the 1.16+ layout). */
    static long[] pack(int[] values, int bits) {
        int perLong = 64 / bits;
        long[] out = new long[(values.length + perLong - 1) / perLong];
        long mask = (1L << bits) - 1;
        for (int i = 0; i < values.length; i++) out[i / perLong] |= (values[i] & mask) << ((i % perLong) * bits);
        return out;
    }

    static List<Object[]> readSections(Snapshot s) throws Exception {
        List<Object[]> out = new ArrayList<Object[]>();
        for (int si = 0; si < s.sectionRefs.length; si++) {
            Object sec = s.sectionRefs[si];
            if (sec == null) continue;
            if (mGetState == null) {
                mGetState = R.find(sec, "getBlockState", 0, 0, 0);
                mOnlyAir = R.find(sec, "hasOnlyAir");
                mBiome = R.find(sec, "getNoiseBiome", 0, 0, 0);
                if (mGetState == null || mBiome == null) throw new R.Missing("LevelChunkSection accessors");
            }
            Object[] biomes = new Object[64];
            for (int y = 0; y < 4; y++)
                for (int z = 0; z < 4; z++)
                    for (int x = 0; x < 4; x++) biomes[(y * 4 + z) * 4 + x] = mBiome.invoke(sec, SMALL[x], SMALL[y], SMALL[z]);
            Object[] states = null;
            boolean empty = mOnlyAir != null && Boolean.TRUE.equals(mOnlyAir.invoke(sec));
            if (!empty) {
                states = new Object[4096];
                for (int y = 0; y < 16; y++)
                    for (int z = 0; z < 16; z++)
                        for (int x = 0; x < 16; x++) states[(y * 16 + z) * 16 + x] = mGetState.invoke(sec, SMALL[x], SMALL[y], SMALL[z]);
            }
            out.add(new Object[] {s.minSection + si, states, biomes});
        }
        return out;
    }

    static byte[] encode(Snapshot s) throws Exception {
        List<Object> sections = new ArrayList<Object>();
        for (Object[] sec : readSections(s)) {
            Map<String, Object> m = new LinkedHashMap<String, Object>();
            m.put("Y", (byte) (int) (Integer) sec[0]);
            Object[] states = (Object[]) sec[1];
            Map<String, Object> bs = new LinkedHashMap<String, Object>();
            List<Object> palette = new ArrayList<Object>();
            if (states == null) {
                Map<String, Object> air = new LinkedHashMap<String, Object>();
                air.put("Name", "minecraft:air");
                palette.add(air);
            } else {
                IdentityHashMap<Object, Integer> index = new IdentityHashMap<Object, Integer>();
                int[] ids = new int[4096];
                for (int i = 0; i < 4096; i++) {
                    Integer id = index.get(states[i]);
                    if (id == null) {
                        id = index.size();
                        index.put(states[i], id);
                        palette.add(paletteEntry(states[i]));
                    }
                    ids[i] = id;
                }
                if (palette.size() > 1) bs.put("data", pack(ids, Math.max(4, ceilLog2(palette.size()))));
            }
            bs.put("palette", palette);
            m.put("block_states", bs);
            Object[] biomes = (Object[]) sec[2];
            List<Object> bpal = new ArrayList<Object>();
            Map<String, Integer> bidx = new HashMap<String, Integer>();
            int[] bids = new int[64];
            for (int i = 0; i < 64; i++) {
                String id = biomeId(biomes[i]);
                Integer n = bidx.get(id);
                if (n == null) {
                    n = bidx.size();
                    bidx.put(id, n);
                    bpal.add(id);
                }
                bids[i] = n;
            }
            Map<String, Object> bm = new LinkedHashMap<String, Object>();
            bm.put("palette", bpal);
            if (bpal.size() > 1) bm.put("data", pack(bids, ceilLog2(bpal.size())));
            m.put("biomes", bm);
            sections.add(m);
        }
        List<Object> bes = new ArrayList<Object>();
        for (byte[] b : s.blockEntities) bes.add(new Nbt.Raw(b));
        Map<String, Object> root = new LinkedHashMap<String, Object>();
        root.put("DataVersion", dataVersion);
        root.put("xPos", s.cx);
        root.put("zPos", s.cz);
        root.put("yPos", s.minSection);
        root.put("Status", "minecraft:full");
        root.put("LastUpdate", 0L);
        root.put("InhabitedTime", 0L);
        root.put("isLightOn", (byte) 0);
        root.put("sections", sections);
        root.put("block_entities", bes);
        root.put("Heightmaps", new LinkedHashMap<String, Object>());
        Map<String, Object> structures = new LinkedHashMap<String, Object>();
        structures.put("References", new LinkedHashMap<String, Object>());
        structures.put("starts", new LinkedHashMap<String, Object>());
        root.put("structures", structures);
        byte[] raw = Nbt.root(root);
        ByteArrayOutputStream z = new ByteArrayOutputStream(raw.length / 4 + 64);
        DeflaterOutputStream dz = new DeflaterOutputStream(z, new Deflater(6));
        dz.write(raw);
        dz.close();
        return z.toByteArray();
    }

    // -------------------------------------------------------------- writing

    static File savesDir() {
        String g = Agent.str("gameDir");
        File game = g != null ? new File(g) : (File) R.get(Agent.mc, "gameDirectory");
        return new File(game, "saves");
    }

    static String safe(String s) {
        String t = s.replaceAll("[\\\\/:*?\"<>|]", "_").trim();
        return t.isEmpty() ? "OpenCraft World" : t;
    }

    static File regionDir(File world, String dim) {
        if ("minecraft:overworld".equals(dim)) return new File(world, "region");
        if ("minecraft:the_nether".equals(dim)) return new File(world, "DIM-1/region");
        if ("minecraft:the_end".equals(dim)) return new File(world, "DIM1/region");
        int c = dim.indexOf(':');
        String ns = c > 0 ? dim.substring(0, c) : "minecraft";
        String path = c > 0 ? dim.substring(c + 1) : dim;
        return new File(world, "dimensions/" + ns + "/" + path + "/region");
    }

    static File write(String name) throws IOException {
        File saves = savesDir();
        String base = safe(name);
        File world = new File(saves, base);
        for (int i = 2; world.exists(); i++) world = new File(saves, base + " (" + i + ")");
        world.mkdirs();
        for (Map.Entry<String, Map<Long, byte[]>> d : chunks.entrySet()) {
            File dir = regionDir(world, d.getKey());
            dir.mkdirs();
            Map<Long, Map<Integer, byte[]>> regions = new HashMap<Long, Map<Integer, byte[]>>();
            for (Map.Entry<Long, byte[]> c : d.getValue().entrySet()) {
                int cx = (int) (c.getKey() >> 32), cz = (int) (long) c.getKey();
                long rk = key(cx >> 5, cz >> 5);
                Map<Integer, byte[]> r = regions.get(rk);
                if (r == null) {
                    r = new HashMap<Integer, byte[]>();
                    regions.put(rk, r);
                }
                r.put((cx & 31) + (cz & 31) * 32, c.getValue());
            }
            for (Map.Entry<Long, Map<Integer, byte[]>> r : regions.entrySet()) {
                int rx = (int) (r.getKey() >> 32), rz = (int) (long) r.getKey();
                writeRegion(new File(dir, "r." + rx + "." + rz + ".mca"), r.getValue());
            }
        }
        writeLevelDat(world, world.getName());
        return world;
    }

    static void writeRegion(File f, Map<Integer, byte[]> chunksByIndex) throws IOException {
        int[] offsets = new int[1024];
        int[] stamps = new int[1024];
        int sector = 2;
        ByteArrayOutputStream body = new ByteArrayOutputStream();
        DataOutputStream out = new DataOutputStream(body);
        int now = (int) (System.currentTimeMillis() / 1000);
        for (int i = 0; i < 1024; i++) {
            byte[] data = chunksByIndex.get(i);
            if (data == null) continue;
            int len = data.length + 1;
            int sectors = (len + 4 + 4095) / 4096;
            if (sectors >= 256) {
                Agent.info("chunk too large for a region sector, skipped");
                continue;
            }
            out.writeInt(len);
            out.writeByte(2);
            out.write(data);
            out.write(new byte[sectors * 4096 - (len + 4)]);
            offsets[i] = (sector << 8) | sectors;
            stamps[i] = now;
            sector += sectors;
        }
        out.flush();
        RandomAccessFile raf = new RandomAccessFile(f, "rw");
        try {
            raf.setLength(0);
            for (int o : offsets) raf.writeInt(o);
            for (int t : stamps) raf.writeInt(t);
            raf.write(body.toByteArray());
        } finally {
            raf.close();
        }
    }

    static Map<String, Object> voidGenerator() {
        Map<String, Object> settings = new LinkedHashMap<String, Object>();
        settings.put("layers", new ArrayList<Object>());
        settings.put("biome", "minecraft:the_void");
        settings.put("features", (byte) 0);
        settings.put("lakes", (byte) 0);
        settings.put("structure_overrides", new ArrayList<Object>());
        // 1.18 still wants the old structure settings block
        Map<String, Object> old = new LinkedHashMap<String, Object>();
        old.put("structures", new LinkedHashMap<String, Object>());
        settings.put("structures", old);
        Map<String, Object> gen = new LinkedHashMap<String, Object>();
        gen.put("type", "minecraft:flat");
        gen.put("settings", settings);
        return gen;
    }

    static Map<String, Object> dimension(String type) {
        Map<String, Object> d = new LinkedHashMap<String, Object>();
        d.put("type", type);
        d.put("generator", voidGenerator());
        return d;
    }

    static Map<String, Object> vanilla(String type, String settings, String biomeSource, String preset) {
        Map<String, Object> bs = new LinkedHashMap<String, Object>();
        bs.put("type", biomeSource);
        if (preset != null) bs.put("preset", preset);
        bs.put("seed", 0L); // 1.18
        Map<String, Object> gen = new LinkedHashMap<String, Object>();
        gen.put("type", "minecraft:noise");
        gen.put("settings", settings);
        gen.put("biome_source", bs);
        gen.put("seed", 0L); // 1.18
        Map<String, Object> d = new LinkedHashMap<String, Object>();
        d.put("type", type);
        d.put("generator", gen);
        return d;
    }

    static void writeLevelDat(File world, String levelName) throws IOException {
        Map<String, Object> data = new LinkedHashMap<String, Object>();
        data.put("DataVersion", dataVersion);
        data.put("version", 19133);
        data.put("LevelName", levelName);
        data.put("GameType", 1);
        data.put("allowCommands", (byte) 1);
        data.put("Difficulty", (byte) 0);
        data.put("hardcore", (byte) 0);
        data.put("initialized", (byte) 1);
        data.put("raining", (byte) 0);
        data.put("thundering", (byte) 0);
        data.put("DayTime", 6000L);
        data.put("Time", 6000L);
        data.put("LastPlayed", System.currentTimeMillis());
        data.put("WasModded", (byte) 0);
        int sx = (int) Math.floor(spawn[0]), sy = (int) Math.floor(spawn[1]), sz = (int) Math.floor(spawn[2]);
        if (!"minecraft:overworld".equals(spawnDim)) {
            sx = 0;
            sy = 100;
            sz = 0;
        }
        data.put("SpawnX", sx);
        data.put("SpawnY", sy);
        data.put("SpawnZ", sz);
        data.put("SpawnAngle", 0f);
        Map<String, Object> sp = new LinkedHashMap<String, Object>();
        sp.put("dimension", "minecraft:overworld");
        sp.put("pos", new int[] {sx, sy, sz});
        sp.put("yaw", 0f);
        sp.put("pitch", 0f);
        data.put("spawn", sp);
        Map<String, Object> version = new LinkedHashMap<String, Object>();
        version.put("Id", dataVersion);
        version.put("Name", Agent.str("version") != null ? Agent.str("version") : "unknown");
        version.put("Series", "main");
        version.put("Snapshot", (byte) 0);
        data.put("Version", version);
        Map<String, Object> dims = new LinkedHashMap<String, Object>();
        // Overworld: void around the saved chunks. Nether and End keep the
        // vanilla generators; anything else marks the world "experimental".
        dims.put("minecraft:overworld", dimension("minecraft:overworld"));
        dims.put("minecraft:the_nether", vanilla("minecraft:the_nether", "minecraft:nether", "minecraft:multi_noise", "minecraft:nether"));
        dims.put("minecraft:the_end", vanilla("minecraft:the_end", "minecraft:end", "minecraft:the_end", null));
        Map<String, Object> wgs = new LinkedHashMap<String, Object>();
        wgs.put("seed", 0L);
        wgs.put("generate_features", (byte) 0);
        wgs.put("bonus_chest", (byte) 0);
        wgs.put("dimensions", dims);
        data.put("WorldGenSettings", wgs);
        Map<String, Object> packs = new LinkedHashMap<String, Object>();
        List<Object> enabled = new ArrayList<Object>();
        enabled.add("vanilla");
        packs.put("Enabled", enabled);
        packs.put("Disabled", new ArrayList<Object>());
        data.put("DataPacks", packs);
        Map<String, Object> rules = new LinkedHashMap<String, Object>();
        rules.put("doDaylightCycle", "false");
        rules.put("doWeatherCycle", "false");
        rules.put("doMobSpawning", "false");
        rules.put("randomTickSpeed", "0");
        data.put("GameRules", rules);
        List<Object> brands = new ArrayList<Object>();
        brands.add("vanilla");
        data.put("ServerBrands", brands);
        Map<String, Object> root = new LinkedHashMap<String, Object>();
        root.put("Data", data);
        byte[] raw = Nbt.root(root);
        GZIPOutputStream gz = new GZIPOutputStream(new FileOutputStream(new File(world, "level.dat")));
        try {
            gz.write(raw);
        } finally {
            gz.close();
        }
        FileOutputStream note = new FileOutputStream(new File(world, "opencraft-download.txt"));
        try {
            note.write(("Saved by OpenCraft Agent from " + serverName + " on " + new Date(startedAt) + "\n").getBytes(Agent.UTF8));
        } finally {
            note.close();
        }
    }
}
