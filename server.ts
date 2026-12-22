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

interface SlashCommandSpec {
  name: string;
  description: string;
  type: 1;
  category: 'Launcher' | 'Game & Locker' | 'Shop & STW' | 'Diagnostics';
  example: string;
  options?: Array<Record<string, unknown>>;
}

const DISCORD_SLASH_COMMANDS: SlashCommandSpec[] = [
  {
    name: 'status',
    description: 'Show live Project R backend, active Fortnite season, and launcher status',
    type: 1,
    category: 'Diagnostics',
    example: '/status',
  },
  {
    name: 'season',
    description: 'Switch the active Project R Fortnite build version (1.0.0 - 31.40)',
    type: 1,
    category: 'Launcher',
    example: '/season version:14.60',
    options: [
      {
        name: 'version',
        description: 'Target build version <= 31.40 (e.g. 31.40, 14.60, 12.61, 8.51, 3.50)',
        type: 3,
        required: true,
      },
    ],
  },
  {
    name: 'launcher',
    description: 'Control or check ProjectR-Launcher.exe session, playlist, and AI bots',
    type: 1,
    category: 'Launcher',
    example: '/launcher action:Launch Game Session playlist:Reload (Solo) bots:99',
    options: [
      {
        name: 'action',
        description: 'Action to send to ProjectR-Launcher.exe',
        type: 3,
        required: true,
        choices: [
          { name: 'Status', value: 'status' },
          { name: 'Prepare Build Folder', value: 'prepare' },
          { name: 'Launch Game Session', value: 'launch' },
          { name: 'Stop Game Session', value: 'stop' },
        ],
      },
      {
        name: 'playlist',
        description: 'Game mode / playlist ID',
        type: 3,
        required: false,
        choices: [
          { name: 'Battle Royale (Solo)', value: 'Playlist_DefaultSolo' },
          { name: 'Zero Build (Solo)', value: 'Playlist_NoBuildBR_Solo' },
          { name: 'Reload (Solo)', value: 'Playlist_BlastBerry_Solo' },
          { name: 'Reload (Squads)', value: 'Playlist_BlastBerry_Squads' },
          { name: 'Party Royale', value: 'Playlist_Papaya' },
          { name: 'Creative', value: 'Playlist_PlaygroundV2' },
          { name: 'Save the World (Twine Peaks)', value: 'Playlist_Campaign_TwinePeaks' },
        ],
      },
      {
        name: 'bots',
        description: 'AI Bot Fill count (0 - 99)',
        type: 4,
        required: false,
        min_value: 0,
        max_value: 99,
      },
      {
        name: 'version',
        description: 'Optional build version override (<= 31.40)',
        type: 3,
        required: false,
      },
    ],
  },
  {
    name: 'locker',
    description: 'Toggle between 100% Unlock All and Progression mode',
    type: 1,
    category: 'Game & Locker',
    example: '/locker mode:Unlock All (Alpha through v31.40)',
    options: [
      {
        name: 'mode',
        description: 'Locker progression mode',
        type: 3,
        required: true,
        choices: [
          { name: 'Unlock All (Alpha through v31.40)', value: 'unlock_all' },
          { name: 'Progression Mode', value: 'progression' },
        ],
      },
    ],
  },
  {
    name: 'grant',
    description: 'Grant a Fortnite cosmetic or item template ID to your offline locker',
    type: 1,
    category: 'Game & Locker',
    example: '/grant template_id:AthenaCharacter:CID_028_Athena_Commando_F_RenegadeRaider',
    options: [
      {
        name: 'template_id',
        description: 'Example: AthenaCharacter:CID_028_Athena_Commando_F_RenegadeRaider',
        type: 3,
        required: true,
      },
    ],
  },
  {
    name: 'vbucks',
    description: 'Set your offline Project R V-Bucks balance',
    type: 1,
    category: 'Game & Locker',
    example: '/vbucks amount:50000',
    options: [
      {
        name: 'amount',
        description: 'V-Bucks balance (0 - 1,000,000)',
        type: 4,
        required: true,
        min_value: 0,
        max_value: 1000000,
      },
    ],
  },
  {
    name: 'peely',
    description: 'Set Solid Gold Peely (to Level 350) or Scratched 8-Ball corruption %',
    type: 1,
    category: 'Game & Locker',
    example: '/peely skin:Golden Peely percent:100',
    options: [
      {
        name: 'skin',
        description: 'Target progressive skin',
        type: 3,
        required: true,
        choices: [
          { name: 'Golden Peely', value: 'peely' },
          { name: 'Scratched 8-Ball', value: '8ball' },
        ],
      },
      {
        name: 'percent',
        description: 'Completion percentage (0 - 100)',
        type: 4,
        required: true,
        min_value: 0,
        max_value: 100,
      },
    ],
  },
  {
    name: 'shop',
    description: "View today's 24h ProjectR-ShopAI rotation or force a refresh",
    type: 1,
    category: 'Shop & STW',
    example: '/shop rotate:True',
    options: [
      {
        name: 'rotate',
        description: 'Force a new 24h AI Item Shop rotation',
        type: 5,
        required: false,
      },
    ],
  },
  {
    name: 'stw',
    description: 'List playable Save the World missions (Stonewood through Twine Peaks PL 145)',
    type: 1,
    category: 'Shop & STW',
    example: '/stw',
  },
  {
    name: 'shield',
    description: 'Inspect ProjectR-Shield integrity and loopback endpoint bindings',
    type: 1,
    category: 'Diagnostics',
    example: '/shield',
  },
  {
    name: 'platform',
    description: 'Configure target device (Linux, Mac M1-M6+, Xbox Dev Mode, PS5, Laptop, Handheld)',
    type: 1,
    category: 'Launcher',
    example: '/platform device:Linux Desktop (Ubuntu / Fedora / Arch / Proton)',
    options: [
      {
        name: 'device',
        description: 'Target device profile',
        type: 3,
        required: true,
        choices: [
          { name: 'Windows Desktop (x64)', value: 'windows_desktop' },
          { name: 'Gaming Laptop (144Hz+ DX12)', value: 'gaming_laptop' },
          { name: 'Windows Handheld (ROG Ally / Legion Go / Claw)', value: 'handheld_windows' },
          { name: 'Linux Desktop (Ubuntu / Fedora / Arch / Proton)', value: 'linux_desktop' },
          { name: 'Steam Deck / Linux Handheld (SteamOS)', value: 'handheld_linux' },
          { name: 'Mac (Apple Silicon M1-M6+ & Intel)', value: 'mac_apple' },
          { name: 'Xbox Dev Mode (Series X|S / One)', value: 'xbox_dev_mode' },
          { name: 'Jailbroken PS5 (etaHEN / kstuff + Itemzflow)', value: 'ps5_jailbroken' },
        ],
      },
      {
        name: 'host_ip',
        description: 'Private LAN IP of host Mac/PC (e.g. 192.168.1.50) for Xbox Dev Mode or PS5',
        type: 3,
        required: false,
      },
    ],
  },
];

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

