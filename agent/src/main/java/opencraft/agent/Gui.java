package opencraft.agent;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;

/**
 * Menus and other screens: list what is clickable, click it, type into it.
 * Clicks go through the screen's own mouse handling, so buttons, lists,
 * check boxes and sliders all react as they do for a real mouse.
 */
final class Gui {
    private Gui() {}

    static final int GLFW_ENTER = 257, GLFW_ESCAPE = 256, GLFW_BACKSPACE = 259, GLFW_TAB = 258,
            GLFW_DELETE = 261, GLFW_RIGHT = 262, GLFW_LEFT = 263, GLFW_DOWN = 264, GLFW_UP = 265;

    static Object screen() {
        return R.get(Agent.mc, "screen");
    }

    static double guiScale() {
        Object win = Game.window();
        return R.d(R.call(win, "getGuiScale"));
    }

    /** Every widget on the screen, depth first, with its position in screenshot pixels. */
    static List<Object[]> widgets(Object screen) {
        List<Object[]> out = new ArrayList<Object[]>();
        collect(screen, out, 0);
        return out;
    }

    private static void collect(Object parent, List<Object[]> out, int depth) {
        if (depth > 4) return;
        Object kids = R.tryCall(parent, "children");
        if (!(kids instanceof List)) return;
        for (Object w : new ArrayList<Object>((List<?>) kids)) {
            if (w == null) continue;
            if (R.isA(w, "net.minecraft.client.gui.components.AbstractWidget")) {
                Object vis = R.tryGet(w, "visible");
                if (vis != R.MISSING && !R.b(vis)) continue;
                out.add(new Object[] {w});
            }
            collect(w, out, depth + 1);
        }
    }

    static int[] bounds(Object w) {
        Object x = R.tryCall(w, "getX");
        if (x == R.MISSING) x = R.get(w, "x");
        Object y = R.tryCall(w, "getY");
        if (y == R.MISSING) y = R.get(w, "y");
        Object wd = R.tryCall(w, "getWidth");
        if (wd == R.MISSING) wd = R.get(w, "width");
        Object ht = R.tryCall(w, "getHeight");
        if (ht == R.MISSING) ht = R.get(w, "height");
        return new int[] {R.i(x), R.i(y), R.i(wd), R.i(ht)};
    }

    static String label(Object w) {
        Object m = R.tryCall(w, "getMessage");
        if (m == R.MISSING || m == null) return "";
        return m instanceof String ? (String) m : Game.str(m);
    }

    static List<Object> describe(Object screen) {
        double s = guiScale();
        List<Object> out = new ArrayList<Object>();
        List<Object[]> ws = widgets(screen);
        for (int i = 0; i < ws.size(); i++) {
            Object w = ws.get(i)[0];
            int[] b = bounds(w);
            Map<String, Object> m = Json.obj("index", i, "type", R.simple(w), "text", label(w));
            Object active = R.tryGet(w, "active");
            if (active != R.MISSING && !R.b(active)) m.put("enabled", false);
            if (R.isA(w, "net.minecraft.client.gui.components.EditBox")) m.put("value", R.call(w, "getValue"));
            m.put("center_px", Json.obj("x", (int) ((b[0] + b[2] / 2.0) * s), "y", (int) ((b[1] + b[3] / 2.0) * s)));
            out.add(m);
        }
        return out;
    }

    static Object find(Object screen, Map<String, Object> a) {
        List<Object[]> ws = widgets(screen);
        if (a.get("index") instanceof Number) {
            int i = ((Number) a.get("index")).intValue();
            if (i < 0 || i >= ws.size()) throw new IllegalArgumentException("no widget with index " + i);
            return ws.get(i)[0];
        }
        String text = Game.text(a, "text", null).trim().toLowerCase();
        Object partial = null;
        for (Object[] o : ws) {
            String l = label(o[0]).trim().toLowerCase();
            if (l.equals(text)) return o[0];
            if (partial == null && !text.isEmpty() && l.contains(text)) partial = o[0];
        }
        if (partial != null) return partial;
        throw new IllegalArgumentException("no widget labelled '" + text + "'; use the screen tool to list them");
    }

    // ------------------------------------------------------------- raw input

    static void click(Object screen, double gx, double gy, int button) {
        Object r = R.tryCall(screen, "mouseClicked", gx, gy, button);
        if (r != R.MISSING) {
            R.tryCall(screen, "mouseReleased", gx, gy, button);
            return;
        }
        // 1.21.9+: input events are records
        Object info = R.make("net.minecraft.client.input.MouseButtonInfo", button, 0);
        Object ev = R.make("net.minecraft.client.input.MouseButtonEvent", gx, gy, info);
        R.call(screen, "mouseClicked", ev, false);
        R.tryCall(screen, "mouseReleased", ev);
    }

