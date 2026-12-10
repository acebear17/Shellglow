// SPDX-License-Identifier: GPL-3.0-only
// Makes a throw-away account on the local Passbolt CE container and three passwords: v4, v5 with the
// account's own key, v5 with the organisation's shared key, on a fresh container (down -v first). Writes the
// account file the real-server test reads (ADR 0044). Test values only: nothing here is anyone's.
const { spawnSync } = require('child_process');
const fs = require('fs');
const http = require('http');
const OUT = process.argv[2];
if (!OUT) { console.log('usage: node setup.js <account.json to write>'); process.exit(1); }
const C = 'sgpassbolt-passbolt-1';
const BASE = 'http://127.0.0.1:18080';
const PASS = 'sg real test passphrase';
const EMAIL = 'sg' + Date.now() + '@example.com';
const G = 'GNUPGHOME=/tmp/sg' + Date.now();

function sh(cmd, input) {
  const r = spawnSync('docker', ['exec', '-i', C, 'sh', '-c', cmd], { input: input || '', encoding: 'utf8' });
  if (r.status !== 0) { console.log('FAILED: ' + cmd + '\n' + r.stdout + r.stderr); process.exit(1); }
  return r.stdout;
}
const gpg = (args, input) => sh(`mkdir -p -m 700 ${G.split('=')[1]}; ${G} gpg --batch --yes --pinentry-mode loopback ${args}`, input);

function req(method, path, body, cookie, csrf) {
  return new Promise((ok, no) => {
    const data = body ? JSON.stringify(body) : '';
    const headers = { Accept: 'application/json' };
    if (body) { headers['Content-Type'] = 'application/json'; headers['Content-Length'] = Buffer.byteLength(data); }
    if (cookie) headers.Cookie = cookie;
    if (csrf) headers['X-CSRF-Token'] = csrf;
    const r = http.request(BASE + path, { method, headers }, res => {
      let b = ''; res.on('data', d => b += d); res.on('end', () => ok({ status: res.statusCode, headers: res.headers, body: b }));
    });
    r.on('error', no); r.end(data);
  });
}
function must(a, what) {
  if (a.status >= 300) { console.log(what + ' -> ' + a.status + ' ' + a.body.slice(0, 1500)); process.exit(1); }
  return JSON.parse(a.body).body;
}

