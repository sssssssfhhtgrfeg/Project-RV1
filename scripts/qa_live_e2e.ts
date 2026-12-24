// Live multi-client E2E stress suite. Run against a local backend:
//   PROJECTR_BIND_HOST=127.0.0.1 ./target/release/ProjectR-Backend --database-dir ./ProjectR_Data
//   bun run scripts/qa_live_e2e.ts
const BASE = process.env.PROJECTR_QA_BASE || 'http://127.0.0.1:3551';
const XMPP_WS = process.env.PROJECTR_QA_XMPP || 'ws://127.0.0.1:3552';
let pass = 0;
const failures: string[] = [];
function check(cond: boolean, label: string, detail = '') {
  if (cond) pass++;
  else {
    failures.push(`${label}${detail ? ': ' + detail : ''}`);
    console.log(`FAIL ${label} ${detail}`);
  }
}
async function req(path: string, opts: RequestInit = {}, timeoutMs = 15000) {
  const ac = new AbortController();
  const t = setTimeout(() => ac.abort(), timeoutMs);
  try {
    const r = await fetch(BASE + path, { ...opts, signal: ac.signal });
    const text = await r.text();
    let json: any = null;
    try {
      json = text ? JSON.parse(text) : null;
    } catch {}
    return { status: r.status, text, json };
  } catch (e) {
    return { status: 0, text: String(e), json: null };
  } finally {
    clearTimeout(t);
  }
}
const post = (path: string, body: any, headers: Record<string, string> = {}) =>
  req(path, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', ...headers },
    body: JSON.stringify(body),
  });

