package opencraft.agent;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.util.ArrayList;
import java.util.List;

/**
 * A tiny class-file patcher (no ASM, so the agent stays dependency-free).
 * It puts one call at the very start of chosen methods:
 *
 * <pre>
 *   ((BiConsumer) System.getProperties().get(KEY)).accept(this, firstArgOrNull);
 * </pre>
 *
 * The hook object lives in the system properties so the patched class only
 * needs JDK classes: it works whichever class loader loaded the game (Fabric
 * and NeoForge load it with their own). Nothing branches into the inserted
 * code and its length is a multiple of 4, so switch padding stays aligned and
 * only absolute offsets (exception table, debug tables, the first stack map
 * frame, uninitialized-object offsets) move.
 */
final class Patch {
    private Patch() {}

    static final int N = 20;

    /** A method to patch: its runtime name and the start of its descriptor (null = any). */
    static final class Target {
        final String name, descPrefix;

        Target(String name, String descPrefix) {
            this.name = name;
            this.descPrefix = descPrefix;
        }

        boolean matches(String n, String d) {
            return name.equals(n) && (descPrefix == null || d.startsWith(descPrefix));
        }
    }

    private static int u1(byte[] b, int p) { return b[p] & 0xff; }

    private static int u2(byte[] b, int p) { return ((b[p] & 0xff) << 8) | (b[p + 1] & 0xff); }

    private static int u4(byte[] b, int p) { return (u2(b, p) << 16) | u2(b, p + 2); }

    /** Patched class bytes, or null when no method matched. */
    static byte[] inject(byte[] b, String key, List<Target> targets) throws IOException {
        if (u4(b, 0) != 0xCAFEBABE) throw new IOException("not a class file");
        int cpCount = u2(b, 8);
        String[] utf = new String[cpCount];
        int p = 10;
        for (int i = 1; i < cpCount; i++) {
            int tag = u1(b, p);
            switch (tag) {
                case 1: {
                    int len = u2(b, p + 1);
                    utf[i] = new DataInputStream(new ByteArrayInputStream(b, p + 1, len + 2)).readUTF();
                    p += 3 + len;
                    break;
                }
                case 3: case 4: p += 5; break;
                case 5: case 6: p += 9; i++; break;
                case 7: case 8: case 16: case 19: case 20: p += 3; break;
                case 9: case 10: case 11: case 12: case 17: case 18: p += 5; break;
                case 15: p += 4; break;
                default: throw new IOException("constant pool tag " + tag);
            }
        }
        int cpEnd = p;
        p += 6; // access, this, super
        p += 2 + 2 * u2(b, p); // interfaces
        int fields = u2(b, p);
        p += 2;
        for (int i = 0; i < fields; i++) p = skipMember(b, p);
        int methods = u2(b, p);
        p += 2;
        // [start, end, firstArgIsRef] of each Code attribute to rewrite
        List<int[]> codes = new ArrayList<int[]>();
        for (int i = 0; i < methods; i++) {
            int access = u2(b, p);
            String name = utf[u2(b, p + 2)];
            String desc = utf[u2(b, p + 4)];
            int attrs = u2(b, p + 6);
            p += 8;
            boolean want = (access & 0x0408) == 0; // not static, not abstract
            if (want) {
                want = false;
                for (Target t : targets) if (t.matches(name, desc)) want = true;
            }
            for (int a = 0; a < attrs; a++) {
                int len = u4(b, p + 2);
                if (want && "Code".equals(utf[u2(b, p)])) {
                    char first = desc.length() > 1 ? desc.charAt(1) : ')';
                    codes.add(new int[] {p, p + 6 + len, first == 'L' || first == '[' ? 1 : 0});
                }
                p += 6 + len;
            }
        }
        if (codes.isEmpty()) return null;

        ByteArrayOutputStream out = new ByteArrayOutputStream(b.length + 512);
        DataOutputStream o = new DataOutputStream(out);
        o.write(b, 0, 8);
        int base = cpCount;
        o.writeShort(cpCount + 20);
        o.write(b, 10, cpEnd - 10);
        // base+0 .. base+19, see the table in the class comment
        utf8(o, "java/lang/System");                         // 0
        o.writeByte(7); o.writeShort(base);                  // 1 Class System
        utf8(o, "getProperties");                            // 2
        utf8(o, "()Ljava/util/Properties;");                 // 3
        o.writeByte(12); o.writeShort(base + 2); o.writeShort(base + 3); // 4 NameAndType
        o.writeByte(10); o.writeShort(base + 1); o.writeShort(base + 4); // 5 Methodref
        utf8(o, key);                                        // 6
        o.writeByte(8); o.writeShort(base + 6);              // 7 String
        utf8(o, "java/util/Properties");                     // 8
        o.writeByte(7); o.writeShort(base + 8);              // 9 Class
        utf8(o, "get");                                      // 10
        utf8(o, "(Ljava/lang/Object;)Ljava/lang/Object;");   // 11
        o.writeByte(12); o.writeShort(base + 10); o.writeShort(base + 11); // 12
        o.writeByte(10); o.writeShort(base + 9); o.writeShort(base + 12);  // 13 Methodref
        utf8(o, "java/util/function/BiConsumer");            // 14
        o.writeByte(7); o.writeShort(base + 14);             // 15 Class
        utf8(o, "accept");                                   // 16
        utf8(o, "(Ljava/lang/Object;Ljava/lang/Object;)V");  // 17
        o.writeByte(12); o.writeShort(base + 16); o.writeShort(base + 17); // 18
        o.writeByte(11); o.writeShort(base + 15); o.writeShort(base + 18); // 19 InterfaceMethodref

        int at = cpEnd;
        for (int[] c : codes) {
            o.write(b, at, c[0] - at);
            o.write(code(b, c[0], c[1], utf, base, c[2] == 1));
            at = c[1];
        }
        o.write(b, at, b.length - at);
        o.flush();
        return out.toByteArray();
    }

