package opencraft.agent;

import java.lang.reflect.Array;
import java.lang.reflect.Constructor;
import java.lang.reflect.Field;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Deque;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;

/**
 * Reflection by readable (Mojang) names. Every lookup walks the runtime class
 * hierarchy and translates names through {@link Mappings}, so the same call
 * works on obfuscated 1.14.4–1.21.11 and on unobfuscated 26.x.
 */
final class R {
    private R() {}

    static Mappings M = new Mappings();
    static ClassLoader L = ClassLoader.getSystemClassLoader();

    /** Returned by the try* helpers when a member does not exist in this version. */
    static final Object MISSING = new Object() {
        @Override public String toString() { return "<missing>"; }
    };

    static final class Missing extends RuntimeException {
        Missing(String m) { super(m); }
    }

    private static final Map<String, Object> CACHE = new ConcurrentHashMap<String, Object>();
    private static final Object NONE = new Object();

    // ------------------------------------------------------------------ classes

    static Class<?> cls(String named) {
        Class<?> c = clsOrNull(named);
        if (c == null) throw new Missing("class " + named);
        return c;
    }

    static Class<?> clsOrNull(String named) {
        Object hit = CACHE.get("C" + named);
        if (hit != null) return hit == NONE ? null : (Class<?>) hit;
        Class<?> c;
        try {
            c = Class.forName(M.cls(named), false, L);
        } catch (Throwable t) {
            c = null;
        }
        CACHE.put("C" + named, c == null ? NONE : c);
        return c;
    }

    static String named(Class<?> c) {
        if (c.isArray()) return named(c.getComponentType()) + "[]";
        return M.named(c.getName());
    }

    static String simple(Object o) {
        if (o == null) return null;
        String n = named(o.getClass());
        int i = Math.max(n.lastIndexOf('.'), n.lastIndexOf('$'));
        return i >= 0 ? n.substring(i + 1) : n;
    }

    static boolean isA(Object o, String named) {
        if (o == null) return false;
        Class<?> c = clsOrNull(named);
        return c != null && c.isInstance(o);
    }

    // ------------------------------------------------------------------- fields

    private static Field field(Class<?> start, String name) {
        String key = "F" + start.getName() + "#" + name;
        Object hit = CACHE.get(key);
        if (hit != null) return hit == NONE ? null : (Field) hit;
        Field found = null;
        for (Class<?> c = start; c != null && found == null; c = c.getSuperclass()) {
            Mappings.Cls info = M.info(c);
            String n = name;
            if (info != null) {
                n = info.fields.get(name);
                if (n == null) continue;
            }
            try {
                found = c.getDeclaredField(n);
                found.setAccessible(true);
            } catch (Throwable ignored) {
                found = null;
            }
        }
        CACHE.put(key, found == null ? NONE : found);
        return found;
    }

    static Object get(Object o, String name) {
        Object v = tryGet(o, name);
        if (v == MISSING) throw new Missing("field " + named(o.getClass()) + "." + name);
        return v;
    }

    static Object tryGet(Object o, String name) {
        if (o == null) throw new NullPointerException("null." + name);
        Field f = field(o.getClass(), name);
        if (f == null) return MISSING;
        try {
            return f.get(o);
        } catch (IllegalAccessException e) {
            throw new RuntimeException(e);
        }
    }

    static Object sget(String cls, String name) {
        Field f = field(cls(cls), name);
        if (f == null) throw new Missing("field " + cls + "." + name);
        try {
            return f.get(null);
        } catch (IllegalAccessException e) {
            throw new RuntimeException(e);
        }
    }

    static Object trySget(String cls, String name) {
        Class<?> c = clsOrNull(cls);
        if (c == null) return MISSING;
        Field f = field(c, name);
        if (f == null) return MISSING;
        try {
            return f.get(null);
        } catch (IllegalAccessException e) {
            return MISSING;
        }
    }

    static boolean set(Object o, String name, Object v) {
        Field f = field(o.getClass(), name);
        if (f == null) return false;
        try {
            if (Modifier.isFinal(f.getModifiers())) return false;
            Class<?> t = f.getType();
            if (t.isPrimitive() && v instanceof Number) v = coerce(t, v);
            f.set(o, v);
            return true;
        } catch (IllegalAccessException e) {
            return false;
        }
    }