    static void key(Object screen, int key) {
        Object r = R.tryCall(screen, "keyPressed", key, 0, 0);
        if (r != R.MISSING) {
            R.tryCall(screen, "keyReleased", key, 0, 0);
            return;
        }
        Object ev = R.make("net.minecraft.client.input.KeyEvent", key, 0, 0);
        R.call(screen, "keyPressed", ev);
        R.tryCall(screen, "keyReleased", ev);
    }

    static void type(Object target, String text) {
        for (int i = 0; i < text.length(); ) {
            int cp = text.codePointAt(i);
            i += Character.charCount(cp);
            Object r = cp <= 0xFFFF ? R.tryCall(target, "charTyped", (char) cp, 0) : R.MISSING;
            if (r == R.MISSING) R.call(target, "charTyped", R.make("net.minecraft.client.input.CharacterEvent", cp, 0));
        }
    }

    // --------------------------------------------------------------- commands

    static Object command(String cmd, Map<String, Object> a) {
        Object screen = screen();
        if ("click_widget".equals(cmd)) {
            need(screen);
            Object w = find(screen, a);
            int[] b = bounds(w);
            String l = label(w);
            click(screen, b[0] + b[2] / 2.0, b[1] + b[3] / 2.0, 0);
            return Json.obj("clicked", l, "screen_now", screen() == null ? null : Game.screenName(screen()));
        }
        if ("click_screen".equals(cmd) || "scroll_screen".equals(cmd)) {
            need(screen);
            double s = guiScale();
            // MCP can return a downscaled screenshot. Widget coordinates from
            // get_screen already use original pixels and need no correction.
            if (a.containsKey("image_width")) {
                double width = Game.num(a, "image_width", null).doubleValue();
                if (!(width > 0)) throw new IllegalArgumentException("image_width must be positive");
                s *= width / R.d(R.call(Game.window(), "getWidth"));
            }
            double x = Game.num(a, "x", null).doubleValue() / s;
            double y = Game.num(a, "y", null).doubleValue() / s;
            if ("scroll_screen".equals(cmd)) {
                double amount = Game.num(a, "amount", null).doubleValue();
                if (R.tryCall(screen, "mouseScrolled", x, y, 0.0, amount) == R.MISSING)
                    R.call(screen, "mouseScrolled", x, y, amount);
            } else {
                int button = "right".equals(Game.text(a, "button", "left")) ? 1 : 0;
                click(screen, x, y, button);
            }
            return Json.obj("screen_now", screen() == null ? null : Game.screenName(screen()));
        }
        if ("type_text".equals(cmd)) {
            need(screen);
            String text = Game.text(a, "text", null);
            if (a.containsKey("index") || a.containsKey("field")) {
                Map<String, Object> q = new java.util.HashMap<String, Object>(a);
                if (a.containsKey("field")) q.put("text", a.get("field"));
                Object w = find(screen, q);
                if (R.isA(w, "net.minecraft.client.gui.components.EditBox")) {
                    R.call(w, "setValue", text);
                    if (Game.bool(a, "enter", false) && screen == screen()) {
                        R.tryCall(screen, "setFocused", w);
                        key(screen, GLFW_ENTER);
                    }
                    return "ok";
                }
                int[] b = bounds(w);
                click(screen, b[0] + b[2] / 2.0, b[1] + b[3] / 2.0, 0);
            }
            type(screen, text);
            if (Game.bool(a, "enter", false)) key(screen, GLFW_ENTER);
            return "ok";
        }
        if ("screen_key".equals(cmd)) {
            need(screen);
            String k = Game.text(a, "key", null).toLowerCase();
            int code;
            if ("enter".equals(k)) code = GLFW_ENTER;
            else if ("escape".equals(k) || "esc".equals(k)) code = GLFW_ESCAPE;
            else if ("backspace".equals(k)) code = GLFW_BACKSPACE;
            else if ("tab".equals(k)) code = GLFW_TAB;
            else if ("delete".equals(k)) code = GLFW_DELETE;
            else if ("up".equals(k)) code = GLFW_UP;
            else if ("down".equals(k)) code = GLFW_DOWN;
            else if ("left".equals(k)) code = GLFW_LEFT;
            else if ("right".equals(k)) code = GLFW_RIGHT;
            else throw new IllegalArgumentException("key must be enter, escape, backspace, tab, delete, up, down, left or right");
            key(screen, code);
            return Json.obj("screen_now", screen() == null ? null : Game.screenName(screen()));
        }
        if ("pause_menu".equals(cmd)) {
            if (screen == null) R.call(Agent.mc, "pauseGame", false);
            return Json.obj("screen_now", screen() == null ? null : Game.screenName(screen()));
        }
        throw new IllegalArgumentException("unknown command " + cmd);
    }

    static void need(Object screen) {
        if (screen == null) throw new IllegalStateException("no screen is open (the player is in the game view)");
    }
}