    private static void utf8(DataOutputStream o, String s) throws IOException {
        o.writeByte(1);
        o.writeUTF(s);
    }

    private static int skipMember(byte[] b, int p) {
        int attrs = u2(b, p + 6);
        p += 8;
        for (int a = 0; a < attrs; a++) p += 6 + u4(b, p + 2);
        return p;
    }

    /** The rewritten Code attribute at b[start, end). */
    private static byte[] code(byte[] b, int start, int end, String[] utf, int base, boolean refArg) throws IOException {
        ByteArrayOutputStream body = new ByteArrayOutputStream(end - start + 64);
        DataOutputStream o = new DataOutputStream(body);
        int p = start + 6;
        int maxStack = u2(b, p), maxLocals = u2(b, p + 2), codeLen = u4(b, p + 4);
        p += 8;
        o.writeShort(Math.max(maxStack, 3));
        o.writeShort(maxLocals);
        o.writeInt(codeLen + N);
        o.writeByte(0xb8); o.writeShort(base + 5);   // invokestatic System.getProperties
        o.writeByte(0x13); o.writeShort(base + 7);   // ldc_w key
        o.writeByte(0xb6); o.writeShort(base + 13);  // invokevirtual Properties.get
        o.writeByte(0xc0); o.writeShort(base + 15);  // checkcast BiConsumer
        o.writeByte(0x2a);                           // aload_0
        o.writeByte(refArg ? 0x2b : 0x01);           // aload_1 / aconst_null
        o.writeByte(0xb9); o.writeShort(base + 19); o.writeByte(3); o.writeByte(0); // invokeinterface accept
        o.writeByte(0x00);                           // nop (keeps the length a multiple of 4)
        o.write(b, p, codeLen);
        p += codeLen;
        int ex = u2(b, p);
        o.writeShort(ex);
        p += 2;
        for (int i = 0; i < ex; i++) {
            o.writeShort(u2(b, p) + N);
            o.writeShort(u2(b, p + 2) + N);
            o.writeShort(u2(b, p + 4) + N);
            o.writeShort(u2(b, p + 6));
            p += 8;
        }
        int attrs = u2(b, p);
        o.writeShort(attrs);
        p += 2;
        for (int a = 0; a < attrs; a++) {
            int nameIdx = u2(b, p);
            int len = u4(b, p + 2);
            String name = utf[nameIdx];
            int q = p + 6;
            byte[] data;
            if ("LineNumberTable".equals(name)) {
                data = shiftTable(b, q, 4, len);
            } else if ("LocalVariableTable".equals(name) || "LocalVariableTypeTable".equals(name)) {
                data = shiftTable(b, q, 10, len);
            } else if ("StackMapTable".equals(name)) {
                data = stackMap(b, q, q + len);
            } else {
                data = new byte[len];
                System.arraycopy(b, q, data, 0, len);
            }
            o.writeShort(nameIdx);
            o.writeInt(data.length);
            o.write(data);
            p += 6 + len;
        }
        o.flush();
        byte[] inner = body.toByteArray();
        ByteArrayOutputStream whole = new ByteArrayOutputStream(inner.length + 6);
        DataOutputStream w = new DataOutputStream(whole);
        w.writeShort(u2(b, start));
        w.writeInt(inner.length);
        w.write(inner);
        w.flush();
        return whole.toByteArray();
    }

