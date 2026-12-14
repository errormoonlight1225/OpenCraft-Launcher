'use strict';
/**
 * OC remote service: lets a Minecraft server (through a plugin, a mod or any
 * HTTP client) send commands to the launchers of players on it – install a
 * mod, list mods, run a cheat check, show a message, …
 *
 * Nothing happens without the player: the launcher only connects after the
 * player turned the remote service on and accepted the disclaimer, asks before
 * trusting each server, and only runs the command types the player allowed.
 *
 * Server owners (signed in with an OC session token):
 *   GET    /api/remote/servers                     → { servers }
 *   POST   /api/remote/servers   { name, address } → { server }        (server.claim = code to put in the MOTD)
 *   POST   /api/remote/servers/:id/verify          → { server, key }   (pings the server, checks the MOTD, issues a key)
 *   DELETE /api/remote/servers/:id                 → { ok }
 *
 * Game-server API (Authorization: Bearer <server key>):
 *   GET  /api/remote/v1/server                     → { server }
 *   GET  /api/remote/v1/players                    → { players: [{ player, verified, mc, loader, caps, since }] }
 *        verified: the launcher is signed in to OpenCraft with this Minecraft account
 *        (正版 / 外置 session verification), not just claiming the name.
 *   POST /api/remote/v1/command { player, command, args?, timeout? }
 *        → { ok, result } | { ok: false, error }   (player "*" → { results: { name: {…} } })
 *
 * Launcher channel (WebSocket /remote, JSON):
 *   → attach  { address, player, mc, loader, client, token? }   ← server { server } | none
 *   → consent { allow, caps }                            (commands flow only after allow)
 *   ← cmd     { id, command, args }                      → result { id, ok, result?, error? }
 *   → detach  {}
 */
const crypto = require('crypto');
const dns = require('dns').promises;
const net = require('net');
const { json, readJson, bearer, keyedLimiter, HttpError, isInternal, allowPrivate } = require('./http-util');

const sha256 = (s) => crypto.createHash('sha256').update(s).digest('hex');
const rid = (n) => crypto.randomBytes(n).toString('hex');
const COMMAND_RE = /^[a-z][a-z0-9_.:-]{0,47}$/;

/* ---------------- Minecraft server list ping ---------------- */

function varint(n) {
  const out = [];
  n >>>= 0;
  do {
    let b = n & 0x7f;
    n >>>= 7;
    if (n) b |= 0x80;
    out.push(b);
  } while (n);
  return Buffer.from(out);
}

function readVarint(buf, off) {
  let n = 0;
  let shift = 0;
  for (let i = 0; i < 5; i++) {
    if (off + i >= buf.length) return null;
    const b = buf[off + i];
    n |= (b & 0x7f) << shift;
    if (!(b & 0x80)) return [n >>> 0, i + 1];
    shift += 7;
  }
  throw new Error('bad varint');
}

function packet(id, payload) {
  const body = Buffer.concat([varint(id), payload]);
  return Buffer.concat([varint(body.length), body]);
}

function mcString(s) {
  const b = Buffer.from(s, 'utf8');
  return Buffer.concat([varint(b.length), b]);
}

/** Status ping → parsed status JSON. */
function ping(host, port, timeout = 6000) {
  return new Promise((resolve, reject) => {
    const sock = net.connect({ host, port });
    let buf = Buffer.alloc(0);
    const done = (err, v) => {
      sock.destroy();
      clearTimeout(t);
      err ? reject(err) : resolve(v);
    };
    const t = setTimeout(() => done(new Error('timeout')), timeout);
    sock.on('connect', () => {
      const port2 = Buffer.alloc(2);
      port2.writeUInt16BE(port);
      sock.write(packet(0, Buffer.concat([varint(0xffffffff), mcString(host), port2, varint(1)])));
      sock.write(packet(0, Buffer.alloc(0)));
    });
    sock.on('data', (d) => {
      buf = Buffer.concat([buf, d]);
      if (buf.length > 1 << 20) return done(new Error('response too large'));
      try {
        const len = readVarint(buf, 0);
        if (!len || buf.length < len[0] + len[1]) return;
        let off = len[1];
        const id = readVarint(buf, off);
        off += id[1];
        const slen = readVarint(buf, off);
        off += slen[1];
        done(null, JSON.parse(buf.slice(off, off + slen[0]).toString('utf8')));
      } catch (e) {
        done(e);
      }
    });
    sock.on('error', (e) => done(e));
  });
}