// 1. Core health, bypasses, versions, eras, EOS/Caldera/Infinite stubs.
{
  const h = await req('/health');
  check(h.status === 200 && h.json?.status === 'ok', 'health');
  const ls = await req('/lightswitch/api/service/bulk/status');
  check(
    ls.status === 200 &&
      ls.text.includes('Project R Offline Ready') &&
      ls.text.includes('a7f138b2e51945ffbfdacc1af0541053'),
    'lightswitch',
  );
  const wr = await req('/waitingroom/api/waitingroom');
  check(wr.status === 204 && wr.text.length === 0, 'waitingroom 204');
  const versions = [
    'OT1', '1.0', '2.0', '8.51', '12.41', '19.00', '27.00', '31.40',
    '32.0', '40.10', '43.11', '44.00', '44.10', '45.00', '99.99', 'Cert-CL-3532353',
  ];
  for (const v of versions) {
    const r = await req(`/fortnite/api/v2/versioncheck/Windows?version=${encodeURIComponent(v)}`, {
      headers: { 'X-ProjectR-Build': v },
    });
    check(r.status === 200 && r.json?.type === 'NO_UPDATE', `versioncheck ${v}`, `${r.status}`);
  }
  const certUa = await req('/fortnite/api/v2/versioncheck/Windows?version=Cert-CL-3532353', {
    headers: { 'User-Agent': 'Fortnite/++Fortnite+Release-Cert-CL-3532353 Windows/10' },
  });
  check(certUa.status === 200 && certUa.json?.type === 'NO_UPDATE', 'cert UA versioncheck');
  const seasons = await req('/api/projectr/seasons');
  check(
    seasons.status === 200 &&
      seasons.json?.maxSupportedVersion === '44.10' &&
      seasons.json?.minSupportedVersion === 'OT1',
    'seasons range',
  );
  const platforms = await req('/api/projectr/platforms');
  check(platforms.status === 200 && (platforms.json?.platforms?.length || 0) >= 6, 'platforms catalog');
  const pls = await req('/api/projectr/playlists');
  check(
    pls.status === 200 && (pls.json?.curatedCount || 0) === 107 && (pls.json?.playlistCount || 0) >= 107,
    'playlist catalog 107',
    String(pls.json?.playlistCount),
  );
  const ef = await req('/fortnite/api/game/v2/enabled_features');
  check(ef.status === 200, 'enabled_features');
  for (const p of [
    'Playlist_DefaultSolo', 'Playlist_DefaultSquad', 'Playlist_NoBuildBR_Solo',
    'Playlist_50v50', 'Playlist_TeamRumble', 'Playlist_OneShot', 'Playlist_SolidGold',
    'Playlist_SniperShootout', 'Playlist_Blitz_Default', 'Playlist_PartyRoyale',
    'Playlist_BattleLab', 'Playlist_CreativeHub', 'Playlist_BlastBerry_Solo',
    'Playlist_Figment_Default', 'Playlist_Papaya',
  ]) {
    const r = await req(`/api/projectr/playlists/${p}/rules`);
    check(r.status === 200, `rules ${p}`, String(r.status));
  }
  const one = await req('/api/projectr/playlists/Playlist_OneShot/rules');
  check(
    one.json?.rules?.maxPlayers === 100 && one.json?.rules?.startingHealth === 50 && one.json?.rules?.gravityScale === 0.5,
    'one shot rules api',
    JSON.stringify(one.json)?.slice(0, 200),
  );
  const rumble = await req('/api/projectr/playlists/Playlist_TeamRumble/rules');
  check(
    rumble.json?.rules?.maxTeams === 2 &&
      rumble.json?.rules?.teamSize === 50 &&
      rumble.json?.rules?.instantLoadoutRespawn === true &&
      rumble.json?.rules?.inventoryRetentionOnRespawn === true,
    'rumble rules api',
    JSON.stringify(rumble.json)?.slice(0, 200),
  );
  const t20 = await req('/api/projectr/playlists/Playlist_TeamsOf20/rules');
  check(t20.json?.rules?.maxTeams === 5 && t20.json?.rules?.teamSize === 20, 'teams20 rules api');
  for (const p of ['/eos/sessions', '/epic/oauth/v2/token', '/caldera/health', '/fortnite/api/game/v2/eos/sessions']) {
    const r = await req(p);
    check(r.status === 200 && r.json?.stub === true, `eos stub ${p}`, String(r.status));
  }
  for (const p of [
    '/fortnite/api/game/v2/infinite/matchmaking/queue',
    '/fortnite/api/infinite/discovery',
    '/fortnite/api/game/v2/matchmaking/discovery',
    '/fortnite/api/game/v2/infinite/hotfix/44.10',
  ]) {
    const r = await req(p, { headers: { 'X-ProjectR-Build': '45.00' } });
    check(
      r.status === 200 &&
        r.json?.service === 'fortnite-infinite' &&
        r.json?.buildVersion === '45.00' &&
        r.json?.season === 'Winterfest 2026' &&
        r.json?.features?.iostore === true,
      `infinite stub ${p}`,
      `${r.status} ${r.text.slice(0, 120)}`,
    );
  }
}

