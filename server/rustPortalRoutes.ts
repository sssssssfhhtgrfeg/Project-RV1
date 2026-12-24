// Rust-backed portal routes. Every vault mutation/read and Discord player
// OAuth flow is delegated to the Rust backend (PROJECTR_RUST_API_URL). The
// Node portal does not write portal_vault.json, athena.json, or common_core.json.

import { Router, type Request, type Response } from 'express';
import { isAllowedRequestOrigin, renderOAuthCallbackHtml } from './oauthHelpers.ts';
import {
  getShopPoolOffers,
  getShopRotationHour,
  getShopSchedule,
  isPrivateLanIpv4,
  isSupportedBuildVersion,
  normalizeDeviceId,
  prettifyTemplateName,
} from './vaultStore.ts';
import {
  fetchRustVaultState,
  requestToken,
  rustJson,
  sendRustError,
  sendRustUnavailable,
  vaultEnvelope,
} from './rustProxy.ts';
import { SESSION_COOKIE_NAME } from './oauthHelpers.ts';

function hasExactJsonKeys(body: unknown, allowedKeys: string[]): body is Record<string, unknown> {
  if (!body || typeof body !== 'object' || Array.isArray(body)) return false;
  return Object.keys(body).every((key) => allowedKeys.includes(key));
}

function requireOrigin(req: Request, res: Response): boolean {
  if (!isAllowedRequestOrigin(req.headers.origin)) {
    res.status(403).json({ error: 'Forbidden origin' });
    return false;
  }
  return true;
}

const router = Router();

router.get('/api/vault', async (_req, res) => {
  try {
    res.json(await vaultEnvelope());
  } catch (err) {
    sendRustUnavailable(res, err);
  }
});

// Read-only replay library summary for the portal/admin UI. The Rust backend
// owns the SQLite rows and disk chunks; this proxy never mutates them.
router.get('/api/projectr/replays/summary', async (req, res) => {
  const params = new URLSearchParams();
  for (const key of ['accountId', 'account_id', 'replayId', 'replay_id', 'limit', 'includeCorrupted']) {
    const value = req.query[key];
    if (typeof value === 'string' && value.trim() !== '') params.set(key, value.trim());
  }
  const suffix = params.size > 0 ? `?${params.toString()}` : '';
  try {
    const rust = await rustJson(`/api/projectr/replays/summary${suffix}`);
    if (!rust.ok) {
      sendRustError(res, rust.status, rust.data);
      return;
    }
    res.setHeader('Cache-Control', 'no-store');
    res.json(rust.data);
  } catch (err) {
    sendRustUnavailable(res, err);
  }
});

router.get('/api/vault/shop/status', async (_req, res) => {
  try {
    const vault = await fetchRustVaultState();
    res.json({ ok: true, ...getShopSchedule(vault), rotationHourLocal: getShopRotationHour(), backend: 'rust' });
  } catch (err) {
    sendRustUnavailable(res, err);
  }
});

// Static cosmetic catalog only; no vault state is stored or written here.
router.get('/api/vault/shop/pool', (_req, res) => {
  res.json({ ok: true, pool: getShopPoolOffers(), rotationHourLocal: getShopRotationHour(), source: 'cosmetic-catalog' });
});

router.post('/api/vault/mode', async (req, res) => {
  if (!requireOrigin(req, res)) return;
  if (
    !hasExactJsonKeys(req.body, ['progressionMode']) ||
    typeof req.body.progressionMode !== 'string' ||
    !['unlock_all', 'progression'].includes(req.body.progressionMode)
  ) {
    res.status(400).json({ error: 'Invalid progression mode.' });
    return;
  }
  try {
    const rust = await rustJson('/api/projectr/admin/mode', {
      method: 'POST',
      body: JSON.stringify({ progressionMode: req.body.progressionMode }),
    });
    if (!rust.ok) {
      sendRustError(res, rust.status, rust.data);
      return;
    }
    res.json({ ok: true, ...(await vaultEnvelope()), backendSynced: true });
  } catch (err) {
    sendRustUnavailable(res, err);
  }
});