(async () => {
  // The account's key, locked with a passphrase as Passbolt's recovery kit holds it.
  gpg(`--passphrase '${PASS}' --quick-gen-key 'Sg Test <${EMAIL}>' ed25519 sign,cert never`);
  const fpr = gpg(`--with-colons --list-keys '${EMAIL}'`).split('\n').find(l => l.startsWith('fpr')).split(':')[9];
  gpg(`--passphrase '${PASS}' --quick-add-key ${fpr} cv25519 encr never`);
  const pub = gpg(`--armor --export ${fpr}`);
  const priv = gpg(`--passphrase '${PASS}' --armor --export-secret-keys ${fpr}`);

  // Registered as an admin, its setup completed with that key.
  const out = sh(`su -s /bin/sh -c "/usr/share/php/passbolt/bin/cake passbolt register_user -u ${EMAIL} -f Sg -l Test -r admin" www-data`);
  const ids = out.match(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g);
  if (!ids || ids.length < 2) { console.log('no setup link: ' + out); process.exit(1); }
  const [uid, token] = ids;
  must(await req('POST', `/setup/complete/${uid}.json`, { authenticationtoken: { token }, gpgkey: { armored_key: pub }, user: { locale: 'en-UK' } }), 'setup');

  // Signed in with GPGAuth.
  const one = await req('POST', '/auth/login.json', { data: { gpg_auth: { keyid: fpr } } });
  const sealed = decodeURIComponent((one.headers['x-gpgauth-user-auth-token'] || '').replace(/\\\+/g, ' '));
  if (!sealed) { console.log('no auth token', one.status, one.headers, one.body.slice(0, 500)); process.exit(1); }
  const userToken = gpg(`--passphrase '${PASS}' --decrypt 2>/dev/null; true`, sealed).trim();
  const two = await req('POST', '/auth/login.json', { data: { gpg_auth: { keyid: fpr, user_token_result: userToken } } });
  const jar = {};
  const take = a => (a.headers['set-cookie'] || []).forEach(c => { const [kv] = c.split(';'); const i = kv.indexOf('='); jar[kv.slice(0, i)] = kv.slice(i + 1); });
  take(two);
  if (!jar.passbolt_session) { console.log('not signed in', two.status, two.headers, two.body.slice(0, 500)); process.exit(1); }
  const cookie = () => Object.entries(jar).map(([k, v]) => k + '=' + v).join('; ');
  const me = await req('GET', '/users/me.json', null, cookie()); take(me);
  const meBody = must(me, 'me');
  const csrf = () => decodeURIComponent(jar.csrfToken || '');
  const get = async p => { const a = await req('GET', p, null, cookie()); take(a); return must(a, p); };
  const post = async (p, b) => { const a = await req('POST', p, b, cookie(), csrf()); take(a); return must(a, p); };

  const types = await get('/resource-types.json');
  const type = slug => { const t = types.find(t => t.slug === slug); if (!t) { console.log('no type ' + slug); process.exit(1); } return t.id; };
  const seal = (to, text) => gpg(`--trust-model always --armor --encrypt -r ${to}`, text);

  // v4: details in the clear, the secret encrypted to the account.
  const v4 = await post('/resources.json', {
    name: 'Shellglow v4', username: 'sg-user-v4', uri: 'https://v4.example.com', description: '',
    resource_type_id: type('password-and-description'),
    secrets: [{ data: seal(fpr, JSON.stringify({ password: 'v4 secret "real"', description: 'kept in the secret' })) }],
  });

  // v5 with the organisation's shared key, of which the server and the account each keep a copy.
  gpg(`--passphrase '' --quick-gen-key 'Passbolt Metadata Key <no-reply@passbolt.local>' ed25519 sign,cert never`);
  const mfpr = gpg(`--with-colons --list-keys no-reply@passbolt.local`).split('\n').find(l => l.startsWith('fpr')).split(':')[9];
  gpg(`--passphrase '' --quick-add-key ${mfpr} cv25519 encr never`);
  const mpub = gpg(`--armor --export ${mfpr}`);
  const mpriv = gpg(`--passphrase '' --armor --export-secret-keys ${mfpr}`);
  const verify = await get('/auth/verify.json');
  gpg('--import', verify.keydata);
  const copy = JSON.stringify({ object_type: 'PASSBOLT_METADATA_PRIVATE_KEY', domain: BASE, fingerprint: mfpr, armored_key: mpriv, passphrase: '' });
  const mkey = await post('/metadata/keys.json', {
    armored_key: mpub, fingerprint: mfpr,
    metadata_private_keys: [{ user_id: null, data: seal(verify.fingerprint, copy) }, { user_id: meBody.id, data: seal(fpr, copy) }],
  });
  // Both kinds may be made.
  const kinds = await get('/metadata/types/settings.json');
  await post('/metadata/types/settings.json', Object.assign({}, kinds, {
    default_resource_types: 'v5', allow_creation_of_v5_resources: true, allow_creation_of_v4_resources: true,
    allow_v4_v5_upgrade: false, allow_v5_v4_downgrade: false,
  }));

  // v5 with the account's own key.
  const v5type = type('v5-default');
  const details = (name, user, uri) => JSON.stringify({
    object_type: 'PASSBOLT_RESOURCE_METADATA', resource_type_id: v5type, name, username: user, uris: [uri], description: 'v5 details',
  });
  const secret5 = p => JSON.stringify({ object_type: 'PASSBOLT_SECRET_DATA', resource_type_id: v5type, password: p, description: '' });
  const v5own = await post('/resources.json', {
    resource_type_id: v5type, metadata: seal(fpr, details('Shellglow v5 own', 'sg-user-v5', 'https://v5.example.com')),
    metadata_key_id: meBody.gpgkey.id, metadata_key_type: 'user_key', secrets: [{ data: seal(fpr, secret5('v5 own secret')) }],
  });

  const v5shared = await post('/resources.json', {
    resource_type_id: v5type, metadata: seal(mfpr, details('Shellglow v5 shared', 'sg-user-shared', 'https://shared.example.com')),
    metadata_key_id: mkey.id, metadata_key_type: 'shared_key', secrets: [{ data: seal(fpr, secret5('v5 shared secret')) }],
  });

  fs.writeFileSync(OUT, JSON.stringify({
    address: 'https://127.0.0.1:18080', plain: BASE, key: priv, passphrase: PASS,
    v4: v4.id, v5own: v5own.id, v5shared: v5shared.id,
  }, null, 1));
  console.log('ok', { uid, v4: v4.id, v5own: v5own.id, v5shared: v5shared.id });
})().catch(e => { console.log('ERR', e); process.exit(1); });