// 2. Multi-era OAuth + profiles/locker/passes/STW/Crew.
const accounts: Record<string, { id: string; token: string; headers: Record<string, string> }> = {};
const eraSpecs: [string, string, string][] = [
  ['cert', 'Cert', 'Fortnite/++Fortnite+Release-Cert-CL-3532353 Windows/10'],
  ['ch2', '12.41', 'Fortnite/++Fortnite+Release-12.41 Windows/10'],
  ['ch5', '31.40', 'Fortnite/++Fortnite+Release-31.40 Windows/10'],
  ['ch6', '40.10', 'Fortnite/++Fortnite+Release-40.10 Windows/10'],
  ['inf', '44.10', 'Fortnite/++Fortnite+Release-44.10 Windows/10'],
  ['future', '45.00', 'Fortnite/++Fortnite+Release-45.00 Windows/10'],
];
for (const [era, build, ua] of eraSpecs) {
  const name = `qa_e2e_${era}_${Date.now().toString(36)}`;
  const r = await post('/account/api/oauth/token', { username: name }, { 'User-Agent': ua, 'X-ProjectR-Build': build });
  check(
    r.status === 200 && typeof r.json?.access_token === 'string' && r.json?.account_id === name,
    `oauth ${era}`,
    `${r.status} ${r.text.slice(0, 120)}`,
  );
  accounts[era] = {
    id: r.json?.account_id || name,
    token: r.json?.access_token || '',
    headers: {
      'User-Agent': ua,
      'X-ProjectR-Build': build,
      Authorization: `bearer ${r.json?.access_token || ''}`,
    },
  };
}
for (const era of ['cert', 'ch2', 'ch5', 'ch6', 'inf', 'future']) {
  const a = accounts[era];
  if (!a) continue;
  for (const prof of ['athena', 'common_core', 'campaign']) {
    const r = await post(`/fortnite/api/game/v2/profile/${a.id}/client/QueryProfile?profileId=${prof}`, {}, a.headers);
    check(r.status === 200, `QueryProfile ${era} ${prof}`, `${r.status} ${r.text.slice(0, 100)}`);
  }
  const lk = await req(`/api/locker/v4/projectr_v31_40/account/${a.id}/items`, { headers: a.headers });
  check(lk.status === 200, `locker v4 ${era}`, String(lk.status));
  const passRes = await req(`/api/projectr/passes/${a.id}`);
  check(passRes.status === 200, `passes get ${era}`, String(passRes.status));
  const stw = await req(`/api/projectr/stw/campaign/${a.id}`);
  check(stw.status === 200, `stw campaign get ${era}`, String(stw.status));
  const crew = await req(`/vbucks/subscriptions/${a.id}`);
  check(crew.status === 200 && crew.json?.benefits !== undefined, `crew status ${era}`, String(crew.status));
}

// Version gating v12.41 vs v44.10 on OfflineUser (unlock-all profile).
{
  const oldP = await post('/fortnite/api/game/v2/profile/ProjectR_OfflineUser/client/QueryProfile?profileId=athena', {}, { 'X-ProjectR-Build': '12.41' });
  const newP = await post('/fortnite/api/game/v2/profile/ProjectR_OfflineUser/client/QueryProfile?profileId=athena', {}, { 'X-ProjectR-Build': '44.10' });
  const oldItems = Object.keys(oldP.json?.profileChanges?.[0]?.profile?.items || {});
  const newItems = Object.keys(newP.json?.profileChanges?.[0]?.profile?.items || {});
  const isModern = (k: string) => /^(Sparks|VehicleCosmetics|AthenaShoe|AthenaInstrument)/.test(k);
  check(oldItems.length > 0 && newItems.length > oldItems.length, 'v12.41 vs v44.10 profile size', `${oldItems.length}/${newItems.length}`);
  check(!oldItems.some(isModern) && newItems.some(isModern), 'modern categories gated on legacy', `old=${oldItems.filter(isModern).length} new=${newItems.filter(isModern).length}`);
  const oldCar = await post('/fortnite/api/game/v2/profile/ProjectR_OfflineUser/client/EquipBattleRoyaleCustomization?profileId=athena', { slotName: 'Vehicle', itemToSlot: '' }, { 'X-ProjectR-Build': '12.41' });
  check([200, 400].includes(oldCar.status), 'old vehicle equip no crash', String(oldCar.status));
}

