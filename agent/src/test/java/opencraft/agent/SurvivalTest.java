package opencraft.agent;

/** Run against the actual embedded jar. No Minecraft or JUnit required.
 * javac --release 8 -cp agent/opencraft-agent.jar -d agent/build/test agent/src/test/java/opencraft/agent/SurvivalTest.java
 * java -ea -cp agent/opencraft-agent.jar:agent/build/test opencraft.agent.SurvivalTest
 */
public class SurvivalTest {
    static class Player {
        Object connection = new Object();
        float hp = 20, yRot;
        double x = -0.2, y = 64.5, z = 15.5;
        float getHealth() { return hp; }
        float getMaxHealth() { return 20; }
        Player position() { return this; }
    }
    static class Client {
        Client level = this;
        String dim = "minecraft:overworld";
        String dimension() { return dim; }
        int width(String text) { return text.length() * 6; }
    }
    static class DeathScreen {
        String causeOfDeath = "Player fell\nfrom a high place";
    }
    public static void main(String[] args) {
        Client mc = new Client();
        Hud.Draw.font = mc;
        Player p = new Player();
        Survival s = new Survival();
        s.sample(mc, p, null, 0);
        assert s.build("death", mc, p, -1, 0) == null;
        p.hp = 5;
        s.sample(mc, p, null, 500);
        Hud.Line low = ((Hud.Text) s.build("health", mc, p, -1, 501)).lines.get(0);
        assert low.color == 0xFFFF6868 && low.text.contains("15.0");
        assert !((Hud.Text) s.build("health", mc, p, -1, 2500)).lines.get(0).text.contains("15.0");
        p.hp = 0;
        s.sample(mc, p, null, 3000);
        s.sample(mc, p, new DeathScreen(), 3100);
        assert s.deaths == 1 && s.x == -1 && s.y == 64 && s.z == 15;
        assert "Player fell from a high place".equals(s.cause);
        Player respawn = new Player();
        respawn.connection = p.connection;
        respawn.z = 5.5;
        s.sample(mc, respawn, null, 4000);
        Hud.Text death = (Hud.Text) s.build("death", mc, respawn, -1, 4000);
        assert death.lines.get(0).text.contains("00:00:01");
        assert death.lines.get(1).text.contains("↑ 10m");
        assert death.lines.size() == 3;
        respawn.z = 15.5;
        respawn.y = 52;
        death = (Hud.Text) s.build("death", mc, respawn, -1, 4100);
        assert death.lines.get(1).text.contains("Above 12m");
        respawn.y = 64;
        death = (Hud.Text) s.build("death", mc, respawn, -1, 4200);
        assert death.lines.get(1).text.contains("Here");
        mc.dim = "minecraft:the_nether";
        s.sample(mc, respawn, null, 4500);
        death = (Hud.Text) s.build("death", mc, respawn, -1, 4500);
        assert death.lines.get(1).text.contains("overworld") && !death.lines.get(1).text.contains("↑");
        respawn.hp = 0;
        s.sample(mc, respawn, null, 5000);
        assert s.deaths == 2 && s.cause == null && mc.dim.equals(s.dimension);
        Player reconnect = new Player();
        reconnect.hp = 0;
        s.sample(mc, reconnect, null, 6000);
        assert s.deaths == 0 && s.dimension == null;
        reconnect.hp = 20;
        s.sample(mc, reconnect, null, 6100);
        assert s.deaths == 0 && s.dimension == null;
        assert Survival.elapsed(3661000).equals("01:01:01");
        Hud.cfg.lang = "zh";
        Hud.updateLang(null);
        assert ((Hud.Text) s.build("session", mc, reconnect, -1, 7000)).lines.get(0).text.contains("死亡：0");
        System.out.println("Survival HUD checks passed");
    }
}