    /** A table of entries starting with a u2 pc: move every pc by N. */
    private static byte[] shiftTable(byte[] b, int q, int entry, int len) {
        byte[] d = new byte[len];
        System.arraycopy(b, q, d, 0, len);
        int n = u2(d, 0);
        for (int i = 0; i < n; i++) {
            int at = 2 + i * entry;
            int pc = u2(d, at) + N;
            d[at] = (byte) (pc >> 8);
            d[at + 1] = (byte) pc;
        }
        return d;
    }

    private static byte[] stackMap(byte[] b, int p, int end) throws IOException {
        ByteArrayOutputStream bo = new ByteArrayOutputStream(end - p + 8);
        DataOutputStream o = new DataOutputStream(bo);
        int frames = u2(b, p);
        o.writeShort(frames);
        p += 2;
        for (int f = 0; f < frames; f++) {
            int type = u1(b, p++);
            int add = f == 0 ? N : 0;
            if (type <= 63) {
                int d = type + add;
                if (d <= 63) o.writeByte(d);
                else { o.writeByte(251); o.writeShort(d); }
            } else if (type <= 127) {
                int d = type - 64 + add;
                if (d <= 63) o.writeByte(64 + d);
                else { o.writeByte(247); o.writeShort(d); }
                p = vtype(b, p, o);
            } else if (type == 247) {
                o.writeByte(type); o.writeShort(u2(b, p) + add); p += 2;
                p = vtype(b, p, o);
            } else if (type >= 248 && type <= 251) {
                o.writeByte(type); o.writeShort(u2(b, p) + add); p += 2;
            } else if (type >= 252 && type <= 254) {
                o.writeByte(type); o.writeShort(u2(b, p) + add); p += 2;
                for (int i = 0; i < type - 251; i++) p = vtype(b, p, o);
            } else if (type == 255) {
                o.writeByte(type); o.writeShort(u2(b, p) + add); p += 2;
                int locals = u2(b, p);
                o.writeShort(locals); p += 2;
                for (int i = 0; i < locals; i++) p = vtype(b, p, o);
                int stack = u2(b, p);
                o.writeShort(stack); p += 2;
                for (int i = 0; i < stack; i++) p = vtype(b, p, o);
            } else {
                throw new IOException("stack map frame type " + type);
            }
        }
        if (p != end) throw new IOException("stack map length mismatch");
        o.flush();
        return bo.toByteArray();
    }

    private static int vtype(byte[] b, int p, DataOutputStream o) throws IOException {
        int tag = u1(b, p++);
        o.writeByte(tag);
        if (tag == 7) { o.writeShort(u2(b, p)); p += 2; }
        else if (tag == 8) { o.writeShort(u2(b, p) + N); p += 2; } // uninitialized(offset of its `new`)
        return p;
    }
}
