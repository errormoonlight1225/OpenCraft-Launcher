#!/usr/bin/env node
'use strict';
/**
 * OpenCraft network server – signalling, chat and relay for Open Craft Launcher.
 *
 *   GET  /            health / info (JSON)
 *   WS   /ws          control channel (JSON messages, see PROTOCOL below)
 *   WS   /relay/:sid  one relayed TCP stream; both peers connect with their key
 *   /api/auth/*       sign in: OC accounts and Minecraft (Microsoft / authlib-injector) accounts, see auth.js
 *   /api/remote/*     OC remote service HTTP API, see remote.js
 *   WS   /remote      OC remote service channel for launchers
 *
 * Accounts, sessions and remote-service servers are saved to
 * $OCN_DATA_DIR/ocn.json. Rooms, relays and chat live in memory only.
 *
 * Environment:
 *   PORT                 listen port (default 7650)
 *   HOST                 listen address (default 0.0.0.0)
 *   OCN_NAME             server name shown to clients
 *   OCN_MAX_CLIENTS      default 5000
 *   OCN_MAX_RELAYS       concurrent relayed streams (default 500)
 *   OCN_RELAY_KBPS       per-stream relay limit in KiB/s (default 0 = unlimited)
 *   OCN_TRUST_PROXY=1    use X-Forwarded-For for the observed address
 *   OCN_DATA_DIR         where accounts are stored (default ./data)
 *   OCN_REQUIRE_LOGIN=0  allow the multiplayer service without signing in
 *   OCN_ALLOW_REGISTER=0 disable OC account registration
 *   OCN_ALLOW_MOJANG=0   refuse Microsoft account sign-in
 *   OCN_YGG_HOSTS        comma-separated authlib-injector hosts to accept (default: any https)
 *
 * UDP on the same port answers STUN Binding requests (used for P2P hole
 * punching). Open the port for UDP as well as TCP.
 *
 * PROTOCOL (client → server)
 *   hello        { v, token, client }                     → welcome { id, nick, user, addr, server, motd, history }
 *                (token from /api/auth/*; nick is the account name)
 *   ping         {}                                       → pong
 *   chat         { room?, text }                          → chat broadcast { from, room, text, ts }
 *   room:create  { name, mc, mode?, public, password? }   → room:created { room }
 *   room:list    {}                                       → room:list { rooms }
 *   room:join    { code, password? }                      → room:joined { room, host } (host gets room:peer)
 *   room:leave   {}                                       → room:left
 *   room:update  { name?, mc?, public?, motd? }           (host only)
 *   signal       { to, data }                             → signal { from, data } (only between room members)
 *   relay:request{ to }                                   → relay:ready { sid, key } / host: relay:incoming { sid, key, from }
 */
const http = require('http');
const { Readable } = require('stream');
const crypto = require('crypto');
const { WebSocketServer } = require('ws');

const PORT = Number(process.env.PORT) || 7650;
const HOST = process.env.HOST || '0.0.0.0';
const NAME = process.env.OCN_NAME || 'OpenCraft Network';
const MOTD = process.env.OCN_MOTD || '';
const MAX_CLIENTS = Number(process.env.OCN_MAX_CLIENTS) || 5000;
const MAX_RELAYS = Number(process.env.OCN_MAX_RELAYS) || 500;
const RELAY_KBPS = Number(process.env.OCN_RELAY_KBPS) || 0;
const TRUST_PROXY = process.env.OCN_TRUST_PROXY === '1';
const PROTOCOL = 2;
const REQUIRE_LOGIN = process.env.OCN_REQUIRE_LOGIN !== '0';
const path = require('path');
const { Store } = require('./store');
const { createAuth } = require('./auth');
const { createRemote } = require('./remote');
const store = new Store(process.env.OCN_DATA_DIR === '' ? null : path.join(process.env.OCN_DATA_DIR || path.join(__dirname, 'data'), 'ocn.json'), {});
const auth = createAuth(store);