    // ------------------------------------------------------------------ methods

    private static List<Class<?>> hierarchy(Class<?> start) {
        List<Class<?>> out = new ArrayList<Class<?>>();
        Set<Class<?>> seen = new HashSet<Class<?>>();
        Deque<Class<?>> q = new ArrayDeque<Class<?>>();
        q.add(start);
        while (!q.isEmpty()) {
            Class<?> c = q.poll();
            if (c == null || !seen.add(c)) continue;
            out.add(c);
            if (c.getSuperclass() != null) q.add(c.getSuperclass());
            for (Class<?> i : c.getInterfaces()) q.add(i);
        }
        return out;
    }

    static Class<?> type(String named) throws ClassNotFoundException {
        if (named.endsWith("[]")) return Array.newInstance(type(named.substring(0, named.length() - 2)), 0).getClass();
        if ("int".equals(named)) return int.class;
        if ("long".equals(named)) return long.class;
        if ("boolean".equals(named)) return boolean.class;
        if ("float".equals(named)) return float.class;
        if ("double".equals(named)) return double.class;
        if ("byte".equals(named)) return byte.class;
        if ("short".equals(named)) return short.class;
        if ("char".equals(named)) return char.class;
        if ("void".equals(named)) return void.class;
        return Class.forName(M.cls(named), false, L);
    }

    private static boolean compatible(Class<?>[] types, Object[] args) {
        if (types.length != args.length) return false;
        for (int i = 0; i < types.length; i++) {
            Class<?> t = types[i];
            Object a = args[i];
            if (a == null) {
                if (t.isPrimitive()) return false;
                continue;
            }
            if (t.isPrimitive()) {
                if (t == boolean.class) { if (!(a instanceof Boolean)) return false; continue; }
                if (t == char.class) { if (!(a instanceof Character)) return false; continue; }
                if (!(a instanceof Number)) return false;
                continue;
            }
            if (!t.isInstance(a)) return false;
        }
        return true;
    }

    private static Object coerce(Class<?> t, Object a) {
        if (!(a instanceof Number)) return a;
        Number n = (Number) a;
        if (t == int.class || t == Integer.class) return n.intValue();
        if (t == long.class || t == Long.class) return n.longValue();
        if (t == float.class || t == Float.class) return n.floatValue();
        if (t == double.class || t == Double.class) return n.doubleValue();
        if (t == byte.class || t == Byte.class) return n.byteValue();
        if (t == short.class || t == Short.class) return n.shortValue();
        return a;
    }

    private static Object[] coerceAll(Class<?>[] types, Object[] args) {
        Object[] out = new Object[args.length];
        for (int i = 0; i < args.length; i++) out[i] = types[i].isPrimitive() ? coerce(types[i], args[i]) : args[i];
        return out;
    }

    private static String sig(Object[] args) {
        StringBuilder b = new StringBuilder();
        for (Object a : args) b.append(a == null ? "null" : a.getClass().getName()).append(',');
        return b.toString();
    }

    private static Method method(Class<?> start, String name, Object[] args) {
        String key = "M" + start.getName() + "#" + name + "(" + sig(args);
        Object hit = CACHE.get(key);
        if (hit != null) return hit == NONE ? null : (Method) hit;
        Method found = null;
        outer:
        for (Class<?> c : hierarchy(start)) {
            Mappings.Cls info = M.info(c);
            if (info != null) {
                for (Mappings.Method mm : M.methods(c, name)) {
                    if (mm.params.length != args.length) continue;
                    try {
                        Class<?>[] types = new Class<?>[mm.params.length];
                        for (int i = 0; i < types.length; i++) types[i] = type(mm.params[i]);
                        if (!compatible(types, args)) continue;
                        Method m = c.getDeclaredMethod(mm.obf, types);
                        m.setAccessible(true);
                        found = m;
                        break outer;
                    } catch (Throwable ignored) {
                    }
                }
            } else {
                for (Method m : c.getDeclaredMethods()) {
                    if (!m.getName().equals(name) || !compatible(m.getParameterTypes(), args)) continue;
                    try {
                        m.setAccessible(true);
                    } catch (Throwable t) {
                        continue;
                    }
                    found = m;
                    break outer;
                }
            }
        }
        CACHE.put(key, found == null ? NONE : found);
        return found;
    }

