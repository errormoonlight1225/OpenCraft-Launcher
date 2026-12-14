'use strict';
/**
 * Accounts for the OpenCraft network service.
 *
 * Two ways to sign in:
 *   - OC account: username + password registered on this server (scrypt hashed).
 *   - Minecraft account: the launcher calls the session server's "join" with a
 *     server id we hand out, and we check "hasJoined" – the same handshake a
 *     Minecraft server uses. Works for Microsoft (Mojang session server) and
 *     authlib-injector (Yggdrasil) accounts; passwords never reach us.
 *     Yggdrasil identities are namespaced by the auth server's host so a
 *     third-party auth server cannot impersonate a Microsoft account.
 *
 *   POST /api/auth/register   { username, password }      → { token, user }
 *   POST /api/auth/login      { username, password }      → { token, user }
 *   POST /api/auth/mc/start   {}                          → { serverId }
 *   POST /api/auth/mc/finish  { serverId, name, api? }    → { token, user }
 *   GET  /api/auth/me         (Bearer token)              → { user }
 *   POST /api/auth/logout     (Bearer token)              → { ok }
 */
const crypto = require('crypto');
const dns = require('dns').promises;
const { json, readJson, bearer, keyedLimiter, HttpError, isInternal, allowPrivate } = require('./http-util');

const SESSION_DAYS = 30;
const YGG_HOSTS = (process.env.OCN_YGG_HOSTS || '')
  .split(',')
  .map((s) => s.trim().toLowerCase())
  .filter(Boolean);
const ALLOW_MOJANG = process.env.OCN_ALLOW_MOJANG !== '0';
const ALLOW_REGISTER = process.env.OCN_ALLOW_REGISTER !== '0';

const sha256 = (s) => crypto.createHash('sha256').update(s).digest('hex');

const scrypt = (pw, salt) =>
  new Promise((resolve, reject) =>
    crypto.scrypt(pw, salt, 64, { N: 16384, r: 8, p: 1 }, (e, k) => (e ? reject(e) : resolve(k.toString('hex')))),
  );

