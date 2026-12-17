package opencraft.agent;

import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.io.OutputStream;
import java.net.InetAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.security.MessageDigest;
import java.util.Collections;
import java.util.Map;

/**
 * Line-delimited JSON over 127.0.0.1. Request: {"token","id","cmd","args"}.
 * Response: {"id","ok":true,"result"} or {"id","ok":false,"error"}.
 */
final class RpcServer {
    private final String token;
    private ServerSocket server;

    RpcServer(String token) {
        this.token = token;
    }

    void start() throws Exception {
        server = new ServerSocket(0, 8, InetAddress.getByName("127.0.0.1"));
        Thread t = new Thread(new Runnable() {
            public void run() {
                while (!server.isClosed()) {
                    try {
                        final Socket s = server.accept();
                        Thread c = new Thread(new Runnable() {
                            public void run() {
                                serve(s);
                            }
                        }, "OpenCraft Agent client");
                        c.setDaemon(true);
                        c.start();
                    } catch (Throwable e) {
                        if (server.isClosed()) return;
                    }
                }
            }
        }, "OpenCraft Agent RPC");
        t.setDaemon(true);
        t.start();
    }

    int port() {
        return server.getLocalPort();
    }

    private boolean tokenOk(Object t) {
        if (!(t instanceof String)) return false;
        return MessageDigest.isEqual(((String) t).getBytes(Agent.UTF8), token.getBytes(Agent.UTF8));
    }

    @SuppressWarnings("unchecked")
    private void serve(Socket s) {
        try {
            s.setTcpNoDelay(true);
            BufferedReader in = new BufferedReader(new InputStreamReader(s.getInputStream(), Agent.UTF8));
            OutputStream out = s.getOutputStream();
            boolean authed = false;
            String line;
            while ((line = in.readLine()) != null) {
                if (line.trim().isEmpty()) continue;
                Object id = null;
                Map<String, Object> resp;
                try {
                    Map<String, Object> req = (Map<String, Object>) Json.parse(line);
                    id = req.get("id");
                    if (!authed) {
                        if (!tokenOk(req.get("token"))) {
                            out.write((Json.write(Json.obj("id", id, "ok", false, "error", "bad token")) + "\n").getBytes(Agent.UTF8));
                            out.flush();
                            break;
                        }
                        authed = true;
                    }
                    Object args = req.get("args");
                    Map<String, Object> a = args instanceof Map ? (Map<String, Object>) args : Collections.<String, Object>emptyMap();
                    Object result = Game.dispatch(String.valueOf(req.get("cmd")), a);
                    resp = Json.obj("id", id, "ok", true, "result", result);
                } catch (Throwable e) {
                    Throwable c = e;
                    while (c.getCause() != null && c.getCause() != c) c = c.getCause();
                    String msg = c.getMessage() != null ? c.getMessage() : c.getClass().getSimpleName();
                    if (c instanceof R.Missing) msg = "not supported on this Minecraft version (" + msg + ")";
                    resp = Json.obj("id", id, "ok", false, "error", msg);
                }
                out.write((Json.write(resp) + "\n").getBytes(Agent.UTF8));
                out.flush();
            }
        } catch (Throwable ignored) {
        } finally {
            try {
                s.close();
            } catch (Throwable ignored) {
            }
        }
    }
}