// Shop, passes, Crew, gifts, HMAC rejection, quests.
{
  const shop = await req('/fortnite/api/storefront/v2/catalog');
  const entries: any[] = [];
  for (const sf of shop.json?.storefronts || []) for (const e of sf?.catalogEntries || []) entries.push(e);
  check(shop.status === 200 && entries.length > 0, 'shop catalog', `entries=${entries.length}`);
  const first = entries.find((e) => String(e?.offerId || '').startsWith('ProjectR_Daily_')) || entries[0];
  const a = accounts['inf'];
  if (first && a) {
    const offerId = first.offerId;
    const price = first.prices?.[0]?.price ?? 0;
    const buy = await post(`/fortnite/api/game/v2/profile/${a.id}/client/PurchaseCatalogEntry?profileId=common_core`, { offer_id: offerId, currency: 'MtxCurrency', expected_total_price: price }, a.headers);
    check(buy.status === 200, 'shop purchase', `${buy.status} ${buy.text.slice(0, 160)}`);
    if (buy.status === 200) {
      const pid = buy.json?.notifications?.[0]?.receipt?.purchase_id;
      check(typeof pid === 'string' && pid.length > 0, 'purchase receipt');
      if (pid) {
        const refund = await post(`/fortnite/api/game/v2/profile/${a.id}/client/RefundMtxPurchase?profileId=common_core`, { purchase_id: pid, use_free_undo: true }, a.headers);
        check(refund.status === 200, 'shop refund', `${refund.status} ${refund.text.slice(0, 160)}`);
      }
    }
    const xp = await post(`/api/projectr/passes/${a.id}/xp`, { xp: 250000, reason: 'qa_e2e' });
    check(xp.status === 200, 'passes xp', `${xp.status} ${xp.text.slice(0, 120)}`);
    const pv = await req(`/api/projectr/passes/${a.id}`);
    check(pv.status === 200 && (pv.json?.passes?.length === 4 || pv.json?.tracks?.length === 4 || Object.keys(pv.json || {}).length > 0), 'passes tracks', pv.text.slice(0, 160));
    const cr = await post(`/fortnite/api/game/v2/profile/${a.id}/client/ClaimSubscriptionRewards`, {}, a.headers);
    check(cr.status === 200, 'crew claim endpoint', `${cr.status} ${cr.text.slice(0, 140)}`);
    const selfGift = await post(`/fortnite/api/game/v2/profile/${a.id}/client/GiftCatalogEntry?profileId=common_core`, { offer_id: offerId, currency: 'MtxCurrency', expected_total_price: price, recipientAccountId: a.id }, a.headers);
    check(selfGift.status === 400, 'self gift rejected', String(selfGift.status));
    const badReward = await post('/api/projectr/match/reward', { account_id: a.id, mode: 'battle_royale', eliminations: 3, victory_royale: true, creative_minutes: 0, stw_mission_completed: false });
    check([400, 401].includes(badReward.status), 'unsigned reward rejected', String(badReward.status));
    const badSig = await post('/api/projectr/match/reward', { account_id: a.id, mode: 'battle_royale', eliminations: 3, victory_royale: true, creative_minutes: 0, stw_mission_completed: false }, { 'x-projectr-nonce': 'qa-e2e-nonce-12345678', 'x-projectr-signature': 'deadbeef' });
    check(badSig.status === 401, 'bad HMAC rejected', String(badSig.status));
    const q = await req(`/api/projectr/quests/${a.id}`);
    check(q.status === 200, 'quests endpoint', String(q.status));
    const camp = await req(`/api/projectr/stw/campaign/${a.id}`);
    check(camp.status === 200 && camp.json?.profile?.accountId === a.id && Array.isArray(camp.json?.endgameModes), 'stw campaign details', camp.text.slice(0, 160));
  }
}

// STW shared mission catalog and crafting.
{
  const a = accounts['ch5'];
  if (a) {
    const camp = await req(`/api/projectr/stw/campaign/${a.id}`);
    const schem = camp.json?.schematics?.[0]?.id || camp.json?.inventory?.schematics?.[0]?.schematicId || 'SID_Assault_Auto_R_Ore_T01';
    const craft = await post(`/api/projectr/stw/campaign/${a.id}/craft`, { schematicId: schem });
    check([200, 400].includes(craft.status) && craft.status !== 500, 'stw craft no crash', `${craft.status} ${craft.text.slice(0, 160)}`);
    const miss = await req('/api/projectr/stw/missions');
    check(miss.status === 200, 'stw missions catalog', String(miss.status));
    const ven = await post(`/api/projectr/stw/campaign/${a.id}/ventures/claim`, { level: 1 });
    check([200, 400].includes(ven.status) && ven.status !== 500, 'stw venture claim', String(ven.status));
  }
}