const clients = new Map(); // id -> client
const rooms = new Map(); // code -> room
const relays = new Map(); // sid -> relay
const lobby = []; // recent lobby chat

const rid = (n = 8) => crypto.randomBytes(n).toString('hex');
const roomCode = () => {
  const alphabet = 'ABCDEFGHJKLMNPQRSTUVWXYZ23456789';
  let code;
  do {
    code = Array.from(crypto.randomBytes(6), (b) => alphabet[b % alphabet.length]).join('');
  } while (rooms.has(code));
  return code;
};
const clean = (s, max) =>
  String(s == null ? '' : s)
    .replace(/[\u0000-\u001f\u007f‪-‮⁦-⁩]/g, '')
    .trim()
    .slice(0, max);

function send(c, msg) {
  if (c.ws.readyState === 1) c.ws.send(JSON.stringify(msg));
}
const pub = (c) => ({ id: c.id, nick: c.nick, kind: c.user ? c.user.kind : null });
function roomInfo(r, withMembers) {
  const host = clients.get(r.host);
  return {
    code: r.code,
    name: r.name,
    mc: r.mc,
    mode: r.mode,
    motd: r.motd,
    public: r.public,
    locked: !!r.password,
    host: host ? pub(host) : null,
    players: r.members.size,
    createdAt: r.createdAt,
    members: withMembers ? [...r.members].map((id) => clients.get(id)).filter(Boolean).map(pub) : undefined,
  };
}
function broadcastRoom(r, msg, except) {
  for (const id of r.members) if (id !== except && clients.has(id)) send(clients.get(id), msg);
}

function leaveRoom(c) {
  const r = c.room && rooms.get(c.room);
  c.room = null;
  if (!r) return;
  r.members.delete(c.id);
  if (r.host === c.id) {
    broadcastRoom(r, { t: 'room:closed', code: r.code });
    for (const id of r.members) {
      const m = clients.get(id);
      if (m) m.room = null;
    }
    rooms.delete(r.code);
  } else {
    broadcastRoom(r, { t: 'room:peer-left', peer: pub(c) });
  }
}

/** Fixed-window rate limiter. */
function limiter(max, ms) {
  let n = 0;
  let start = Date.now();
  return () => {
    const now = Date.now();
    if (now - start > ms) {
      start = now;
      n = 0;
    }
    return ++n <= max;
  };
}