router.get('/api/vault/athena', async (req, res) => {
  try {
    const rust = await rustJson<{ profiles?: Record<string, unknown> }>('/api/projectr/admin/vault');
    if (!rust.ok) {
      sendRustError(res, rust.status, rust.data);
      return;
    }
    const profile = rust.data.profiles?.['athena'];
    if (!profile) {
      res.status(502).json({ ok: false, error: 'Rust vault did not include an athena profile.' });
      return;
    }
    if (req.query['download'] === '1') {
      res.setHeader('Content-Disposition', 'attachment; filename="athena.json"');
    }
    res.setHeader('Content-Type', 'application/json; charset=utf-8');
    res.send(JSON.stringify(profile));
  } catch (err) {
    sendRustUnavailable(res, err);
  }
});

router.post('/api/vault/vbucks', async (req, res) => {
  if (!requireOrigin(req, res)) return;
  if (
    !hasExactJsonKeys(req.body, ['amount']) ||
    typeof req.body.amount !== 'number' ||
    !Number.isFinite(req.body.amount)
  ) {
    res.status(400).json({ error: 'Provide a numeric V-Bucks amount.' });
    return;
  }
  const amount = Math.max(0, Math.min(1_000_000, Math.trunc(req.body.amount)));
  try {
    const rust = await rustJson('/api/projectr/admin/locker', {
      method: 'POST',
      body: JSON.stringify({ action: 'set_vbucks', amount }),
    });
    if (!rust.ok) {
      sendRustError(res, rust.status, rust.data);
      return;
    }
    res.json({ ok: true, ...(await vaultEnvelope()), backendSynced: true });
  } catch (err) {
    sendRustUnavailable(res, err);
  }
});

router.post('/api/vault/season', async (req, res) => {
  if (!requireOrigin(req, res)) return;
  if (!hasExactJsonKeys(req.body, ['buildVersion']) || typeof req.body.buildVersion !== 'string') {
    res.status(400).json({ error: 'Invalid request payload.' });
    return;
  }
  const ver = String(req.body.buildVersion || '').trim().replace(/^v/i, '');
  if (!isSupportedBuildVersion(ver)) {
    res.status(400).json({ error: 'Supported versions are OT1 (Alpha) through 44.10 (Current Season).' });
    return;
  }
  try {
    const rust = await rustJson('/api/projectr/admin/season', {
      method: 'POST',
      body: JSON.stringify({ buildVersion: ver }),
    });
    if (!rust.ok) {
      sendRustError(res, rust.status, rust.data);
      return;
    }
    res.json({ ok: true, ...(await vaultEnvelope()), backendSynced: true });
  } catch (err) {
    sendRustUnavailable(res, err);
  }
});

router.post('/api/vault/platform', async (req, res) => {
  if (!requireOrigin(req, res)) return;
  if (
    !hasExactJsonKeys(req.body, ['targetDevice', 'lanHostIp']) ||
    typeof req.body.targetDevice !== 'string' ||
    typeof req.body.lanHostIp !== 'string'
  ) {
    res.status(400).json({ error: 'Invalid request payload.' });
    return;
  }
  const device = normalizeDeviceId(String(req.body.targetDevice || ''));
  if (!device) {
    res.status(400).json({ error: 'Unsupported target device.' });
    return;
  }
  const hostIp = String(req.body.lanHostIp || '').trim();
  if (hostIp && !isPrivateLanIpv4(hostIp)) {
    res.status(400).json({ error: 'Use a private IPv4 LAN address or 127.0.0.1.' });
    return;
  }
  try {
    const rust = await rustJson('/api/projectr/launcher/remote', {
      method: 'POST',
      body: JSON.stringify({
        target_device: device,
        ...(hostIp ? { lan_host_ip: hostIp } : {}),
        requested_by: 'Web Portal',
      }),
    });
    if (!rust.ok) {
      sendRustError(res, rust.status, rust.data);
      return;
    }
    res.json({ ok: true, ...(await vaultEnvelope()), backendSynced: true });
  } catch (err) {
    sendRustUnavailable(res, err);
  }
});

