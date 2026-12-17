package opencraft.agent;

import java.io.BufferedReader;
import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.InputStreamReader;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/**
 * Mojang's official obfuscation map (ProGuard format, "client_mappings" in the
 * version JSON, published for 1.14.4 and later). Code in the agent is written
 * against the readable Mojang names; this table turns them into the names the
 * running game uses. From 26.1 the game ships unobfuscated, so the table is
 * empty and every name maps to itself.
 */
final class Mappings {
    static final class Method {
        final String name, obf;
        final String[] params; // readable type names: int, java.lang.String, net.minecraft.core.BlockPos, ...

        Method(String name, String obf, String[] params) {
            this.name = name;
            this.obf = obf;
            this.params = params;
        }
    }

    static final class Cls {
        final String named, obf;
        final Map<String, String> fields = new HashMap<String, String>();
        final Map<String, String> fieldsByObf = new HashMap<String, String>();
        final Map<String, List<Method>> methods = new HashMap<String, List<Method>>();

        Cls(String named, String obf) {
            this.named = named;
            this.obf = obf;
        }
    }

    final Map<String, Cls> byNamed = new HashMap<String, Cls>();
    final Map<String, Cls> byObf = new HashMap<String, Cls>();

    boolean identity() {
        return byNamed.isEmpty();
    }

    static Mappings load(String path) throws IOException {
        Mappings m = new Mappings();
        if (path == null || path.isEmpty() || !new File(path).isFile()) return m;
        BufferedReader r = new BufferedReader(new InputStreamReader(new FileInputStream(path), "UTF-8"), 1 << 16);
        try {
            Cls cur = null;
            String line;
            while ((line = r.readLine()) != null) {
                if (line.isEmpty() || line.charAt(0) == '#') continue;
                if (line.charAt(0) != ' ') {
                    // net.minecraft.client.Minecraft -> fgo:
                    int a = line.indexOf(" -> ");
                    if (a < 0 || !line.endsWith(":")) { cur = null; continue; }
                    cur = new Cls(line.substring(0, a), line.substring(a + 4, line.length() - 1));
                    m.byNamed.put(cur.named, cur);
                    m.byObf.put(cur.obf, cur);
                    continue;
                }
                if (cur == null) continue;
                String t = line.trim();
                int arrow = t.lastIndexOf(" -> ");
                if (arrow < 0) continue;
                String obf = t.substring(arrow + 4);
                String left = t.substring(0, arrow);
                int paren = left.indexOf('(');
                if (paren < 0) {
                    // field: type name
                    int sp = left.lastIndexOf(' ');
                    if (sp < 0) continue;
                    String name = left.substring(sp + 1);
                    cur.fields.put(name, obf);
                    cur.fieldsByObf.put(obf, name);
                    continue;
                }
                // method: [a:b:]ret name(params)[:x:y]
                int close = left.indexOf(')', paren);
                if (close < 0) continue;
                String head = left.substring(0, paren);
                // strip leading line numbers "12:34:"
                while (!head.isEmpty() && Character.isDigit(head.charAt(0))) {
                    int c = head.indexOf(':');
                    if (c < 0) break;
                    head = head.substring(c + 1);
                }
                int sp = head.lastIndexOf(' ');
                String name = sp >= 0 ? head.substring(sp + 1) : head;
                String ps = left.substring(paren + 1, close);
                String[] params = ps.isEmpty() ? new String[0] : ps.split(",");
                List<Method> l = cur.methods.get(name);
                if (l == null) { l = new ArrayList<Method>(2); cur.methods.put(name, l); }
                l.add(new Method(name, obf, params));
            }
        } finally {
            r.close();
        }
        return m;
    }

    /** Runtime (binary) class name for a readable one. */
    String cls(String named) {
        Cls c = byNamed.get(named);
        return c != null ? c.obf : named;
    }

    /** Readable class name for a runtime one. */
    String named(String runtime) {
        Cls c = byObf.get(runtime);
        return c != null ? c.named : runtime;
    }

    Cls info(Class<?> runtime) {
        return byObf.get(runtime.getName());
    }

    List<Method> methods(Class<?> runtime, String name) {
        Cls c = info(runtime);
        if (c == null) return Collections.emptyList();
        List<Method> l = c.methods.get(name);
        return l == null ? Collections.<Method>emptyList() : l;
    }
}
