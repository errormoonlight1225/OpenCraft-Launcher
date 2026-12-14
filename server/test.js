'use strict';
// End-to-end test of accounts + OC remote service, with a fake Minecraft
// server and a mocked Mojang session server. Run: npm test
const path = require('path');
const fs = require('fs');
const os = require('os');
process.env.OCN_DATA_DIR = fs.mkdtempSync(path.join(os.tmpdir(), 'ocn-test-'));
// The fake Minecraft server below listens on 127.0.0.1.
process.env.OCN_ALLOW_PRIVATE = '1';
const assert = require('assert');

// Answer Mojang hasJoined for "Notch"; everything else goes to the real fetch.
const realFetch = globalThis.fetch;
globalThis.fetch = async (url, opts) => {
  if (String(url).startsWith('https://sessionserver.mojang.com/session/minecraft/hasJoined?username=Notch&serverId=')) {
    return { status: 200, json: async () => ({ id: '069a79f444e94726a5befca90e38aaf5', name: 'Notch' }) };
  }
  return realFetch(url, opts);
};

const WebSocket = require('ws');
const srv = require('./index.js');
const net = require('net');

// fake Minecraft server answering status pings with a MOTD
let motd = 'A Minecraft Server';
const { varint } = (() => {
  function varint(n) { const o = []; n >>>= 0; do { let b = n & 0x7f; n >>>= 7; if (n) b |= 0x80; o.push(b); } while (n); return Buffer.from(o); }
  return { varint };
})();
const mc = net.createServer((s) => {
  s.once('data', () => {
    const j = Buffer.from(JSON.stringify({ version: { name: '1.21.1', protocol: 767 }, description: { text: '', extra: [{ text: motd }] } }));
    const body = Buffer.concat([varint(0), varint(j.length), j]);
    s.end(Buffer.concat([varint(body.length), body]));
  });
});