router.post('/api/vault/grant', async (req, res) => {
  if (!requireOrigin(req, res)) return;
  if (
    !hasExactJsonKeys(req.body, ['templateId', 'name']) ||
    typeof req.body.templateId !== 'string' ||
    (req.body.name !== undefined && typeof req.body.name !== 'string')
  ) {
    res.status(400).json({ error: 'Invalid request payload.' });
    return;
  }
  const templateId = String(req.body.templateId || '').trim();
  if (!templateId || templateId.length > 160) {
    res.status(400).json({ error: 'Provide a valid Template ID (1 - 160 chars).' });
    return;
  }
  try {
    const rust = await rustJson('/api/projectr/admin/locker', {
      method: 'POST',
      body: JSON.stringify({ action: 'grant', template_id: templateId, quantity: 1 }),
    });
    if (!rust.ok) {
      sendRustError(res, rust.status, rust.data);
      return;
    }
    res.json({
      ok: true,
      ...(await vaultEnvelope()),
      item: {
        templateId,
        name: typeof req.body.name === 'string' ? req.body.name : prettifyTemplateName(templateId),
      },
      backendSynced: true,
    });
  } catch (err) {
    sendRustUnavailable(res, err);
  }
});

router.post('/api/vault/revoke', async (req, res) => {
  if (!requireOrigin(req, res)) return;
  if (
    !hasExactJsonKeys(req.body, ['templateId']) ||
    typeof req.body.templateId !== 'string' ||
    !req.body.templateId.trim()
  ) {
    res.status(400).json({ error: 'Invalid request payload.' });
    return;
  }
  try {
    const rust = await rustJson('/api/projectr/admin/locker', {
      method: 'POST',
      body: JSON.stringify({ action: 'revoke', template_id: String(req.body.templateId).trim() }),
    });
    if (!rust.ok) {
      sendRustError(res, rust.status, rust.data);
      return;
    }
    res.json({ ok: true, ...(await vaultEnvelope()), backendSynced: true });
  } catch (err) {
    sendRustUnavailable(res, err);
  }
});

router.post('/api/vault/equip', async (req, res) => {
  if (!requireOrigin(req, res)) return;
  if (
    !hasExactJsonKeys(req.body, ['slot', 'templateId']) ||
    typeof req.body.slot !== 'string' ||
    typeof req.body.templateId !== 'string'
  ) {
    res.status(400).json({ error: 'Invalid request payload.' });
    return;
  }
  const slot = String(req.body.slot || '');
  const templateId = String(req.body.templateId || '').trim();
  const validSlots = ['character', 'backpack', 'pickaxe', 'glider', 'emote', 'wrap', 'shoes', 'vehicle'];
  if (!validSlots.includes(slot) || !templateId) {
    res.status(400).json({ error: 'Invalid loadout slot or templateId.' });
    return;
  }
  try {
    const rust = await rustJson('/api/projectr/equip', {
      method: 'POST',
      body: JSON.stringify({ slot, templateId }),
    });
    if (!rust.ok) {
      sendRustError(res, rust.status, rust.data);
      return;
    }
    res.json({ ok: true, ...(await vaultEnvelope()), backendSynced: true });
  } catch (err) {
    sendRustUnavailable(res, err);
  }
});

