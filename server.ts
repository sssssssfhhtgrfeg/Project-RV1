import 'dotenv/config';
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import express from 'express';
import cookieParser from 'cookie-parser';
import { createServer as createViteServer } from 'vite';
import {
  SESSION_COOKIE_NAME,
  STATE_COOKIE_NAME,
  consumeOAuthState,
  createOAuthState,
  deleteSessionToken,
  getRedirectUri,
  getSessionEntry,
  getSessionToken,
  isAllowedRequestOrigin,
  renderOAuthCallbackHtml,
  saveSessionToken,
  setSessionBinding,
} from './server/oauthHelpers.ts';

const DISCORD_AUTHORIZE_URL = 'https://discord.com/oauth2/authorize';
const DISCORD_TOKEN_URL = 'https://discord.com/api/oauth2/token';
const DISCORD_API_BASE = 'https://discord.com/api/v10';
const DISCORD_SCOPES = 'identify guilds';

interface DiscordUserResponse {
  id: string;
  username: string;
  global_name?: string | null;
  avatar?: string | null;
  discriminator?: string;
}

interface DiscordGuildResponse {
  id: string;
  name: string;
  icon?: string | null;
  owner?: boolean;
  permissions?: string;
}

function isSnowflake(value: unknown): value is string {
  return typeof value === 'string' && /^\d{17,22}$/.test(value.trim());
}

function canManageGuild(guild: DiscordGuildResponse): boolean {
  if (guild.owner) return true;
  try {
    const perms = BigInt(guild.permissions || '0');
    const ADMINISTRATOR = 0x8n;
    const MANAGE_GUILD = 0x20n;
    return (perms & ADMINISTRATOR) !== 0n || (perms & MANAGE_GUILD) !== 0n;
  } catch {
    return false;
  }
}

function readProjectRTomlClientId(): string {
  try {
    const raw = fs.readFileSync(path.resolve('ProjectR.toml'), 'utf8');
    const match = raw.match(/\[discord\][\s\S]*?client_id\s*=\s*"([^"]+)"/);
    return match?.[1] || '1290000000000000000';
  } catch {
    return '1290000000000000000';
  }
}

const app = express();
app.set('trust proxy', 1);
app.use(express.json());
app.use(cookieParser());

const BASE_COOKIE_OPTIONS = {
  httpOnly: true,
  secure: true,
  sameSite: 'none' as const,
  path: '/',
};

const STATE_COOKIE_BASE = {
  httpOnly: true,
  secure: true,
  sameSite: 'none' as const,
  path: '/auth/callback',
};

// Return public setup metadata (never expose client_secret)
app.get('/api/bot/config', (_req, res) => {
  const clientId = process.env['DISCORD_CLIENT_ID'] || '';
  const clientSecret = process.env['DISCORD_CLIENT_SECRET'] || '';
  res.json({
    oauthConfigured: Boolean(clientId && clientSecret),
    configuredClientId: clientId,
    tomlClientId: readProjectRTomlClientId(),
    redirectUri: getRedirectUri('/auth/callback'),
  });
});

// Start Discord OAuth 2.0 user + guild linking flow
app.get('/api/auth/url', (_req, res) => {
  const clientId = process.env['DISCORD_CLIENT_ID'];
  const clientSecret = process.env['DISCORD_CLIENT_SECRET'];
  if (!clientId || !clientSecret) {
    res.status(500).json({
      error:
        'DISCORD_CLIENT_ID and DISCORD_CLIENT_SECRET are not configured in AI Studio Settings > Secrets.',
    });
    return;
  }

  const { state, nonce } = createOAuthState();
  res.cookie(STATE_COOKIE_NAME, nonce, {
    ...STATE_COOKIE_BASE,
    maxAge: 10 * 60 * 1000,
  });

  const params = new URLSearchParams({
    client_id: clientId,
    redirect_uri: getRedirectUri('/auth/callback'),
    response_type: 'code',
    scope: DISCORD_SCOPES,
    state,
    prompt: 'consent',
  });
  res.json({ url: `${DISCORD_AUTHORIZE_URL}?${params.toString()}` });
});

