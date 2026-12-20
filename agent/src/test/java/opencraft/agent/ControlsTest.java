package opencraft.agent;

import java.util.Arrays;
import java.util.List;
import java.util.Map;

/** Offline fixtures. No network, messages, audio or game account are used. */
public final class ControlsTest {
    static final class Binding {
        final String name;
        boolean isDown;
        int clickCount;
        Binding(String name) { this.name = name; }
        public String getName() { return name; }
        public String getTranslatedKeyMessage() { return "T"; }
    }
    static final class Options {
        Binding keyChat = new Binding("key.chat");
        Binding voice = new Binding("example.voice.ptt");
        Binding[] keyMappings = { keyChat, voice, new Binding("example.friends.open"), new Binding("example.discord") };
    }
    static final class Client {
        Options options = new Options();
        Client screen = this, player = this, connection = this, gui = this;
        String sent, command;
        int enter;
        double x, y, scroll;
        List<Message> allMessages = Arrays.asList(new Message("second"), new Message("第一条"));
        public Client getChat() { return this; }
        public void sendChat(String s) { sent = s; }
        public void sendCommand(String s) { command = s; }
        public Client getWindow() { return this; }
        public int getWidth() { return 2048; }
        public double getGuiScale() { return 2; }
        public boolean mouseScrolled(double x, double y, double horizontal, double amount) {
            this.x = x; this.y = y; scroll = amount; return true;
        }
        public boolean keyPressed(int k, int scan, int mod) { if (k == 257) enter++; return true; }
        public boolean charTyped(char c, int mods) { return true; }
    }
    static final class Message {
        String content;
        Message(String text) { content = text; }
    }
    static Object call(String cmd, Object... args) throws Exception {
        return Game.mainCommand(cmd, Json.obj(args));
    }
    public static void main(String[] args) throws Exception {
        Client c = new Client();
        Agent.mc = c;
        assert ((List<?>) call("bindings")).size() == 4;
        List<?> v = (List<?>) call("bindings", "query", "VOICE");
        assert v.size() == 1;
        String key = (String) ((Map<?, ?>) v.get(0)).get("key");
        assert "binding:example.voice.ptt".equals(key);
        call("key", "key", key, "action", "hold", "ms", 150);
        assert c.options.voice.isDown;
        call("release_all");
        assert !c.options.voice.isDown && Game.held.isEmpty();
        call("key", "key", "chat");
        assert c.options.keyChat.clickCount == 1;
        call("key", "key", "chat", "action", "up");
        assert !c.options.keyChat.isDown;
        try {
            call("key", "key", "binding:voice");
            throw new AssertionError("accepted a non-registered field");
        } catch (R.Missing expected) { }
        call("chat", "message", "你好");
        assert "你好".equals(c.sent);
        call("command", "command", "/help");
        assert "help".equals(c.command);
        assert call("chat_log").equals(Arrays.asList("第一条", "second"));
        call("scroll_screen", "x", 320, "y", 128, "image_width", 1024, "amount", -3);
        assert c.x == 320 && c.y == 128 && c.scroll == -3;
        call("type_text", "text", "hello", "enter", true);
        assert c.enter == 1;
        System.out.println("MCP control checks passed");
    }
}