const handlers = {
  ping(c) {
    send(c, { t: 'pong', ts: Date.now() });
  },
  chat(c, m) {
    if (!c.chatLimit()) return send(c, { t: 'error', code: 'RATE_LIMIT' });
    const text = clean(m.text, 500);
    if (!text) return;
    const msg = { t: 'chat', from: pub(c), text, ts: Date.now(), room: null };
    if (m.room) {
      const r = rooms.get(m.room);
      if (!r || !r.members.has(c.id)) return send(c, { t: 'error', code: 'NOT_IN_ROOM' });
      msg.room = r.code;
      broadcastRoom(r, msg);
    } else {
      lobby.push(msg);
      if (lobby.length > 50) lobby.shift();
      for (const other of clients.values()) if (other.ready) send(other, msg);
    }
  },
  'room:create'(c, m) {
    leaveRoom(c);
    const r = {
      code: roomCode(),
      name: clean(m.name, 40) || `${c.nick}'s world`,
      mc: clean(m.mc, 24),
      mode: clean(m.mode, 24),
      motd: clean(m.motd, 120),
      public: m.public !== false,
      password: m.password ? crypto.createHash('sha256').update(String(m.password)).digest('hex') : null,
      host: c.id,
      members: new Set([c.id]),
      createdAt: Date.now(),
    };
    rooms.set(r.code, r);
    c.room = r.code;
    send(c, { t: 'room:created', room: roomInfo(r, true) });
  },
  'room:update'(c, m) {
    const r = rooms.get(c.room);
    if (!r || r.host !== c.id) return;
    if (m.name != null) r.name = clean(m.name, 40) || r.name;
    if (m.mc != null) r.mc = clean(m.mc, 24);
    if (m.motd != null) r.motd = clean(m.motd, 120);
    if (m.public != null) r.public = !!m.public;
    broadcastRoom(r, { t: 'room:updated', room: roomInfo(r, true) });
  },
  'room:list'(c) {
    const list = [...rooms.values()].filter((r) => r.public).sort((a, b) => b.createdAt - a.createdAt).slice(0, 200).map((r) => roomInfo(r));
    send(c, { t: 'room:list', rooms: list });
  },
  'room:join'(c, m) {
    const r = rooms.get(clean(m.code, 12).toUpperCase());
    if (!r) return send(c, { t: 'error', code: 'ROOM_NOT_FOUND', ref: 'room:join' });
    if (r.password && crypto.createHash('sha256').update(String(m.password || '')).digest('hex') !== r.password) {
      return send(c, { t: 'error', code: 'ROOM_PASSWORD', ref: 'room:join' });
    }
    if (r.members.size >= 64) return send(c, { t: 'error', code: 'ROOM_FULL', ref: 'room:join' });
    if (c.room !== r.code) leaveRoom(c);
    r.members.add(c.id);
    c.room = r.code;
    send(c, { t: 'room:joined', room: roomInfo(r, true) });
    broadcastRoom(r, { t: 'room:peer', peer: pub(c), room: roomInfo(r, true) }, c.id);
  },
  'room:leave'(c) {
    leaveRoom(c);
    send(c, { t: 'room:left' });
  },
  signal(c, m) {
    const to = clients.get(m.to);
    const r = rooms.get(c.room);
    if (!to || !r || !r.members.has(to.id)) return send(c, { t: 'error', code: 'PEER_NOT_FOUND', ref: 'signal' });
    if (!c.signalLimit()) return;
    const data = JSON.stringify(m.data || null);
    if (data.length > 8192) return;
    send(to, { t: 'signal', from: pub(c), data: JSON.parse(data) });
  },
  'relay:request'(c, m) {
    const to = clients.get(m.to);
    const r = rooms.get(c.room);
    if (!to || !r || !r.members.has(to.id)) return send(c, { t: 'error', code: 'PEER_NOT_FOUND', ref: 'relay:request' });
    if (relays.size >= MAX_RELAYS) return send(c, { t: 'error', code: 'RELAY_FULL', ref: 'relay:request', req: m.req });
    const sid = rid(8);
    const relay = { sid, keys: [rid(16), rid(16)], ends: [null, null], created: Date.now(), bytes: 0 };
    relays.set(sid, relay);
    setTimeout(() => {
      // Never paired: drop it.
      if (relays.get(sid) === relay && !(relay.ends[0] && relay.ends[1])) closeRelay(relay);
    }, 15000);
    send(c, { t: 'relay:ready', sid, key: relay.keys[0], req: m.req });
    send(to, { t: 'relay:incoming', sid, key: relay.keys[1], from: pub(c), meta: m.meta || null });
  },
};

function closeRelay(relay) {
  relays.delete(relay.sid);
  for (const e of relay.ends) if (e && e.readyState <= 1) e.close();
}

/** Pipe two relay sockets together, with optional per-stream rate limiting. */
function pairRelay(relay) {
  const [a, b] = relay.ends;
  const limit = RELAY_KBPS * 1024;
  const pipe = (from, to) => {
    let windowStart = Date.now();
    let windowBytes = 0;
    from.on('message', (data, isBinary) => {
      if (to.readyState !== 1) return;
      relay.bytes += data.length;
      to.send(data, { binary: isBinary !== false });
      // Backpressure: pause the sender when the receiver is slow.
      if (to.bufferedAmount > 4 * 1024 * 1024 && from._socket) {
        from._socket.pause();
        const resume = () => (to.bufferedAmount < 1024 * 1024 ? from._socket.resume() : setTimeout(resume, 20));
        setTimeout(resume, 20);
      }
      if (limit) {
        windowBytes += data.length;
        const elapsed = Date.now() - windowStart;
        if (elapsed > 1000) {
          windowStart = Date.now();
          windowBytes = 0;
        } else if (windowBytes > limit && from._socket) {
          from._socket.pause();
          setTimeout(() => from._socket && from._socket.resume(), 1000 - elapsed);
        }
      }
    });
  };
  pipe(a, b);
  pipe(b, a);
  for (const e of relay.ends) {
    if (e.readyState === 1) e.send(JSON.stringify({ t: 'paired' }));
  }
}