router.post('/api/vault/style', async (req, res) => {
  if (!requireOrigin(req, res)) return;
  if (
    !hasExactJsonKeys(req.body, ['templateId', 'action', 'channel', 'option', 'optionName']) ||
    typeof req.body.templateId !== 'string' ||
    typeof req.body.action !== 'string' ||
    !['set', 'add', 'remove', 'reset'].includes(req.body.action) ||
    (req.body.channel !== undefined && typeof req.body.channel !== 'string') ||
    (req.body.option !== undefined && typeof req.body.option !== 'string') ||
    (req.body.optionName !== undefined && typeof req.body.optionName !== 'string')
  ) {
    res.status(400).json({ error: 'Invalid style request payload.' });
    return;
  }
  try {
    const rust = await rustJson<{ style?: unknown }>('/api/projectr/admin/style', {
      method: 'POST',
      body: JSON.stringify(req.body),
    });
    if (!rust.ok) {
      sendRustError(res, rust.status, rust.data);
      return;
    }
    res.json({ ok: true, ...(await vaultEnvelope()), style: rust.data.style ?? null, backendSynced: true });
  } catch (err) {
    sendRustUnavailable(res, err);
  }
});

router.post('/api/vault/progressive', async (req, res) => {
  if (!requireOrigin(req, res)) return;
  if (
    !hasExactJsonKeys(req.body, ['solidGoldPeelyPercent', 'scratched8BallPercent']) ||
    (req.body.solidGoldPeelyPercent === undefined && req.body.scratched8BallPercent === undefined) ||
    (req.body.solidGoldPeelyPercent !== undefined && typeof req.body.solidGoldPeelyPercent !== 'number') ||
    (req.body.scratched8BallPercent !== undefined && typeof req.body.scratched8BallPercent !== 'number')
  ) {
    res.status(400).json({ error: 'Invalid request payload.' });
    return;
  }
  try {
    const calls: Array<Promise<{ ok: boolean; status: number; data: unknown }>> = [];
    if (typeof req.body.solidGoldPeelyPercent === 'number') {
      const pct = Math.max(0, Math.min(100, Math.trunc(req.body.solidGoldPeelyPercent)));
      calls.push(
        rustJson('/api/projectr/admin/locker', {
          method: 'POST',
          body: JSON.stringify({
            action: 'progressive_level',
            template_id: 'AthenaCharacter:CID_694_Athena_Commando_M_BananaAgent_Gold',
            level: Math.round(pct * 3.5),
          }),
        }),
      );
    }
    if (typeof req.body.scratched8BallPercent === 'number') {
      const pct = Math.max(0, Math.min(100, Math.trunc(req.body.scratched8BallPercent)));
      calls.push(
        rustJson('/api/projectr/admin/locker', {
          method: 'POST',
          body: JSON.stringify({
            action: 'progressive_level',
            template_id: 'AthenaCharacter:CID_563_Athena_Commando_M_8Ball',
            level: pct,
          }),
        }),
      );
    }
    const results = await Promise.all(calls);
    const failed = results.find((r) => !r.ok);
    if (failed) {
      sendRustError(res, failed.status, failed.data);
      return;
    }
    res.json({ ok: true, ...(await vaultEnvelope()), backendSynced: true });
  } catch (err) {
    sendRustUnavailable(res, err);
  }
});

router.post('/api/vault/stats', async (req, res) => {
  if (!requireOrigin(req, res)) return;
  const allowed = ['wins', 'eliminations', 'matchesPlayed', 'battlePassLevel', 'stwPowerLevel'];
  if (
    !hasExactJsonKeys(req.body, allowed) ||
    Object.keys(req.body).length === 0 ||
    Object.values(req.body).some((value) => typeof value !== 'number' || !Number.isFinite(value))
  ) {
    res.status(400).json({ error: 'Invalid request payload.' });
    return;
  }
  try {
    const rust = await rustJson<{ stats?: unknown }>('/api/projectr/admin/stats', {
      method: 'POST',
      body: JSON.stringify(req.body),
    });
    if (!rust.ok) {
      sendRustError(res, rust.status, rust.data);
      return;
    }
    res.json({ ok: true, ...(await vaultEnvelope()), stats: rust.data.stats ?? null, backendSynced: true });
  } catch (err) {
    sendRustUnavailable(res, err);
  }
});