// Discord OAuth callback (both with and without trailing slash)
app.get(['/auth/callback', '/auth/callback/'], async (req, res) => {
  const error = typeof req.query['error'] === 'string' ? req.query['error'] : undefined;
  const code = typeof req.query['code'] === 'string' ? req.query['code'] : undefined;
  const state = typeof req.query['state'] === 'string' ? req.query['state'] : undefined;
  const stateNonce = req.cookies?.[STATE_COOKIE_NAME] as string | undefined;

  res.clearCookie(STATE_COOKIE_NAME, STATE_COOKIE_BASE);

  if (error || !code || !consumeOAuthState(state, stateNonce)) {
    res
      .status(400)
      .type('html')
      .send(renderOAuthCallbackHtml(false, error || 'Invalid OAuth state'));
    return;
  }

  try {
    const tokenResp = await fetch(DISCORD_TOKEN_URL, {
      method: 'POST',
      headers: {
        Accept: 'application/json',
        'Content-Type': 'application/x-www-form-urlencoded',
      },
      body: new URLSearchParams({
        grant_type: 'authorization_code',
        client_id: process.env['DISCORD_CLIENT_ID'] || '',
        client_secret: process.env['DISCORD_CLIENT_SECRET'] || '',
        code,
        redirect_uri: getRedirectUri('/auth/callback'),
      }),
    });

    const tokenData = (await tokenResp.json()) as {
      access_token?: string;
      error?: string;
      error_description?: string;
    };

    if (!tokenResp.ok || !tokenData.access_token) {
      throw new Error(tokenData.error_description || tokenData.error || 'Token exchange failed');
    }

    const sessionId = crypto.randomBytes(32).toString('hex');
    saveSessionToken(sessionId, tokenData.access_token);
    res.cookie(SESSION_COOKIE_NAME, sessionId, {
      ...BASE_COOKIE_OPTIONS,
      maxAge: 7 * 24 * 60 * 60 * 1000,
    });
    res.type('html').send(renderOAuthCallbackHtml(true));
  } catch (err) {
    console.error('Discord OAuth callback error:', err);
    res
      .status(500)
      .type('html')
      .send(renderOAuthCallbackHtml(false, 'Discord token exchange failed'));
  }
});

// Return connection state, linked Discord account profile, and manageable Discord servers
app.get('/api/auth/status', async (req, res) => {
  const sid = req.cookies?.[SESSION_COOKIE_NAME] as string | undefined;
  const session = getSessionEntry(sid);
  const accessToken = session?.accessToken ?? null;
  const clientId = process.env['DISCORD_CLIENT_ID'] || '';
  const clientSecret = process.env['DISCORD_CLIENT_SECRET'] || '';

  if (!accessToken) {
    res.json({
      connected: false,
      oauthConfigured: Boolean(clientId && clientSecret),
      configuredClientId: clientId,
      redirectUri: getRedirectUri('/auth/callback'),
      user: null,
      guilds: [],
      linkedBinding: null,
    });
    return;
  }

  try {
    const [userResp, guildsResp] = await Promise.all([
      fetch(`${DISCORD_API_BASE}/users/@me`, {
        headers: { Authorization: `Bearer ${accessToken}` },
      }),
      fetch(`${DISCORD_API_BASE}/users/@me/guilds`, {
        headers: { Authorization: `Bearer ${accessToken}` },
      }),
    ]);

    if (userResp.status === 401 || guildsResp.status === 401) {
      deleteSessionToken(sid);
      res.clearCookie(SESSION_COOKIE_NAME, BASE_COOKIE_OPTIONS);
      res.json({
        connected: false,
        oauthConfigured: Boolean(clientId && clientSecret),
        configuredClientId: clientId,
        redirectUri: getRedirectUri('/auth/callback'),
        user: null,
        guilds: [],
        linkedBinding: null,
      });
      return;
    }

    if (!userResp.ok) {
      throw new Error(`Discord /users/@me returned ${userResp.status}`);
    }

    const user = (await userResp.json()) as DiscordUserResponse;
    const rawGuilds = guildsResp.ok
      ? ((await guildsResp.json()) as DiscordGuildResponse[])
      : [];

    const guilds = rawGuilds
      .map((g) => ({
        id: g.id,
        name: g.name,
        iconUrl: g.icon
          ? `https://cdn.discordapp.com/icons/${g.id}/${g.icon}.png?size=64`
          : null,
        owner: Boolean(g.owner),
        canManage: canManageGuild(g),
      }))
      .sort((a, b) => Number(b.canManage) - Number(a.canManage) || a.name.localeCompare(b.name));

    const avatarUrl = user.avatar
      ? `https://cdn.discordapp.com/avatars/${user.id}/${user.avatar}.png?size=128`
      : null;

    res.json({
      connected: true,
      oauthConfigured: Boolean(clientId && clientSecret),
      configuredClientId: clientId,
      redirectUri: getRedirectUri('/auth/callback'),
      user: {
        id: user.id,
        username: user.username,
        displayName: user.global_name || user.username,
        avatarUrl,
      },
      guilds,
      linkedBinding: session?.linkedBinding ?? null,
    });
  } catch (err) {
    console.error('Discord status fetch error:', err);
    res.status(500).json({ error: 'Failed to load Discord account details.' });
  }
});