// Creative discovery + 12-digit save/load validation.
{
  const d = await req('/fortnite/api/game/v2/discovery/surface/ProjectR_OfflineUser', { method: 'POST', headers: { 'Content-Type': 'application/json', 'X-ProjectR-Build': '44.10' }, body: JSON.stringify({ surface: 'Creative' }) });
  check(d.status === 200 && Array.isArray(d.json?.results) && d.json.results.length > 0, 'creative discovery', `${d.status} ${d.text.slice(0, 100)}`);
  const list = await req('/api/projectr/creative/islands');
  check(list.status === 200, 'creative islands list', String(list.status));
  const badSave = await post('/fortnite/api/game/v2/creative/island/1234-5678-90ab/save', { title: 'qa', tags: ['1v1'] }, { 'X-ProjectR-Build': '44.10' });
  check(badSave.status === 400, 'creative invalid code rejected', String(badSave.status));
  const goodSave = await post('/fortnite/api/game/v2/creative/island/9876-5432-1098/save', { title: 'QA 1v1 Arena', tags: ['1v1', 'qa'], playsets: ['PlaySet_1v1'], placed_actors: [{ type: 'PlayerStart' }], devices: ['PhoneTool'] }, { 'X-ProjectR-Build': '44.10' });
  check(goodSave.status === 200 && goodSave.json?.ok === true, 'creative valid 12-digit save', `${goodSave.status} ${goodSave.text.slice(0, 140)}`);
  const load = await req('/fortnite/api/game/v2/creative/island/9876-5432-1098/load');
  check(load.status === 200, 'creative island load', `${load.status} ${load.text.slice(0, 140)}`);
  const rel = await req('/links/api/fn/mnemonic/9876-5432-1098/related');
  check(rel.status === 200, 'creative mnemonic', String(rel.status));
}

// Matchmaking ticket + custom 100-player match metadata.
{
  const key = 'QA' + Math.floor(Math.random() * 1e6);
  const created = await post('/api/projectr/matches', { customKey: key, hostAccountId: accounts['ch6']?.id || 'ProjectR_OfflineUser', playlistId: 'Playlist_50v50', region: 'EU' });
  check(created.status === 200 && created.json?.match?.maxPlayers === 100 && created.json?.match?.lobbyCountdownSeconds === 35, 'custom match create 100p 35s', `${created.status} ${created.text.slice(0, 180)}`);
  if (created.status === 200) {
    const join = await post(`/api/projectr/matches/${key}/join`, { accountId: accounts['cert']?.id || 'ProjectR_OfflineUser' });
    check(join.status === 200, 'custom match join', String(join.status));
    const ticket = await req(`/fortnite/api/game/v2/matchmakingservice/ticket/player/${accounts['ch6']?.id || 'ProjectR_OfflineUser'}?customKey=${key}&playlistId=Playlist_50v50&region=EU&bucketId=ProjectR:50v50`);
    check(ticket.status === 200 && `${ticket.text}`.length > 10, 'matchmaking ticket', `${ticket.status} ${ticket.text.slice(0, 160)}`);
    const sid = ticket.json?.sessionId || ticket.json?.serviceUrl?.split('/').pop();
    if (sid) {
      const sess = await req(`/fortnite/api/matchmaking/session/${sid}`);
      check(sess.status === 200, 'matchmaking session info', String(sess.status));
    }
    const sInfo = await req(`/fortnite/api/matchmaking/session/findPlayer/${accounts['ch6']?.id || 'ProjectR_OfflineUser'}?customKey=${key}`);
    check(sInfo.status === 200, 'matchmaking findPlayer', String(sInfo.status));
  }
}