router.post('/api/vault/shop/rotate', async (req, res) => {
  if (!requireOrigin(req, res)) return;
  if (req.body !== undefined && !hasExactJsonKeys(req.body, [])) {
    res.status(400).json({ error: 'Invalid request payload.' });
    return;
  }
  try {
    const rust = await rustJson('/api/projectr/shop/rotate', { method: 'POST', body: '{}' }, 8000);
    if (!rust.ok) {
      sendRustError(res, rust.status, rust.data);
      return;
    }
    res.json({ ok: true, ...(await vaultEnvelope()), backendSynced: true });
  } catch (err) {
    sendRustUnavailable(res, err);
  }
});

router.post('/api/vault/shop/auto', async (req, res) => {
  if (!requireOrigin(req, res)) return;
  if (req.body !== undefined && !hasExactJsonKeys(req.body, [])) {
    res.status(400).json({ error: 'Invalid request payload.' });
    return;
  }
  try {
    const rust = await rustJson('/api/projectr/shop/auto', { method: 'POST', body: '{}' }, 8000);
    if (!rust.ok) {
      sendRustError(res, rust.status, rust.data);
      return;
    }
    res.json({ ok: true, ...(await vaultEnvelope()), backendSynced: true });
  } catch (err) {
    sendRustUnavailable(res, err);
  }
});

router.post('/api/vault/shop/custom', async (req, res) => {
  if (!requireOrigin(req, res)) return;
  const body = req.body as Record<string, unknown> | undefined;
  if (
    !body ||
    typeof body !== 'object' ||
    Array.isArray(body) ||
    !hasExactJsonKeys(body, ['name', 'templateIds', 'customItems'])
  ) {
    res.status(400).json({ error: 'Invalid request payload.' });
    return;
  }
  if (body.name !== undefined && (typeof body.name !== 'string' || body.name.length > 60)) {
    res.status(400).json({ error: 'Shop name must be 60 characters or fewer.' });
    return;
  }
  const offers: Array<Record<string, unknown>> = [];
  if (body.templateIds !== undefined) {
    if (
      !Array.isArray(body.templateIds) ||
      body.templateIds.length > 12 ||
      body.templateIds.some((id) => typeof id !== 'string' || id.length > 180)
    ) {
      res.status(400).json({ error: 'templateIds must be up to 12 template ID strings.' });
      return;
    }
    for (const templateId of body.templateIds as string[]) {
      offers.push({ templateId, title: prettifyTemplateName(templateId), section: 'Featured', priceVbucks: 0 });
    }
  }
  if (body.customItems !== undefined) {
    if (!Array.isArray(body.customItems) || body.customItems.length > 12) {
      res.status(400).json({ error: 'customItems must be up to 12 item objects.' });
      return;
    }
    for (const raw of body.customItems) {
      if (!raw || typeof raw !== 'object' || Array.isArray(raw)) {
        res.status(400).json({ error: 'Invalid custom item.' });
        return;
      }
      const item = raw as Record<string, unknown>;
      if (
        typeof item.templateId !== 'string' ||
        item.templateId.length > 180 ||
        (item.title !== undefined && (typeof item.title !== 'string' || item.title.length > 60)) ||
        (item.description !== undefined && (typeof item.description !== 'string' || item.description.length > 180)) ||
        (item.section !== undefined && typeof item.section !== 'string') ||
        (item.priceVbucks !== undefined &&
          (typeof item.priceVbucks !== 'number' ||
            !Number.isFinite(item.priceVbucks) ||
            item.priceVbucks < 0 ||
            item.priceVbucks > 1_000_000))
      ) {
        res.status(400).json({ error: 'Invalid custom item.' });
        return;
      }
      offers.push({
        templateId: item.templateId,
        ...(typeof item.title === 'string' ? { title: item.title } : {}),
        ...(typeof item.description === 'string' ? { description: item.description } : {}),
        section: typeof item.section === 'string' ? item.section : 'Featured',
        priceVbucks: typeof item.priceVbucks === 'number' ? item.priceVbucks : 0,
      });
    }
  }
  if (offers.length === 0 || offers.length > 12) {
    res.status(400).json({ error: 'Add between 1 and 12 items to the custom shop.' });
    return;
  }
  try {
    const rust = await rustJson(
      '/api/projectr/shop/custom',
      {
        method: 'POST',
        body: JSON.stringify({
          name: typeof body.name === 'string' && body.name.trim() ? body.name.trim() : 'Custom Shop',
          offers,
        }),
      },
      8000,
    );
    if (!rust.ok) {
      sendRustError(res, rust.status, rust.data);
      return;
    }
    res.json({ ok: true, ...(await vaultEnvelope()), backendSynced: true });
  } catch (err) {
    sendRustUnavailable(res, err);
  }
});