const wss = new WebSocketServer({ noServer: true, maxPayload: 1024 * 1024 });
const remote = createRemote(store, auth, wss);

async function onRequest(req, res) {
  if (req.url === '/' || req.url === '/health') {
    res.writeHead(200, { 'content-type': 'application/json', 'access-control-allow-origin': '*' });
    res.end(JSON.stringify({ name: NAME, protocol: PROTOCOL, online: clients.size, rooms: rooms.size, relays: relays.size, login: REQUIRE_LOGIN, remote: true }));
    return;
  }
  const ip = observedAddr(req);
  if (await auth.handle(req, res, ip)) return;
  if (await remote.handle(req, res)) return;
  res.writeHead(404);
  res.end();
}
const server = http.createServer(onRequest);

function observedAddr(req) {
  let ip = req.socket.remoteAddress || '';
  if (TRUST_PROXY && req.headers['x-forwarded-for']) ip = String(req.headers['x-forwarded-for']).split(',')[0].trim();
  return ip.replace(/^::ffff:/, '');
}

server.on('upgrade', (req, socket, head) => {
  if (String(req.headers.upgrade || '').toLowerCase() !== 'websocket') {
    // e.g. "Upgrade: h2c" from Java's HttpClient: ignore the upgrade and answer over HTTP/1.1.
    // Node does not parse the body of an upgrade request: read it from the socket
    // ourselves and hand the handler a stream that carries the request's fields.
    const len = Number(req.headers['content-length'] || 0);
    if (!(len >= 0 && len <= 1024 * 1024)) return socket.destroy();
    const res = new http.ServerResponse(req);
    res.shouldKeepAlive = false;
    res.assignSocket(socket);
    res.on('finish', () => {
      res.detachSocket(socket);
      socket.end();
    });
    let body = head;
    const go = () => {
      socket.removeAllListeners('data');
      const r = Readable.from(body.length ? [body.subarray(0, len)] : []);
      Object.assign(r, { method: req.method, url: req.url, headers: req.headers, socket });
      onRequest(r, res).catch(() => socket.destroy());
    };
    if (body.length >= len) return go();
    socket.on('data', (d) => {
      body = Buffer.concat([body, d]);
      if (body.length >= len) go();
    });
    return;
  }
  const url = new URL(req.url, 'http://x');
  if (url.pathname === '/ws') {
    if (clients.size >= MAX_CLIENTS) return socket.destroy();
    wss.handleUpgrade(req, socket, head, (ws) => onControl(ws, req));
    return;
  }
  if (url.pathname === '/remote') {
    wss.handleUpgrade(req, socket, head, (ws) => remote.onClient(ws));
    return;
  }
  const m = url.pathname.match(/^\/relay\/([0-9a-f]{16})$/);
  if (m) {
    const relay = relays.get(m[1]);
    const key = url.searchParams.get('k');
    const side = relay ? relay.keys.indexOf(key) : -1;
    if (!relay || side < 0 || relay.ends[side]) return socket.destroy();
    wss.handleUpgrade(req, socket, head, (ws) => {
      relay.ends[side] = ws;
      ws.on('close', () => closeRelay(relay));
      ws.on('error', () => closeRelay(relay));
      if (relay.ends[0] && relay.ends[1]) pairRelay(relay);
    });
    return;
  }
  socket.destroy();
});