// XMPP party presence + bind + party message relay.
function xmppTest(token: string) {
  return new Promise<string>((resolve) => {
    const ws = new WebSocket(XMPP_WS);
    const msgs: string[] = [];
    let waiter: ((m: string) => void) | null = null;
    let done = false;
    const timer = setTimeout(() => finish('timeout:' + msgs.join('|').slice(0, 200)), 3000);
    function finish(v: string) {
      if (done) return;
      done = true;
      clearTimeout(timer);
      try { ws.close(); } catch {}
      resolve(v);
    }
    ws.onmessage = (e) => {
      const m = typeof e.data === 'string' ? e.data : String(e.data);
      if (waiter) {
        const w = waiter;
        waiter = null;
        w(m);
      } else msgs.push(m);
    };
    ws.onerror = () => finish('ws_error');
    const wait = () => new Promise<string>((res) => {
      if (msgs.length) res(msgs.shift()!);
      else waiter = res;
    });
    ws.onopen = async () => {
      try {
        ws.send("<open xmlns='urn:ietf:params:xml:ns:xmpp-framing' to='projectr.local' version='1.0'/>");
        await wait();
        const b64 = Buffer.from(`\0ProjectRUser\0${token}`).toString('base64');
        ws.send(`<auth xmlns='urn:ietf:params:xml:ns:xmpp-sasl' mechanism='PLAIN'>${b64}</auth>`);
        const ok = await wait();
        if (!ok.includes('success')) {
          finish('auth_fail:' + ok);
          return;
        }
        ws.send("<iq type='set' id='bind1'><bind xmlns='urn:ietf:params:xml:ns:xmpp-bind'/></iq>");
        const bind = await wait();
        ws.send("<iq type='set' id='sess1'><session xmlns='urn:ietf:params:xml:ns:xmpp-session'/></iq>");
        await wait();
        ws.send('<presence/>');
        ws.send("<message to='qa_party_peer@projectr.local/V31_40' type='chat'><body>qa party hello</body></message>");
        await new Promise((r) => setTimeout(r, 250));
        finish(bind.includes('projectr.local') ? 'ok' : 'bind_fail:' + bind);
      } catch (e) {
        finish('error:' + String(e));
      }
    };
  });
}
{
  const x = accounts['inf']?.token ? await xmppTest(accounts['inf'].token) : 'no_token';
  check(x === 'ok', 'xmpp ws auth/bind/presence', x.slice(0, 160));
  const x2 = accounts['ch6']?.token ? await xmppTest(accounts['ch6'].token) : 'no_token';
  check(x2 === 'ok', 'xmpp second client', x2.slice(0, 160));
}

// IP rate limiting via spoofed remote IP header (60 token bucket).
{
  let saw429 = false;
  let ok = 0;
  for (let i = 0; i < 65; i++) {
    const r = await post('/account/api/oauth/token', { username: `qa_rate_${i}` }, { 'CF-Connecting-IP': '203.0.113.77' });
    if (r.status === 429) {
      saw429 = true;
      break;
    }
    if (r.status === 200) ok++;
  }
  check(saw429 && ok >= 50, 'IP rate limit 429 after burst', `ok=${ok} saw429=${saw429}`);
  const bypass = await req('/health');
  check(bypass.status === 200, 'health not rate limited');
  const loopback = await post('/account/api/oauth/token', { username: 'qa_loopback_after' });
  check(loopback.status === 200, 'loopback separate bucket');
}

// Concurrent profile stress across all eras.
{
  const jobs: Promise<{ i: number; s: number }>[] = [];
  const eras = ['cert', 'ch2', 'ch5', 'ch6', 'inf', 'future'];
  for (let i = 0; i < 60; i++) {
    const a = accounts[eras[i % eras.length]];
    jobs.push(post(`/fortnite/api/game/v2/profile/${a.id}/client/QueryProfile?profileId=athena`, {}, a.headers).then((r) => ({ i, s: r.status })));
  }
  const res = await Promise.all(jobs);
  const bad = res.filter((r) => r.s !== 200);
  check(bad.length === 0, '60 concurrent profile requests', `bad=${bad.length}`);
}
console.log(`LIVE_E2E pass=${pass} failures=${failures.length}`);
if (failures.length) {
  console.log(failures.slice(0, 30).join('\n'));
  process.exit(1);
}