router.post('/api/vault/shop/buy', async (req, res) => {
  if (!requireOrigin(req, res)) return;
  if (!hasExactJsonKeys(req.body, ['offerId']) || typeof req.body.offerId !== 'string' || !req.body.offerId.trim()) {
    res.status(400).json({ error: 'Invalid request payload.' });
    return;
  }
  const offerId = String(req.body.offerId).trim();
  try {
    const vault = await fetchRustVaultState();
    const rust = await rustJson(
      `/fortnite/api/game/v2/profile/${encodeURIComponent(vault.accountId)}/client/PurchaseCatalogEntry`,
      { method: 'POST', body: JSON.stringify({ offerId }) },
      8000,
    );
    if (!rust.ok) {
      sendRustError(res, rust.status, rust.data);
      return;
    }
    res.json({ ok: true, boughtTitle: offerId, ...(await vaultEnvelope()), backendSynced: true });
  } catch (err) {
    sendRustUnavailable(res, err);
  }
});

// ---------- Discord OAuth (delegated to Rust) ----------

router.get('/api/auth/url', async (_req, res) => {
  res.setHeader('Cache-Control', 'no-store');
  try {
    const rust = await rustJson<{ url?: string; state?: string; redirectUri?: string }>(
      '/api/auth/discord/login',
    );
    if (!rust.ok || !rust.data.url) {
      sendRustError(res, rust.status, rust.data);
      return;
    }
    res.json({ url: rust.data.url, state: rust.data.state, redirectUri: rust.data.redirectUri });
  } catch (err) {
    sendRustUnavailable(res, err);
  }
});

router.get(['/auth/callback', '/auth/callback/'], async (req, res) => {
  res.setHeader('Cache-Control', 'no-store');
  const params = new URLSearchParams();
  for (const key of ['code', 'state', 'error', 'error_description']) {
    const value = req.query[key];
    if (typeof value === 'string') params.set(key, value);
  }
  try {
    const rust = await rustJson<{
      token?: string;
      accountId?: string;
      displayName?: string;
      discordId?: string;
      username?: string;
      role?: string;
      isBotOwner?: boolean;
    }>(`/api/auth/discord/callback?${params.toString()}`, {}, 12000);
    if (!rust.ok) {
      res
        .status(400)
        .type('html')
        .send(renderOAuthCallbackHtml(false, 'OAuth authorization could not be completed.'));
      return;
    }
    if (rust.data.token) {
      res.cookie('projectr_discord_token', rust.data.token, {
        httpOnly: true,
        secure: req.secure,
        sameSite: 'lax',
        path: '/',
        maxAge: 8 * 60 * 60 * 1000,
      });
    }
    if (req.query['format'] === 'json') {
      res.json({ ok: true, ...rust.data });
      return;
    }
    res.type('html').send(renderOAuthCallbackHtml(true));
  } catch (err) {
    const message = err instanceof Error ? err.message : 'Rust Discord OAuth callback failed.';
    res.status(502).type('html').send(renderOAuthCallbackHtml(false, message));
  }
});