/** Flatten a chat component (or legacy string) to plain text. */
function plain(c) {
  if (c == null) return '';
  if (typeof c === 'string') return c.replace(/§./g, '');
  if (Array.isArray(c)) return c.map(plain).join('');
  return plain(c.text || '') + (Array.isArray(c.extra) ? c.extra.map(plain).join('') : '');
}

/* ---------------- addresses ---------------- */

function parseAddress(s) {
  s = String(s || '').trim().toLowerCase();
  if (!s || s.length > 255) return null;
  let host = s;
  let port = null;
  const m = s.match(/^\[([^\]]+)\](?::(\d+))?$/) || s.match(/^([^:]+)(?::(\d+))?$/);
  if (!m) return null;
  host = m[1];
  if (m[2]) port = Number(m[2]);
  if (port !== null && !(port > 0 && port < 65536)) return null;
  if (!/^[a-z0-9.\-:]+$/.test(host)) return null;
  return { host, port };
}

/** host:port actually connected to, following the _minecraft._tcp SRV record like the game does. */
async function resolveTarget(a) {
  if (a.port) return { host: a.host, port: a.port };
  try {
    const srv = await dns.resolveSrv(`_minecraft._tcp.${a.host}`);
    if (srv.length) return { host: srv[0].name.toLowerCase().replace(/\.$/, ''), port: srv[0].port };
  } catch (_) {
    // no SRV record
  }
  return { host: a.host, port: 25565 };
}

async function ipsOf(host) {
  if (net.isIP(host)) return [host];
  try {
    return (await dns.lookup(host, { all: true })).map((x) => x.address);
  } catch (_) {
    return [];
  }
}

/* ---------------- service ---------------- */