const call = async (method, path, body, token) => {
  const r = await fetch(`http://127.0.0.1:${port}${path}`, { method, headers: { 'content-type': 'application/json', ...(token ? { authorization: `Bearer ${token}` } : {}) }, body: body ? JSON.stringify(body) : undefined });
  return [r.status, await r.json()];
};
let port;
(async () => {
  await new Promise((r) => mc.listen(0, '127.0.0.1', r));
  await new Promise((r) => srv.server.listen(0, '127.0.0.1', r));
  port = srv.server.address().port;
  const mcPort = mc.address().port;

  // Java's HttpClient sends "Upgrade: h2c" on plain http: must still get an HTTP/1.1 answer.
  const raw = await new Promise((res) => {
    const c = net.connect(port, '127.0.0.1', () => c.write('GET /health HTTP/1.1\r\nHost: x\r\nConnection: Upgrade, HTTP2-Settings\r\nUpgrade: h2c\r\nHTTP2-Settings: AAMAAABkAAQCAAAAAAIAAAAA\r\n\r\n'));
    let buf = '';
    c.on('data', (d) => (buf += d));
    c.on('close', () => res(buf));
  });
  assert.ok(raw.startsWith('HTTP/1.1 200') && raw.includes('"protocol"'), raw);
  const body = JSON.stringify({ username: 'h2c用户', password: 'secret123' });
  const raw2 = await new Promise((res) => {
    const c = net.connect(port, '127.0.0.1', () => {
      c.write(`POST /api/auth/register HTTP/1.1\r\nHost: x\r\nConnection: Upgrade, HTTP2-Settings\r\nUpgrade: h2c\r\nHTTP2-Settings: AAMAAABkAAQCAAAAAAIAAAAA\r\nContent-Type: application/json\r\nContent-Length: ${Buffer.byteLength(body)}\r\n\r\n`);
      setTimeout(() => c.write(body), 50); // body in a later packet
    });
    let buf = '';
    c.on('data', (d) => (buf += d));
    c.on('close', () => res(buf));
  });
  assert.ok(raw2.startsWith('HTTP/1.1 200') && raw2.includes('h2c用户'), raw2);
  console.log('http: h2c upgrade answered over HTTP/1.1 (with body) ok');

  // register / login
  let [st, j] = await call('POST', '/api/auth/register', { username: '测试玩家', password: 'secret123' });
  assert.equal(st, 200, JSON.stringify(j));
  [st, j] = await call('POST', '/api/auth/register', { username: '测试玩家', password: 'secret123' });
  assert.equal(st, 409);
  [st, j] = await call('POST', '/api/auth/login', { username: '测试玩家', password: 'wrong' });
  assert.equal(st, 401);
  [st, j] = await call('POST', '/api/auth/login', { username: '测试玩家', password: 'secret123' });
  assert.equal(st, 200);
  const token = j.token;
  [st, j] = await call('GET', '/api/auth/me', null, token);
  assert.equal(j.user.name, '测试玩家');
  console.log('auth: register/login/me ok');

  // hello without token is refused
  const closeCode = await new Promise((res) => {
    const ws = new WebSocket(`ws://127.0.0.1:${port}/ws`);
    ws.on('open', () => ws.send(JSON.stringify({ t: 'hello', v: 1, nick: 'x' })));
    ws.on('close', (c) => res(c));
  });
  assert.equal(closeCode, 4003);
  const welcome = await new Promise((res) => {
    const ws = new WebSocket(`ws://127.0.0.1:${port}/ws`);
    ws.on('open', () => ws.send(JSON.stringify({ t: 'hello', v: 1, token })));
    ws.on('message', (m) => { res(JSON.parse(m)); ws.close(); });
  });
  assert.equal(welcome.t, 'welcome');
  assert.equal(welcome.nick, '测试玩家');
  console.log('ws: login required, welcome as account name ok');

  // remote: register server, verify via MOTD
  [st, j] = await call('POST', '/api/remote/servers', { name: 'Test', address: `127.0.0.1:${mcPort}` }, token);
  assert.equal(st, 200);
  const sid = j.server.id, claim = j.server.claim;
  [st, j] = await call('POST', `/api/remote/servers/${sid}/verify`, {}, token);
  assert.equal(st, 400, 'claim missing should fail');
  motd = `Welcome ${claim}`;
  process.env.OCN_ALLOW_PRIVATE = '0';
  [st, j] = await call('POST', `/api/remote/servers/${sid}/verify`, {}, token);
  assert.equal(j.error, 'PRIVATE_ADDRESS', 'LAN targets refused unless OCN_ALLOW_PRIVATE=1');
  process.env.OCN_ALLOW_PRIVATE = '1';
  [st, j] = await call('POST', `/api/remote/servers/${sid}/verify`, {}, token);
  assert.equal(st, 200, JSON.stringify(j));
  const key = j.key;
  console.log('remote: MOTD verification ok');

  // fake launcher attaches
  const ws = new WebSocket(`ws://127.0.0.1:${port}/remote`);
  await new Promise((r) => ws.on('open', r));
  const msgs = [];
  ws.on('message', (m) => {
    m = JSON.parse(m);
    msgs.push(m);
    if (m.t === 'server') ws.send(JSON.stringify({ t: 'consent', allow: true, caps: ['mods', 'info'] }));
    if (m.t === 'cmd') ws.send(JSON.stringify({ t: 'result', id: m.id, ok: true, result: { echo: m.command, args: m.args } }));
  });
  ws.send(JSON.stringify({ t: 'attach', address: `127.0.0.1:${mcPort}`, player: 'Steve', mc: '1.21.1', loader: 'fabric' }));
  await new Promise((r) => setTimeout(r, 300));
  assert.equal(msgs[0].t, 'server');
  [st, j] = await call('GET', '/api/remote/v1/players', null, key);
  assert.equal(j.players[0].player, 'Steve');
  [st, j] = await call('POST', '/api/remote/v1/command', { player: 'steve', command: 'mods.list', args: { x: 1 } }, key);
  assert.deepEqual(j, { ok: true, result: { echo: 'mods.list', args: { x: 1 } } });
  [st, j] = await call('POST', '/api/remote/v1/command', { player: 'Steve', command: 'anticheat.scan' }, key);
  assert.equal(j.error, 'CAP_DENIED');
  [st, j] = await call('POST', '/api/remote/v1/command', { player: '*', command: 'info' }, key);
  assert.ok(j.results.Steve.ok);
  [st, j] = await call('POST', '/api/remote/v1/command', { player: 'Alex', command: 'info' }, key);
  assert.equal(st, 404);
  [st, j] = await call('GET', '/api/remote/v1/players', null, 'ocs_wrong');
  assert.equal(st, 401);
  console.log('remote: players / command / caps / broadcast / bad key ok');

  // A launcher signed in with the Minecraft account "Notch" is "verified".
  const { serverId: sv1 } = (await call('POST', '/api/auth/mc/start', {}))[1];
  [st, j] = await call('POST', '/api/auth/mc/finish', { serverId: sv1, name: 'Notch' });
  assert.equal(st, 200, JSON.stringify(j));
  const notchToken = j.token;
  const attachAs = (player, tok) =>
    new Promise((res) => {
      const w = new WebSocket(`ws://127.0.0.1:${port}/remote`);
      w.on('open', () => w.send(JSON.stringify({ t: 'attach', address: `127.0.0.1:${mcPort}`, player, token: tok })));
      w.on('message', (m) => {
        m = JSON.parse(m);
        if (m.t === 'server') w.send(JSON.stringify({ t: 'consent', allow: true, caps: [] }));
        if (m.t === 'cmd') w.send(JSON.stringify({ t: 'result', id: m.id, ok: true, result: { from: tok ? 'real' : 'fake' } }));
      });
      setTimeout(() => res(w), 300);
    });
  const real = await attachAs('Notch', notchToken);
  const fake = await attachAs('Notch', null); // newer, but unverified
  [st, j] = await call('GET', '/api/remote/v1/players', null, key);
  assert.deepEqual(j.players.filter((p) => p.player === 'Notch').map((p) => p.verified).sort(), [false, true]);
  [st, j] = await call('POST', '/api/remote/v1/command', { player: 'Notch', command: 'info' }, key);
  assert.equal(j.result.from, 'real', 'verified session wins');
  const other = await attachAs('Steve', notchToken); // token of another name: not verified
  [st, j] = await call('GET', '/api/remote/v1/players', null, key);
  assert.ok(j.players.filter((p) => p.player === 'Steve').every((p) => !p.verified));
  real.close();
  fake.close();
  other.close();
  console.log('remote: verified player names ok');

  // Minecraft session sign-in with a mocked session server
  const { createAuth } = require('./auth.js');
  const { Store } = require('./store.js');
  const fakeFetch = async (url) => {
    assert.ok(url.startsWith('https://sessionserver.mojang.com/session/minecraft/hasJoined?username=Notch&serverId='));
    return { status: 200, json: async () => ({ id: '069a79f444e94726a5befca90e38aaf5', name: 'Notch' }) };
  };
  const a2 = createAuth(new Store(null, {}), fakeFetch);
  const http = require('http');
  const s2 = http.createServer((q, r) => a2.handle(q, r, '1')).listen(0);
  await new Promise((r) => s2.once('listening', r));
  const p2 = s2.address().port;
  const post = async (path, body) => (await fetch(`http://127.0.0.1:${p2}${path}`, { method: 'POST', body: JSON.stringify(body) })).json();
  const { serverId } = await post('/api/auth/mc/start', {});
  const out = await post('/api/auth/mc/finish', { serverId, name: 'Notch' });
  assert.equal(out.user.id, 'mc:069a79f444e94726a5befca90e38aaf5');
  assert.equal(out.user.kind, 'mojang');
  const again = await post('/api/auth/mc/finish', { serverId, name: 'Notch' });
  assert.equal(again.error, 'BAD_SERVER_ID');
  const ygg = await post('/api/auth/mc/finish', { serverId: (await post('/api/auth/mc/start', {})).serverId, name: 'Notch', api: 'http://evil.example/api' });
  assert.equal(ygg.error, 'BAD_API');
  process.env.OCN_ALLOW_PRIVATE = '0';
  for (const api of ['https://127.0.0.1/api/yggdrasil', 'https://localhost/api', 'https://[::1]/api', 'https://10.1.2.3/api']) {
    const r = await post('/api/auth/mc/finish', { serverId: (await post('/api/auth/mc/start', {})).serverId, name: 'Notch', api });
    assert.equal(r.error, 'BAD_API', api);
  }
  process.env.OCN_ALLOW_PRIVATE = '1';
  console.log('auth: minecraft session sign-in ok (+ replay / http api refused)');

  srv.store.flush();
  const saved = JSON.parse(require('fs').readFileSync(require('path').join(process.env.OCN_DATA_DIR, 'ocn.json')));
  assert.ok(Object.keys(saved.users).length === 3 && Object.keys(saved.remoteServers).length === 1);
  assert.ok(!JSON.stringify(saved).includes(key), 'server key must not be stored in clear');
  console.log('store: persisted, key hashed ok');
  fs.rmSync(process.env.OCN_DATA_DIR, { recursive: true, force: true });
  console.log('all passed');
  process.exit(0);
})().catch((e) => { console.error(e); process.exit(1); });