router.get('/api/auth/status', async (req, res) => {
  const clientId = process.env['DISCORD_CLIENT_ID'] || '';
  const clientSecret = process.env['DISCORD_CLIENT_SECRET'] || '';
  const hasBotToken = Boolean((process.env['DISCORD_BOT_TOKEN'] || '').trim());
  const oauthConfigured = Boolean(clientId && clientSecret);
  const redirectUri =
    process.env['DISCORD_REDIRECT_URI'] || `${process.env['PROJECTR_RUST_API_URL'] || 'http://127.0.0.1:3551'}/api/auth/discord/callback`;
  const token = requestToken(req);
  const base = {
    oauthConfigured,
    hasBotToken,
    configuredClientId: clientId,
    redirectUri,
    backend: 'rust',
  };
  if (!token) {
    res.json({ ...base, connected: false, user: null, guilds: [], linkedBinding: null });
    return;
  }
  try {
    const rust = await rustJson<{
      accountId?: string;
      discordId?: string | null;
      username?: string;
      displayName?: string;
      role?: string;
      isBotOwner?: boolean;
      claims?: { sub?: string; role?: string; display_name?: string; is_bot_owner?: boolean };
    }>('/api/auth/discord/me', { headers: { Authorization: `Bearer ${token}` } });
    if (!rust.ok) {
      res.json({ ...base, connected: false, user: null, guilds: [], linkedBinding: null });
      return;
    }
    const data = rust.data;
    res.json({
      ...base,
      connected: true,
      accountId: data.accountId || data.claims?.sub || null,
      displayName: data.displayName || data.claims?.display_name || null,
      role: data.role || data.claims?.role || 'player',
      isBotOwner: Boolean(data.isBotOwner ?? data.claims?.is_bot_owner),
      user: {
        id: data.discordId || '',
        username: data.username || data.discordId || 'DiscordUser',
        displayName: data.displayName || data.claims?.display_name || data.username || 'DiscordUser',
        avatarUrl: null,
      },
      guilds: [],
      linkedBinding: null,
    });
  } catch (err) {
    res.status(502).json({
      ...base,
      connected: false,
      error: err instanceof Error ? err.message : 'Rust backend unavailable.',
    });
  }
});

router.post('/api/discord/link', (req, res) => {
  if (!requireOrigin(req, res)) return;
  res.status(410).json({
    ok: false,
    error: 'Node portal Discord guild binding was removed. Use the Discord bot /link command or Rust POST /api/admin/discord/link.',
  });
});

router.post('/api/auth/logout', (req, res) => {
  if (!requireOrigin(req, res)) return;
  res.clearCookie('projectr_discord_token', { path: '/' });
  res.clearCookie(SESSION_COOKIE_NAME, { httpOnly: true, secure: true, sameSite: 'none', path: '/' });
  res.json({ ok: true });
});

// Bot install URL without the removed Node OAuth state/callback flow.
router.get('/api/bot/invite-url', (req, res) => {
  const clientId = (process.env['DISCORD_CLIENT_ID'] || '').trim();
  if (!clientId) {
    res.status(500).json({ error: 'DISCORD_CLIENT_ID is not configured in the local environment.' });
    return;
  }
  const rawPerms = typeof req.query['permissions'] === 'string' ? req.query['permissions'] : '274877975552';
  const permissions = /^\d+$/.test(rawPerms) ? rawPerms : '274877975552';
  const guildId = typeof req.query['guild_id'] === 'string' ? req.query['guild_id'].trim() : '';
  const params = new URLSearchParams({
    client_id: clientId,
    scope: 'bot applications.commands',
    permissions,
  });
  if (/^\d{17,22}$/.test(guildId)) {
    params.set('guild_id', guildId);
    params.set('disable_guild_select', 'false');
  }
  res.setHeader('Cache-Control', 'no-store');
  res.json({ url: `https://discord.com/oauth2/authorize?${params.toString()}` });
});

export default router;