function createRemote(store, auth, wss, opts = {}) {
  const d = store.data;
  d.remoteServers = d.remoteServers || {};
  const sessions = new Map(); // sid -> session
  const waiting = new Map(); // cmd id -> { resolve, timer }
  const limitOwner = keyedLimiter(30, 60_000);
  const limitApi = keyedLimiter(opts.apiPerMinute || 600, 60_000);
  const pingFn = opts.ping || ping;

  const view = (s, full) => {
    const o = { id: s.id, name: s.name, address: s.address, verified: !!s.verified, created: s.created };
    if (full) o.claim = s.claim;
    return o;
  };

  async function refreshTargets(s) {
    const a = parseAddress(s.address);
    const t = await resolveTarget(a);
    s.targets = [`${a.host}:${a.port || 25565}`, `${t.host}:${t.port}`];
    s.ips = (await ipsOf(t.host)).map((ip) => `${ip}:${t.port}`);
  }

  /** Find the verified server a player's game connected to. */
  async function match(address) {
    const a = parseAddress(address);
    if (!a) return null;
    const key = `${a.host}:${a.port || 25565}`;
    const list = Object.values(d.remoteServers).filter((s) => s.verified);
    let hit = list.find((s) => (s.targets || []).includes(key));
    if (hit) return hit;
    const ips = (await ipsOf(a.host)).map((ip) => `${ip}:${a.port || 25565}`);
    hit = list.find((s) => (s.ips || []).some((x) => ips.includes(x)));
    return hit || null;
  }

  function serverByKey(req) {
    const k = bearer(req);
    if (!k) return null;
    const h = sha256(k);
    return Object.values(d.remoteServers).find((s) => s.verified && s.keyHash === h) || null;
  }

  function playersOf(server) {
    return [...sessions.values()].filter((x) => x.server === server.id && x.allowed);
  }

  function runCommand(sess, command, args, timeoutMs) {
    return new Promise((resolve) => {
      const cap = command.split(/[.:]/)[0];
      if (sess.caps && !sess.caps.includes(cap) && !['ping', 'info', 'message'].includes(command)) {
        return resolve({ ok: false, error: 'CAP_DENIED' });
      }
      const id = rid(8);
      const timer = setTimeout(() => {
        waiting.delete(id);
        resolve({ ok: false, error: 'TIMEOUT' });
      }, timeoutMs);
      waiting.set(id, { resolve, timer, sid: sess.sid });
      sess.ws.send(JSON.stringify({ t: 'cmd', id, command, args }));
    });
  }

  async function handleOwner(req, res, p) {
    const u = auth.verify(bearer(req));
    if (!u) throw new HttpError(401, 'UNAUTHORIZED', '请先登录 OC 账号');
    if (!limitOwner(u.id)) throw new HttpError(429, 'RATE_LIMIT');
    const mine = () => Object.values(d.remoteServers).filter((s) => s.owner === u.id);
    if (p === '/api/remote/servers' && req.method === 'GET') return json(res, 200, { servers: mine().map((s) => view(s, true)) });
    if (p === '/api/remote/servers' && req.method === 'POST') {
      const body = await readJson(req);
      const a = parseAddress(body.address);
      if (!a) throw new HttpError(400, 'BAD_ADDRESS', '服务器地址无效');
      if (mine().length >= 10) throw new HttpError(400, 'TOO_MANY', '每个账号最多登记 10 个服务器');
      const s = {
        id: rid(6),
        owner: u.id,
        name: String(body.name || a.host).slice(0, 40),
        address: a.port ? `${a.host}:${a.port}` : a.host,
        claim: `oc-${rid(4)}`,
        verified: false,
        created: Date.now(),
      };
      d.remoteServers[s.id] = s;
      store.save();
      return json(res, 200, { server: view(s, true) });
    }
    const m = p.match(/^\/api\/remote\/servers\/([0-9a-f]{12})(\/verify)?$/);
    const s = m && d.remoteServers[m[1]];
    if (!s || s.owner !== u.id) throw new HttpError(404, 'NOT_FOUND');
    if (req.method === 'DELETE' && !m[2]) {
      delete d.remoteServers[s.id];
      for (const x of sessions.values()) if (x.server === s.id) x.ws.close(4000, 'server removed');
      store.save();
      return json(res, 200, { ok: true });
    }
    if (req.method === 'POST' && m[2]) {
      const a = parseAddress(s.address);
      const t = await resolveTarget(a);
      if (!allowPrivate() && (await ipsOf(t.host)).some(isInternal)) {
        throw new HttpError(400, 'PRIVATE_ADDRESS', '服务器地址指向内网，此联机服务器不允许（自建时可设置 OCN_ALLOW_PRIVATE=1）');
      }
      let st;
      try {
        st = await pingFn(t.host, t.port);
      } catch (e) {
        throw new HttpError(502, 'PING_FAILED', `无法连接到服务器 ${t.host}:${t.port}（${e.message}）`);
      }
      if (!plain(st.description).includes(s.claim)) {
        throw new HttpError(400, 'CLAIM_NOT_FOUND', `服务器 MOTD 中没有找到验证码 ${s.claim}。把它临时加到 MOTD（或在插件里执行 /oc claim ${s.claim}）后重试`);
      }
      const key = `ocs_${rid(24)}`;
      s.keyHash = sha256(key);
      s.verified = true;
      s.verifiedAt = Date.now();
      await refreshTargets(s);
      store.save();
      return json(res, 200, { server: view(s, true), key });
    }
    throw new HttpError(405, 'METHOD');
  }

  async function handleApi(req, res, p) {
    const s = serverByKey(req);
    if (!s) throw new HttpError(401, 'BAD_KEY', '服务器密钥无效');
    if (!limitApi(s.id)) throw new HttpError(429, 'RATE_LIMIT');
    if (p === '/api/remote/v1/server' && req.method === 'GET') return json(res, 200, { server: view(s) });
    if (p === '/api/remote/v1/players' && req.method === 'GET') {
      return json(res, 200, { players: playersOf(s).map((x) => ({ player: x.player, verified: x.verified, mc: x.mc, loader: x.loader, caps: x.caps, since: x.since })) });
    }
    if (p === '/api/remote/v1/command' && req.method === 'POST') {
      const body = await readJson(req, 256 * 1024);
      const command = String(body.command || '');
      if (!COMMAND_RE.test(command)) throw new HttpError(400, 'BAD_COMMAND');
      const timeout = Math.min(Math.max(Number(body.timeout) || 20, 1), 300) * 1000;
      const args = body.args && typeof body.args === 'object' ? body.args : {};
      const player = String(body.player || '');
      if (player === '*') {
        const all = playersOf(s);
        const results = {};
        await Promise.all(all.map(async (x) => (results[x.player] = await runCommand(x, command, args, timeout))));
        return json(res, 200, { results });
      }
      // Several launchers may claim one name: prefer a verified one, then the newest.
      const target = playersOf(s)
        .filter((x) => x.player.toLowerCase() === player.toLowerCase())
        .sort((a, b) => b.verified - a.verified || b.since - a.since)[0];
      if (!target) return json(res, 404, { ok: false, error: 'PLAYER_NOT_CONNECTED' });
      return json(res, 200, await runCommand(target, command, args, timeout));
    }
    throw new HttpError(404, 'NOT_FOUND');
  }

  async function handle(req, res) {
    const p = new URL(req.url, 'http://x').pathname;
    if (!p.startsWith('/api/remote/')) return false;
    try {
      if (p.startsWith('/api/remote/v1/')) await handleApi(req, res, p);
      else await handleOwner(req, res, p);
    } catch (e) {
      json(res, e.status || 500, { error: e.code || 'SERVER_ERROR', message: e.message });
    }
    return true;
  }

  /* launcher channel */
  function onClient(ws) {
    const sess = { sid: rid(6), ws, server: null, allowed: false, caps: [], player: '', verified: false, since: Date.now() };
    sessions.set(sess.sid, sess);
    const limit = keyedLimiter(120, 10_000);
    ws.on('message', async (raw, bin) => {
      if (bin || !limit('m')) return;
      let m;
      try {
        m = JSON.parse(raw);
      } catch (_) {
        return;
      }
      if (!m || typeof m.t !== 'string') return;
      if (m.t === 'attach') {
        sess.player = String(m.player || '').slice(0, 16);
        const u = m.token ? auth.verify(String(m.token)) : null;
        sess.verified = !!u && u.kind !== 'oc' && u.name.toLowerCase() === sess.player.toLowerCase();
        sess.mc = String(m.mc || '').slice(0, 24);
        sess.loader = String(m.loader || '').slice(0, 24);
        sess.allowed = false;
        const s = await match(m.address);
        sess.server = s ? s.id : null;
        if (!s) return ws.send(JSON.stringify({ t: 'none' }));
        ws.send(JSON.stringify({ t: 'server', server: view(s) }));
      } else if (m.t === 'consent') {
        sess.allowed = !!m.allow && !!sess.server;
        sess.caps = Array.isArray(m.caps) ? m.caps.map(String).slice(0, 16) : [];
      } else if (m.t === 'detach') {
        sess.server = null;
        sess.allowed = false;
      } else if (m.t === 'result') {
        const w = waiting.get(String(m.id));
        if (!w || w.sid !== sess.sid) return;
        waiting.delete(String(m.id));
        clearTimeout(w.timer);
        w.resolve(m.ok ? { ok: true, result: m.result ?? null } : { ok: false, error: String(m.error || 'FAILED').slice(0, 500) });
      } else if (m.t === 'ping') {
        ws.send(JSON.stringify({ t: 'pong' }));
      }
    });
    const gone = () => {
      sessions.delete(sess.sid);
      for (const [id, w] of waiting) {
        if (w.sid === sess.sid) {
          clearTimeout(w.timer);
          waiting.delete(id);
          w.resolve({ ok: false, error: 'DISCONNECTED' });
        }
      }
    };
    ws.on('close', gone);
    ws.on('error', gone);
  }

  // Re-resolve server addresses now and then (DNS changes).
  setInterval(() => {
    for (const s of Object.values(d.remoteServers)) if (s.verified) refreshTargets(s).catch(() => {});
  }, 30 * 60_000).unref();

  return { handle, onClient, sessions, match };
}

module.exports = { createRemote, ping, plain, parseAddress };
