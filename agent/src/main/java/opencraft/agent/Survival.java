package opencraft.agent;

import java.lang.ref.WeakReference;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;

/** Render-thread only. A connection survives respawn and dimension changes.
 * Never retain a player/world or write death locations to disk or chat. */
final class Survival {
    private WeakReference<Object> connection = new WeakReference<Object>(null);
    private WeakReference<Object> lastPlayer = new WeakReference<Object>(null);
    private long started, diedAt, hurtAt;
    private boolean dead;
    private float previous = Float.NaN, damage;
    int deaths, x, y, z;
    String dimension, cause;

    void sample(Object mc, Object player, Object screen, long now) {
        Object conn = R.tryGet(player, "connection");
        if (conn == R.MISSING || conn == null) conn = R.tryCall(mc, "getConnection");
        if (conn == null || conn == R.MISSING) conn = player;
        if (connection.get() != conn) {
            connection = new WeakReference<Object>(conn);
            started = now;
            deaths = 0;
            dead = false;
            dimension = cause = null;
            previous = Float.NaN;
            damage = 0;
        }
        if (lastPlayer.get() != player) {
            lastPlayer = new WeakReference<Object>(player);
            previous = Float.NaN;
            damage = 0;
        }
        Object health = R.tryCall(player, "getHealth");
        if (!(health instanceof Number)) return;
        float hp = R.f(health);
        if (hp < previous) {
            hurtAt = now;
            damage = previous - hp;
        }
        boolean deathScreen = hp <= 0 && screen != null && "DeathScreen".equals(R.simple(screen));
        // A newly constructed player can briefly report zero health before sync.
        if (hp > 0) dead = false;
        if (hp <= 0 && !dead && (previous > 0 || deathScreen)) {
            double[] p = Game.pos(player);
            dimension = Game.dimension(R.get(mc, "level"));
            x = (int) Math.floor(p[0]);
            y = (int) Math.floor(p[1]);
            z = (int) Math.floor(p[2]);
            dead = true;
            deaths++;
            diedAt = now;
            cause = null;
        }
        previous = hp;
        // The server-provided message can arrive a frame later. Keep its language.
        if (deathScreen && cause == null) {
            Object msg = R.tryGet(screen, "causeOfDeath");
            if (msg != null && msg != R.MISSING) {
                String s = Game.str(msg);
                if (s != null) {
                    int end = s.offsetByCodePoints(0, Math.min(36, s.codePointCount(0, s.length())));
                    cause = (end < s.length() ? s.substring(0, end) + "…" : s).replace('\n', ' ').replace('\r', ' ');
                }
            }
        }
    }

    static String elapsed(long ms) {
        long s = Math.max(0, ms / 1000);
        return padded(s / 3600) + ":" + padded(s / 60 % 60) + ":" + padded(s % 60);
    }

    private static String padded(long value) {
        return value < 10 ? "0" + value : Long.toString(value);
    }

    static final class Health extends Hud.Text {
        final float fraction;

        Health(String label, int color, float fraction) {
            super(java.util.Collections.singletonList(new Hud.Line(label, color, null)));
            this.fraction = Math.max(0, Math.min(1, fraction));
            h += 4;
        }

        @Override void draw(int x, int y, boolean right) {
            super.draw(x, y, right);
            int left = x + Hud.PAD, top = y + h - 5;
            int width = w - Hud.PAD * 2;
            Hud.Draw.fill(left, top, left + width, top + 2, 0x66596A7D);
            if (fraction > 0) Hud.Draw.fill(left, top, left + Math.max(1, Math.round(width * fraction)),
                    top + 2, fraction <= 0.25f ? 0xFFFF6868 : 0xFF5AE3BB);
        }
    }

    Hud.Block build(String id, Object mc, Object player, int color, long now) {
        if ("session".equals(id)) {
            return Hud.one(Hud.t("Session  ", "本次游戏  ") + elapsed(now - started)
                    + Hud.t("  Deaths: ", "  死亡：") + deaths, color);
        }
        if ("health".equals(id) && !Float.isNaN(previous)) {
            float max = R.f(R.call(player, "getMaxHealth"));
            String delta = damage > 0 && now - hurtAt < 2000 ? String.format(Locale.ROOT, "  −%.1f", damage) : "";
            return new Health(Hud.t("HP  ", "生命  ") + String.format(Locale.ROOT, "%.1f / %.1f", previous, max) + delta,
                    previous <= max * 0.25f ? 0xFFFF6868 : color, previous / Math.max(1, max));
        }
        if ("death".equals(id) && dimension != null) {
            List<Hud.Line> lines = new ArrayList<Hud.Line>();
            lines.add(new Hud.Line(Hud.t("Last death  ", "上次死亡  ") + elapsed(now - diedAt), 0xFFFF9076, null));
            String location = x + " / " + y + " / " + z;
            if ("unknown".equals(dimension) || !dimension.equals(Game.dimension(R.get(mc, "level")))) {
                location += "  " + dimension.replace("minecraft:", "");
            } else {
                double[] p = Game.pos(player);
                double dx = x + 0.5 - p[0], dy = y - p[1], dz = z + 0.5 - p[2];
                long distance = Math.round(Math.sqrt(dx * dx + dy * dy + dz * dz));
                if (distance <= 2) location += Hud.t("  Here", "  已到达");
                else if (dx * dx + dz * dz < 4) location += (dy > 0 ? Hud.t("  Above ", "  上方 ") : Hud.t("  Below ", "  下方 ")) + distance + "m";
                else location += "  " + Extras.arrow(dx, dz, R.f(R.get(player, "yRot"))) + " " + distance + "m";
            }
            lines.add(new Hud.Line(location, color, null));
            if (cause != null && !cause.isEmpty()) lines.add(new Hud.Line(cause, color, null));
            return new Hud.Text(lines);
        }
        return null;
    }
}