interface CommandSyncSummary {
  ok: boolean;
  count: number;
  syncedGuilds: Array<{ name: string; ok: boolean }>;
  syncedAt: string;
  error?: string;
}

let lastCommandSync: CommandSyncSummary | null = null;

// Return public setup metadata (never expose secrets)
app.get('/api/bot/config', (_req, res) => {
  const clientId = process.env['DISCORD_CLIENT_ID'] || '';
  const clientSecret = process.env['DISCORD_CLIENT_SECRET'] || '';
  const botToken = process.env['DISCORD_BOT_TOKEN'] || '';
  res.json({
    oauthConfigured: Boolean(clientId && clientSecret),
    hasBotToken: Boolean(botToken.trim()),
    configuredClientId: clientId,
    tomlClientId: readProjectRTomlClientId(),
    redirectUri: getRedirectUri('/auth/callback'),
    commandCount: DISCORD_SLASH_COMMANDS.length,
    lastCommandSync,
  });
});

// Return canonical Discord slash commands supported by ProjectR-Bot.exe
app.get('/api/bot/commands', (_req, res) => {
  res.json({
    hasBotToken: Boolean((process.env['DISCORD_BOT_TOKEN'] || '').trim()),
    commands: DISCORD_SLASH_COMMANDS,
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

// Start Discord OAuth 2.0 Code Grant flow that BOTH links user account AND adds the bot to a server
app.get('/api/bot/invite-url', (req, res) => {
  const clientId = process.env['DISCORD_CLIENT_ID'];
  const clientSecret = process.env['DISCORD_CLIENT_SECRET'];
  if (!clientId || !clientSecret) {
    res.status(500).json({
      error:
        'DISCORD_CLIENT_ID and DISCORD_CLIENT_SECRET are not configured in AI Studio Settings > Secrets.',
    });
    return;
  }

  const rawPerms = typeof req.query['permissions'] === 'string' ? req.query['permissions'] : '274877975552';
  const permissions = /^\d+$/.test(rawPerms) ? rawPerms : '274877975552';
  const guildId = typeof req.query['guild_id'] === 'string' ? req.query['guild_id'].trim() : '';

  const { state, nonce } = createOAuthState();
  res.cookie(STATE_COOKIE_NAME, nonce, {
    ...STATE_COOKIE_BASE,
    maxAge: 10 * 60 * 1000,
  });

  const params = new URLSearchParams({
    client_id: clientId,
    redirect_uri: getRedirectUri('/auth/callback'),
    response_type: 'code',
    scope: 'identify guilds bot applications.commands',
    permissions,
    integration_type: '0',
    state,
  });
  if (isSnowflake(guildId)) {
    params.set('guild_id', guildId);
    params.set('disable_guild_select', 'false');
  }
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
      guild?: { id?: string; name?: string };
    };

    if (!tokenResp.ok || !tokenData.access_token) {
      throw new Error(tokenData.error_description || tokenData.error || 'Token exchange failed');
    }

    const sessionId = crypto.randomBytes(32).toString('hex');
    saveSessionToken(sessionId, tokenData.access_token);
    if (tokenData.guild?.id && tokenData.guild?.name) {
      const permissionsMask =
        typeof req.query['permissions'] === 'string' && /^\d+$/.test(req.query['permissions'])
          ? req.query['permissions']
          : '274877975552';
      setSessionBinding(sessionId, {
        guildId: tokenData.guild.id,
        guildName: tokenData.guild.name,
        botClientId: process.env['DISCORD_CLIENT_ID'] || '',
        permissionsMask,
        linkedAt: new Date().toISOString(),
      });
    }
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

  const hasBotToken = Boolean((process.env['DISCORD_BOT_TOKEN'] || '').trim());

  if (!accessToken) {
    res.json({
      connected: false,
      oauthConfigured: Boolean(clientId && clientSecret),
      hasBotToken,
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
        hasBotToken,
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
      hasBotToken,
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

// List Discord servers the bot application itself has already joined
app.get('/api/bot/guilds', async (req, res) => {
  const sid = req.cookies?.[SESSION_COOKIE_NAME] as string | undefined;
  if (!getSessionToken(sid)) {
    res.status(401).json({ error: 'Connect your Discord account first.' });
    return;
  }
  const botToken = (process.env['DISCORD_BOT_TOKEN'] || '').trim();
  if (!botToken) {
    res.json({ guilds: [] });
    return;
  }
  try {
    const resp = await fetch(`${DISCORD_API_BASE}/users/@me/guilds`, {
      headers: {
        Authorization: `Bot ${botToken}`,
        'User-Agent': 'DiscordBot (ProjectR, 0.31.40)',
      },
    });
    if (!resp.ok) {
      res.json({ guilds: [] });
      return;
    }
    const guilds = (await resp.json()) as Array<{ id: string; name: string; icon?: string | null }>;
    res.json({
      guilds: guilds.map((g) => ({
        id: g.id,
        name: g.name,
        iconUrl: g.icon ? `https://cdn.discordapp.com/icons/${g.id}/${g.icon}.png?size=64` : null,
      })),
    });
  } catch {
    res.json({ guilds: [] });
  }
});

async function syncDiscordCommands(
  clientId: string,
  botToken: string,
  options: { guildId?: string; syncAll?: boolean } = {},
) {
  const payload = DISCORD_SLASH_COMMANDS.map((cmd) => ({
    name: cmd.name,
    description: cmd.description,
    type: cmd.type,
    ...(cmd.options ? { options: cmd.options } : {}),
  }));

  const headers = {
    Authorization: `Bot ${botToken}`,
    'Content-Type': 'application/json',
    'User-Agent': 'DiscordBot (ProjectR, 0.31.40)',
  };

  const rawGuildId = options.guildId?.trim() || '';
  const syncAll = options.syncAll === true || rawGuildId === 'all';

  if (syncAll) {
    const globalResp = await fetch(`${DISCORD_API_BASE}/applications/${clientId}/commands`, {
      method: 'PUT',
      headers,
      body: JSON.stringify(payload),
    });
    if (!globalResp.ok) {
      const errText = await globalResp.text();
      return {
        ok: false as const,
        status: globalResp.status,
        error: `Discord API rejected global command sync (${globalResp.status}): ${errText.slice(0, 240)}`,
      };
    }

    const guildsResp = await fetch(`${DISCORD_API_BASE}/users/@me/guilds`, { headers });
    const guildResults: Array<{ id: string; name: string; ok: boolean }> = [];
    if (guildsResp.ok) {
      const botGuilds = (await guildsResp.json()) as Array<{ id: string; name: string }>;
      for (const g of botGuilds) {
        if (!isSnowflake(g.id)) continue;
        const gResp = await fetch(
          `${DISCORD_API_BASE}/applications/${clientId}/guilds/${g.id}/commands`,
          { method: 'PUT', headers, body: JSON.stringify(payload) },
        );
        guildResults.push({ id: g.id, name: g.name, ok: gResp.ok });
      }
    }

    return {
      ok: true as const,
      count: payload.length,
      scope: 'all' as const,
      syncedGuilds: guildResults,
    };
  }

  const targetUrl = rawGuildId
    ? `${DISCORD_API_BASE}/applications/${clientId}/guilds/${rawGuildId}/commands`
    : `${DISCORD_API_BASE}/applications/${clientId}/commands`;

  const discordResp = await fetch(targetUrl, {
    method: 'PUT',
    headers,
    body: JSON.stringify(payload),
  });

  if (!discordResp.ok) {
    const errText = await discordResp.text();
    return {
      ok: false as const,
      status: discordResp.status,
      error: `Discord API rejected command sync (${discordResp.status}): ${errText.slice(0, 240)}`,
    };
  }

  const synced = (await discordResp.json()) as unknown[];
  return {
    ok: true as const,
    count: Array.isArray(synced) ? synced.length : payload.length,
    scope: (rawGuildId ? 'guild' : 'global') as 'guild' | 'global',
    guildId: rawGuildId || null,
  };
}

// Register slash commands directly via Discord REST API (target guild, all joined guilds + global)
app.post('/api/bot/register-commands', async (req, res) => {
  if (!isAllowedRequestOrigin(req.headers.origin)) {
    res.status(403).json({ error: 'Forbidden origin' });
    return;
  }
  const sid = req.cookies?.[SESSION_COOKIE_NAME] as string | undefined;
  if (!getSessionToken(sid)) {
    res.status(401).json({ error: 'Connect your Discord account first.' });
    return;
  }

  const clientId = (process.env['DISCORD_CLIENT_ID'] || '').trim();
  const botToken = (process.env['DISCORD_BOT_TOKEN'] || '').trim();
  if (!isSnowflake(clientId)) {
    res.status(400).json({ error: 'DISCORD_CLIENT_ID must be a valid Discord Application Snowflake.' });
    return;
  }
  if (!botToken) {
    res.status(400).json({
      error:
        'DISCORD_BOT_TOKEN is not configured in AI Studio Secrets. Alternatively, set $env:DISCORD_BOT_TOKEN locally on Windows and run ProjectR-Bot.exe to auto-register all commands.',
    });
    return;
  }

  const body = (req.body || {}) as { guildId?: unknown; syncAll?: unknown };
  const rawGuildId = typeof body.guildId === 'string' ? body.guildId.trim() : '';
  const syncAll = body.syncAll === true || rawGuildId === 'all';

  if (rawGuildId && rawGuildId !== 'all' && !isSnowflake(rawGuildId)) {
    res.status(400).json({ error: 'Provide a valid numeric Discord Server ID or use all/global.' });
    return;
  }

  try {
    const result = await syncDiscordCommands(clientId, botToken, { guildId: rawGuildId, syncAll });
    if (!result.ok) {
      res.status(result.status).json({ error: result.error });
      return;
    }
    res.json(result);
  } catch (err) {
    console.error('Discord slash command sync error:', err);
    res.status(502).json({ error: 'Failed connecting to Discord REST API.' });
  }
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
      server: { middlewareMode: true, hmr: false },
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

    const clientId = (process.env['DISCORD_CLIENT_ID'] || '').trim();
    const botToken = (process.env['DISCORD_BOT_TOKEN'] || '').trim();
    if (isSnowflake(clientId) && botToken) {
      void syncDiscordCommands(clientId, botToken, { syncAll: true })
        .then((result) => {
          if (result.ok) {
            const syncedGuilds = (result.syncedGuilds || []).map((g) => ({
              name: g.name,
              ok: g.ok,
            }));
            lastCommandSync = {
              ok: true,
              count: result.count,
              syncedGuilds,
              syncedAt: new Date().toISOString(),
            };
            const guildNames = syncedGuilds
              .filter((g) => g.ok)
              .map((g) => g.name)
              .join(', ');
            console.log(
              `Synced ${result.count} Discord slash commands globally${guildNames ? ` and to servers: ${guildNames}` : ''}.`,
            );
          } else {
            lastCommandSync = {
              ok: false,
              count: 0,
              syncedGuilds: [],
              syncedAt: new Date().toISOString(),
              error: result.error,
            };
            console.warn(`Startup Discord command sync failed: ${result.error}`);
          }
        })
        .catch((err) => {
          lastCommandSync = {
            ok: false,
            count: 0,
            syncedGuilds: [],
            syncedAt: new Date().toISOString(),
            error: err instanceof Error ? err.message : String(err),
          };
          console.warn('Startup Discord command sync error:', err instanceof Error ? err.message : err);
        });
    }
  });
}

startServer();