function createAuth(store, fetchImpl = globalThis.fetch) {
  const d = store.data;
  d.users = d.users || {};
  d.names = d.names || {};
  d.sessions = d.sessions || {};
  const pending = new Map(); // serverId -> expiry
  const limit = keyedLimiter(20, 60_000);

  const pub = (u) => (u ? { id: u.id, name: u.name, kind: u.kind, host: u.host || undefined } : null);

  function issue(u) {
    const token = crypto.randomBytes(32).toString('hex');
    d.sessions[sha256(token)] = { uid: u.id, exp: Date.now() + SESSION_DAYS * 86400_000 };
    u.lastLogin = Date.now();
    store.save();
    return { token, user: pub(u) };
  }

  function verify(token) {
    if (!token || typeof token !== 'string') return null;
    const s = d.sessions[sha256(token)];
    if (!s) return null;
    if (s.exp < Date.now()) {
      delete d.sessions[sha256(token)];
      store.save();
      return null;
    }
    return d.users[s.uid] || null;
  }

  // Periodically drop expired sessions.
  setInterval(() => {
    const now = Date.now();
    let changed = false;
    for (const [k, s] of Object.entries(d.sessions)) {
      if (s.exp < now) {
        delete d.sessions[k];
        changed = true;
      }
    }
    for (const [k, exp] of pending) if (exp < now) pending.delete(k);
    if (changed) store.save();
  }, 3600_000).unref();

  const validName = (n) => typeof n === 'string' && /^[\p{L}\p{N}_]{2,16}$/u.test(n);

  async function register(body) {
    if (!ALLOW_REGISTER) throw new HttpError(403, 'REGISTER_DISABLED', '此服务器未开放注册');
    const { username, password } = body;
    if (!validName(username)) throw new HttpError(400, 'BAD_USERNAME', '用户名需为 2–16 位字母、数字、汉字或下划线');
    if (typeof password !== 'string' || password.length < 6 || password.length > 128) throw new HttpError(400, 'BAD_PASSWORD', '密码长度需为 6–128 位');
    const key = username.toLowerCase();
    if (d.names[key]) throw new HttpError(409, 'USERNAME_TAKEN', '用户名已被占用');
    const salt = crypto.randomBytes(16).toString('hex');
    const u = { id: `oc:${crypto.randomBytes(8).toString('hex')}`, kind: 'oc', name: username, salt, hash: await scrypt(password, salt), created: Date.now() };
    d.users[u.id] = u;
    d.names[key] = u.id;
    return issue(u);
  }

  async function login(body) {
    const { username, password } = body;
    const u = typeof username === 'string' ? d.users[d.names[username.toLowerCase()]] : null;
    // Hash anyway so timing does not reveal whether the name exists.
    const h = await scrypt(String(password || ''), u ? u.salt : 'x'.repeat(32));
    if (!u || !crypto.timingSafeEqual(Buffer.from(h, 'hex'), Buffer.from(u.hash, 'hex'))) {
      throw new HttpError(401, 'BAD_CREDENTIALS', '用户名或密码错误');
    }
    return issue(u);
  }

  function mcStart() {
    const serverId = crypto.randomBytes(20).toString('hex');
    pending.set(serverId, Date.now() + 120_000);
    return { serverId };
  }

  async function mcFinish(body) {
    const { serverId, name } = body;
    const exp = pending.get(serverId);
    if (!exp || exp < Date.now()) throw new HttpError(400, 'BAD_SERVER_ID', '验证已过期，请重试');
    pending.delete(serverId);
    if (typeof name !== 'string' || !/^[A-Za-z0-9_]{1,16}$/.test(name)) throw new HttpError(400, 'BAD_NAME', '角色名无效');
    let base;
    let host = null;
    if (body.api) {
      let u;
      try {
        u = new URL(String(body.api));
      } catch (_) {
        throw new HttpError(400, 'BAD_API', '外置登录地址无效');
      }
      if (u.protocol !== 'https:') throw new HttpError(400, 'BAD_API', '外置登录地址必须是 https');
      host = u.hostname.toLowerCase();
      if (YGG_HOSTS.length && !YGG_HOSTS.includes(host)) throw new HttpError(403, 'YGG_NOT_ALLOWED', '此服务器不接受该外置登录');
      if (!allowPrivate() && !YGG_HOSTS.includes(host)) {
        // Do not let clients point the server at internal services.
        const addrs = await dns.lookup(host.replace(/^\[|\]$/g, ''), { all: true }).catch(() => []);
        if (!addrs.length || addrs.some((a) => isInternal(a.address))) throw new HttpError(400, 'BAD_API', '外置登录地址无效');
      }
      base = `${u.origin}${u.pathname.replace(/\/$/, '')}/sessionserver/session/minecraft/hasJoined`;
    } else {
      if (!ALLOW_MOJANG) throw new HttpError(403, 'MOJANG_DISABLED', '此服务器不接受正版登录');
      base = 'https://sessionserver.mojang.com/session/minecraft/hasJoined';
    }
    const url = `${base}?username=${encodeURIComponent(name)}&serverId=${serverId}`;
    let res;
    try {
      res = await fetchImpl(url, { redirect: 'error', signal: AbortSignal.timeout(10_000) });
    } catch (e) {
      throw new HttpError(502, 'SESSION_SERVER_ERROR', `无法连接验证服务器：${e.message}`);
    }
    if (res.status !== 200) throw new HttpError(401, 'NOT_VERIFIED', '账户验证失败，请确认账户已登录且未过期');
    const p = await res.json().catch(() => null);
    if (!p || typeof p.id !== 'string' || typeof p.name !== 'string') throw new HttpError(401, 'NOT_VERIFIED', '账户验证失败');
    const id = host ? `ygg:${host}:${p.id}` : `mc:${p.id}`;
    let u = d.users[id];
    if (!u) {
      u = { id, kind: host ? 'ygg' : 'mojang', host: host || undefined, name: p.name, created: Date.now() };
      d.users[id] = u;
    }
    u.name = p.name;
    return issue(u);
  }

  async function handle(req, res, ip) {
    const url = new URL(req.url, 'http://x');
    const p = url.pathname;
    if (!p.startsWith('/api/auth/')) return false;
    try {
      if (req.method === 'GET' && p === '/api/auth/me') {
        const u = verify(bearer(req));
        if (!u) throw new HttpError(401, 'UNAUTHORIZED', '未登录');
        json(res, 200, { user: pub(u) });
        return true;
      }
      if (req.method !== 'POST') throw new HttpError(405, 'METHOD');
      if (!limit(ip)) throw new HttpError(429, 'RATE_LIMIT', '操作太频繁，请稍后再试');
      const body = await readJson(req);
      let out;
      switch (p) {
        case '/api/auth/register':
          out = await register(body);
          break;
        case '/api/auth/login':
          out = await login(body);
          break;
        case '/api/auth/mc/start':
          out = mcStart();
          break;
        case '/api/auth/mc/finish':
          out = await mcFinish(body);
          break;
        case '/api/auth/logout': {
          const t = bearer(req);
          if (t) delete d.sessions[sha256(t)];
          store.save();
          out = { ok: true };
          break;
        }
        default:
          throw new HttpError(404, 'NOT_FOUND');
      }
      json(res, 200, out);
    } catch (e) {
      json(res, e.status || 500, { error: e.code || 'SERVER_ERROR', message: e.message });
    }
    return true;
  }

  return { handle, verify, pub };
}

module.exports = { createAuth };