    /** The method a call with these arguments would use, for hot loops (invoke it directly). */
    static Method find(Object o, String name, Object... args) {
        return method(o.getClass(), name, args);
    }

    /** A static method by readable class name, for hot loops; null when missing. */
    static Method findStatic(String cls, String name, Object... args) {
        Class<?> c = clsOrNull(cls);
        if (c == null) return null;
        Method m = method(c, name, args);
        return m != null && Modifier.isStatic(m.getModifiers()) ? m : null;
    }

    static Object invokeRaw(Method m, Object o, Object... args) {
        try {
            return m.invoke(o, args);
        } catch (InvocationTargetException e) {
            Throwable c = e.getCause();
            if (c instanceof RuntimeException) throw (RuntimeException) c;
            throw new RuntimeException(c);
        } catch (IllegalAccessException e) {
            throw new RuntimeException(e);
        }
    }

    static Object call(Object o, String name, Object... args) {
        Object v = tryCall(o, name, args);
        if (v == MISSING) throw new Missing("method " + named(o.getClass()) + "." + name + "/" + args.length);
        return v;
    }

    static Object tryCall(Object o, String name, Object... args) {
        if (o == null) throw new NullPointerException("null." + name + "()");
        Method m = method(o.getClass(), name, args);
        if (m == null) return MISSING;
        return invoke(m, o, args);
    }

    static Object scall(String cls, String name, Object... args) {
        Object v = trySCall(cls, name, args);
        if (v == MISSING) throw new Missing("method " + cls + "." + name + "/" + args.length);
        return v;
    }

    static Object trySCall(String cls, String name, Object... args) {
        Class<?> c = clsOrNull(cls);
        if (c == null) return MISSING;
        Method m = method(c, name, args);
        if (m == null || !Modifier.isStatic(m.getModifiers())) return MISSING;
        return invoke(m, null, args);
    }

    private static Object invoke(Method m, Object o, Object[] args) {
        try {
            return m.invoke(o, coerceAll(m.getParameterTypes(), args));
        } catch (InvocationTargetException e) {
            Throwable c = e.getCause();
            if (c instanceof RuntimeException) throw (RuntimeException) c;
            throw new RuntimeException(c);
        } catch (IllegalAccessException e) {
            throw new RuntimeException(e);
        }
    }

    /** First of several names that exists in this version. */
    static Object callAny(Object o, String[] names, Object... args) {
        for (String n : names) {
            Object v = tryCall(o, n, args);
            if (v != MISSING) return v;
        }
        throw new Missing("none of " + java.util.Arrays.toString(names) + " on " + named(o.getClass()));
    }

    static Object getAny(Object o, String... names) {
        for (String n : names) {
            Object v = tryGet(o, n);
            if (v != MISSING) return v;
        }
        throw new Missing("none of fields " + java.util.Arrays.toString(names) + " on " + named(o.getClass()));
    }

    static Object make(String cls, Object... args) {
        Class<?> c = cls(cls);
        for (Constructor<?> k : c.getDeclaredConstructors()) {
            if (!compatible(k.getParameterTypes(), args)) continue;
            try {
                k.setAccessible(true);
                return k.newInstance(coerceAll(k.getParameterTypes(), args));
            } catch (InvocationTargetException e) {
                throw new RuntimeException(e.getCause());
            } catch (Exception e) {
                throw new RuntimeException(e);
            }
        }
        throw new Missing("constructor " + cls + "/" + args.length);
    }

    // -------------------------------------------------------------------- enums

    static Object enumConst(String cls, String name) {
        return sget(cls, name);
    }

    static String enumName(Object e) {
        if (!(e instanceof Enum)) return String.valueOf(e);
        Enum<?> en = (Enum<?>) e;
        Mappings.Cls info = M.info(en.getDeclaringClass());
        if (info != null) {
            String n = info.fieldsByObf.get(en.name());
            if (n != null) return n;
        }
        return en.name();
    }

    // -------------------------------------------------------------- conversions

    static int i(Object o) { return ((Number) o).intValue(); }

    static double d(Object o) { return ((Number) o).doubleValue(); }

    static float f(Object o) { return ((Number) o).floatValue(); }

    static boolean b(Object o) { return o instanceof Boolean && (Boolean) o; }
}