// Link the user's selected Discord server to their ProjectR-Bot configuration
app.post('/api/discord/link', (req, res) => {
  if (!isAllowedRequestOrigin(req.headers.origin)) {
    res.status(403).json({ error: 'Forbidden origin' });
    return;
  }
  const sid = req.cookies?.[SESSION_COOKIE_NAME] as string | undefined;
  if (!getSessionToken(sid)) {
    res.status(401).json({ error: 'Connect your Discord account first.' });
    return;
  }

  const body = req.body as {
    guildId?: unknown;
    guildName?: unknown;
    botClientId?: unknown;
    permissionsMask?: unknown;
  };

  if (!isSnowflake(body.guildId) || typeof body.guildName !== 'string' || !body.guildName.trim()) {
    res.status(400).json({ error: 'Select a valid Discord server.' });
    return;
  }
  if (!isSnowflake(body.botClientId)) {
    res.status(400).json({ error: 'Provide a valid numeric Discord Application Client ID.' });
    return;
  }
  const permissionsMask =
    typeof body.permissionsMask === 'string' && /^\d+$/.test(body.permissionsMask)
      ? body.permissionsMask
      : '274877975552';

  const binding = {
    guildId: body.guildId.trim(),
    guildName: body.guildName.trim(),
    botClientId: body.botClientId.trim(),
    permissionsMask,
    linkedAt: new Date().toISOString(),
  };

  setSessionBinding(sid, binding);
  res.json({ ok: true, linkedBinding: binding });
});

app.post('/api/auth/logout', (req, res) => {
  if (!isAllowedRequestOrigin(req.headers.origin)) {
    res.status(403).json({ error: 'Forbidden origin' });
    return;
  }
  const sid = req.cookies?.[SESSION_COOKIE_NAME] as string | undefined;
  deleteSessionToken(sid);
  res.clearCookie(SESSION_COOKIE_NAME, BASE_COOKIE_OPTIONS);
  res.json({ ok: true });
});

async function startServer() {
  const port = Number(process.env['PORT'] || 3000);
  if (process.env['NODE_ENV'] !== 'production') {
    const vite = await createViteServer({
      server: { middlewareMode: true },
      appType: 'spa',
    });
    app.use(vite.middlewares);
  } else {
    const distPath = path.resolve('dist');
    app.use(express.static(distPath));
    app.get(/.*/, (_req, res) => {
      res.sendFile(path.join(distPath, 'index.html'));
    });
  }

  app.listen(port, '0.0.0.0', () => {
    console.log(`Project R Discord Portal listening on http://0.0.0.0:${port}`);
  });
}

startServer();