function onControl(ws, req) {
  const c = {
    id: rid(6),
    ws,
    nick: 'Player',
    addr: observedAddr(req),
    ready: false,
    room: null,
    alive: true,
    msgLimit: limiter(60, 5000),
    chatLimit: limiter(5, 5000),
    signalLimit: limiter(40, 5000),
  };
  ws.on('pong', () => (c.alive = true));
  ws.on('message', (raw, isBinary) => {
    if (isBinary || !c.msgLimit()) return;
    let m;
    try {
      m = JSON.parse(raw);
    } catch (_) {
      return;
    }
    if (!m || typeof m.t !== 'string') return;
    if (!c.ready) {
      if (m.t !== 'hello') return ws.close(4001, 'hello first');
      const user = auth.verify(m.token);
      if (REQUIRE_LOGIN && !user) return ws.close(4003, 'login required');
      c.user = user ? auth.pub(user) : null;
      c.nick = user ? user.name : clean(m.nick, 24) || 'Player';
      c.client = clean(m.client, 40);
      c.ready = true;
      clients.set(c.id, c);
      send(c, { t: 'welcome', id: c.id, nick: c.nick, user: c.user, addr: c.addr, server: NAME, motd: MOTD, protocol: PROTOCOL, history: lobby.slice(-30), online: clients.size });
      return;
    }
    const fn = handlers[m.t];
    if (fn) {
      try {
        fn(c, m);
      } catch (err) {
        send(c, { t: 'error', code: 'SERVER_ERROR', message: err.message });
      }
    }
  });
  ws.on('close', () => {
    leaveRoom(c);
    clients.delete(c.id);
  });
  ws.on('error', () => {});
}

// Drop dead connections.
const heartbeat = setInterval(() => {
  for (const c of clients.values()) {
    if (!c.alive) {
      c.ws.terminate();
      continue;
    }
    c.alive = false;
    c.ws.ping();
  }
}, 30000);
heartbeat.unref();

// Minimal STUN (RFC 5389 Binding) responder on the same port over UDP, so
// launchers can learn their public UDP mapping for P2P hole punching even
// where public STUN servers are blocked.
const dgram = require('dgram');
const MAGIC = 0x2112a442;
function stunResponse(msg, rinfo) {
  if (msg.length < 20 || msg.readUInt16BE(0) !== 0x0001 || msg.readUInt32BE(4) !== MAGIC) return null;
  if (rinfo.family !== 'IPv4' && rinfo.family !== 4) return null;
  const res = Buffer.alloc(32);
  res.writeUInt16BE(0x0101, 0);
  res.writeUInt16BE(12, 2);
  res.writeUInt32BE(MAGIC, 4);
  msg.copy(res, 8, 8, 20);
  res.writeUInt16BE(0x0020, 20); // XOR-MAPPED-ADDRESS
  res.writeUInt16BE(8, 22);
  res.writeUInt8(0, 24);
  res.writeUInt8(1, 25);
  res.writeUInt16BE(rinfo.port ^ (MAGIC >>> 16), 26);
  const ip = rinfo.address.split('.').map(Number);
  res.writeUInt32BE((((ip[0] << 24) | (ip[1] << 16) | (ip[2] << 8) | ip[3]) ^ MAGIC) >>> 0, 28);
  return res;
}
const stun = dgram.createSocket('udp4');
stun.on('message', (msg, rinfo) => {
  const res = stunResponse(msg, rinfo);
  if (res) stun.send(res, rinfo.port, rinfo.address);
});
stun.on('error', (e) => console.warn('[ocn] STUN disabled:', e.message));

if (require.main === module) {
  for (const sig of ['SIGINT', 'SIGTERM']) {
    process.on(sig, () => {
      store.flush();
      process.exit(0);
    });
  }
  server.listen(PORT, HOST, () => console.log(`[ocn] ${NAME} listening on ${HOST}:${PORT}`));
  stun.bind(PORT, HOST.includes(':') ? '0.0.0.0' : HOST, () => console.log(`[ocn] STUN on udp ${PORT}`));
}

module.exports = { server, clients, rooms, relays, stunResponse, store, auth, remote };
