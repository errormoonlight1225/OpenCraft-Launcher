package opencraft.agent;

import java.io.ByteArrayOutputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.util.List;
import java.util.Map;

/**
 * Writes NBT from plain Java values: Map = compound, List = list, byte[] /
 * int[] / long[] = arrays, boxed numbers and String as themselves, and
 * {@link Raw} for a compound that the game already serialized.
 */
final class Nbt {
    private Nbt() {}

    static final byte END = 0, BYTE = 1, SHORT = 2, INT = 3, LONG = 4, FLOAT = 5, DOUBLE = 6, BYTE_ARRAY = 7, STRING = 8,
            LIST = 9, COMPOUND = 10, INT_ARRAY = 11, LONG_ARRAY = 12;

    /** A compound payload (no type byte, no name) produced by the game. */
    static final class Raw {
        final byte[] payload;

        Raw(byte[] payload) {
            this.payload = payload;
        }
    }

    static byte type(Object v) {
        if (v instanceof Map || v instanceof Raw) return COMPOUND;
        if (v instanceof List) return LIST;
        if (v instanceof String) return STRING;
        if (v instanceof Byte || v instanceof Boolean) return BYTE;
        if (v instanceof Short) return SHORT;
        if (v instanceof Integer) return INT;
        if (v instanceof Long) return LONG;
        if (v instanceof Float) return FLOAT;
        if (v instanceof Double) return DOUBLE;
        if (v instanceof byte[]) return BYTE_ARRAY;
        if (v instanceof int[]) return INT_ARRAY;
        if (v instanceof long[]) return LONG_ARRAY;
        throw new IllegalArgumentException("not an NBT value: " + (v == null ? "null" : v.getClass()));
    }

    /** A complete named root compound (name ""), as stored in region and .dat files. */
    static byte[] root(Map<String, Object> compound) throws IOException {
        ByteArrayOutputStream bytes = new ByteArrayOutputStream(1 << 14);
        DataOutputStream out = new DataOutputStream(bytes);
        out.writeByte(COMPOUND);
        out.writeUTF("");
        payload(out, compound);
        out.flush();
        return bytes.toByteArray();
    }

    @SuppressWarnings("unchecked")
    static void payload(DataOutputStream out, Object v) throws IOException {
        if (v instanceof Raw) {
            out.write(((Raw) v).payload);
        } else if (v instanceof Map) {
            for (Map.Entry<String, Object> e : ((Map<String, Object>) v).entrySet()) {
                if (e.getValue() == null) continue;
                out.writeByte(type(e.getValue()));
                out.writeUTF(e.getKey());
                payload(out, e.getValue());
            }
            out.writeByte(END);
        } else if (v instanceof List) {
            List<Object> l = (List<Object>) v;
            out.writeByte(l.isEmpty() ? END : type(l.get(0)));
            out.writeInt(l.size());
            for (Object o : l) payload(out, o);
        } else if (v instanceof String) {
            out.writeUTF((String) v);
        } else if (v instanceof Boolean) {
            out.writeByte((Boolean) v ? 1 : 0);
        } else if (v instanceof Byte) {
            out.writeByte((Byte) v);
        } else if (v instanceof Short) {
            out.writeShort((Short) v);
        } else if (v instanceof Integer) {
            out.writeInt((Integer) v);
        } else if (v instanceof Long) {
            out.writeLong((Long) v);
        } else if (v instanceof Float) {
            out.writeFloat((Float) v);
        } else if (v instanceof Double) {
            out.writeDouble((Double) v);
        } else if (v instanceof byte[]) {
            byte[] a = (byte[]) v;
            out.writeInt(a.length);
            out.write(a);
        } else if (v instanceof int[]) {
            int[] a = (int[]) v;
            out.writeInt(a.length);
            for (int x : a) out.writeInt(x);
        } else if (v instanceof long[]) {
            long[] a = (long[]) v;
            out.writeInt(a.length);
            for (long x : a) out.writeLong(x);
        } else {
            throw new IllegalArgumentException("not an NBT value: " + v);
        }
    }
}
