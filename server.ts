import 'dotenv/config';
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';
import express from 'express';
import cookieParser from 'cookie-parser';
import { createServer as createViteServer } from 'vite';
import {
  SESSION_COOKIE_NAME,
  getRedirectUri,
  getSessionEntry,
  isAllowedRequestOrigin,
} from './server/oauthHelpers.ts';
import {
  STW_MISSIONS,
  getShopPoolOffers,
  getShopRotationHour,
  getShopSchedule,
  getVault,
  isPrivateLanIpv4,
  isSupportedBuildVersion,
  normalizeDeviceId,
  prettifyTemplateName,
  type PortalVaultState,
} from './server/vaultStore.ts';
import { renderShopTilePng } from './server/shopImage.ts';
import {
  getCosmeticCacheStats,
  getCosmeticIndex,
  renderLockerCollage,
  resolveItemStyleState,
  syncVaultAthenaFile,
  warmReleasedSprites,
  type CosmeticMetadata,
  type LockerCategoryFilter,
  type LockerSortMode,
  type LockerSource,
  type LockerTheme,
  type ResolvedStyleChannel,
} from './server/lockerChecker.ts';
import { getBotGatewayStatus, startDiscordBotGateway } from './server/discordGateway.ts';
import { IS_MULTIPLAYER, PROJECT_EDITION, athenaExportPath, cosmeticsMetaPath, dataPath } from './server/edition.ts';
import rustPortalRouter from './server/rustPortalRoutes.ts';

const DISCORD_API_BASE = 'https://discord.com/api/v10';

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
    name: 'stats',
    description: 'View or modify Locker items, V-Bucks, Wins, Eliminations, and BP Level without launching the game',
    type: 1,
    category: 'Game & Locker',
    example: '/stats wins:50 eliminations:750 level:250',
    options: [
      {
        name: 'wins',
        description: 'Set Career Victory Royales count',
        type: 4,
        required: false,
        min_value: 0,
        max_value: 100000,
      },
      {
        name: 'eliminations',
        description: 'Set Career Eliminations count',
        type: 4,
        required: false,
        min_value: 0,
        max_value: 1000000,
      },
      {
        name: 'level',
        description: 'Set Battle Pass Level (1 - 1000)',
        type: 4,
        required: false,
        min_value: 1,
        max_value: 1000,
      },
    ],
  },
  {
    name: 'season',
    description: 'Switch the active Project R Fortnite build version (OT1 - 44.10)',
    type: 1,
    category: 'Launcher',
    example: '/season version:44.10',
    options: [
      {
        name: 'version',
        description: 'Target build version OT1 - 44.10 (e.g. 44.10, 31.40, 12.61, 8.51, OT6.5)',
        type: 3,
        required: true,
      },
    ],
  },
  {
    name: 'launcher',
    description: 'Control or check ProjectR-Launcher.exe session, playlist, and bot fill (or use /play)',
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
        description: 'Bot Fill count (0 - 99, placeholder bots)',
        type: 4,
        required: false,
        min_value: 0,
        max_value: 99,
      },
      {
        name: 'version',
        description: 'Optional build version override (OT1 - 44.10)',
        type: 3,
        required: false,
      },
    ],
  },
  {
    name: 'locker',
    description: 'Generate an AK47 × Fortnite.gg locker collage PNG (or toggle unlock_all/progression)',
    type: 1,
    category: 'Game & Locker',
    example: '/locker source:Account theme:AK47 (1:1) category:All sort:Rarity',
    options: [
      {
        name: 'source',
        description: 'Locker data source',
        type: 3,
        required: false,
        choices: [
          { name: 'Account', value: 'account' },
          { name: 'Fortnite.gg ID/URL', value: 'fortnite_gg' },
          { name: 'athena.json', value: 'athena_json' },
        ],
      },
      {
        name: 'target',
        description: 'Optional: Fortnite.gg ID/URL, custom athena.json path, or leave blank for synced Vault',
        type: 3,
        required: false,
      },
      {
        name: 'theme',
        description: 'Visual renderer theme',
        type: 3,
        required: false,
        choices: [
          { name: 'AK47 (1:1)', value: 'ak47' },
          { name: 'Fortnite.gg Grid', value: 'fortnite_gg' },
        ],
      },
      {
        name: 'category',
        description: 'Category section filter',
        type: 3,
        required: false,
        choices: [
          { name: 'All', value: 'all' },
          { name: 'Outfits', value: 'outfits' },
          { name: 'Pickaxes', value: 'pickaxes' },
          { name: 'Back Blings', value: 'back_blings' },
          { name: 'Gliders', value: 'gliders' },
          { name: 'Emotes', value: 'emotes' },
          { name: 'Wraps', value: 'wraps' },
          { name: 'Kicks', value: 'kicks' },
          { name: 'Vehicles', value: 'vehicles' },
          { name: 'Jam Tracks', value: 'jam_tracks' },
          { name: 'Extras', value: 'extras' },
          { name: 'Exclusives', value: 'exclusives' },
        ],
      },
      {
        name: 'sort',
        description: 'Item sort order',
        type: 3,
        required: false,
        choices: [
          { name: 'Rarity', value: 'rarity' },
          { name: 'Price (V-Bucks)', value: 'price' },
          { name: 'Season', value: 'season' },
          { name: 'Alphabetical', value: 'alphabetical' },
        ],
      },
      {
        name: 'exclusives_only',
        description: 'Only display OG / Exclusive highlighted items',
        type: 5,
        required: false,
      },
      {
        name: 'mode',
        description: 'Optional: toggle vault mode without generating an image',
        type: 3,
        required: false,
        choices: [
          { name: 'Unlock All (OT1 through v44.10)', value: 'unlock_all' },
          { name: 'Progression Mode', value: 'progression' },
        ],
      },
    ],
  },
  {
    name: 'grant',
    description: 'Grant a Fortnite cosmetic or item template ID to your offline locker (find IDs with /search)',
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
    description: "View today's ProjectR-ShopAI rotation (changes daily at 8 PM), force a refresh, or buy with /buy",
    type: 1,
    category: 'Shop & STW',
    example: '/shop rotate:True',
    options: [
      {
        name: 'rotate',
        description: 'Force a new AI Item Shop rotation',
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
    description: 'Inspect loopback isolation, anti-cheat status and local endpoint bindings',
    type: 1,
    category: 'Diagnostics',
    example: '/shield',
  },
  {
    name: 'platform',
    description: 'Configure target device (PC, virtual machine, handheld, Linux, Mac, console, iOS, Android)',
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
          { name: 'Workstation Desktop (Xeon / Threadripper / RTX / Radeon Pro)', value: 'workstation_desktop' },
          { name: 'Workstation Laptop (Mobile Workstation)', value: 'workstation_laptop' },
          { name: 'Virtual Machine (VMware / VirtualBox / Hyper-V / KVM / QEMU / Proxmox / Parallels)', value: 'virtual_machine' },
          { name: 'Windows Handheld (ROG Ally / Legion Go / Claw)', value: 'handheld_windows' },
          { name: 'Linux Desktop (Ubuntu / Fedora / Arch / Proton)', value: 'linux_desktop' },
          { name: 'Steam Deck / Linux Handheld (SteamOS)', value: 'handheld_linux' },
          { name: 'Mac (MacBook / iMac / mini / Studio / Pro — M1-M6+ & Intel)', value: 'mac_apple' },
          { name: 'Xbox Dev Mode (Series X|S, One X|S, One)', value: 'xbox_dev_mode' },
          { name: 'Jailbroken PS4 (PS4 / Slim / Pro — GoldHEN)', value: 'ps4_jailbroken' },
          { name: 'Jailbroken PS5 (PS5 / Slim / Pro — etaHEN + Itemzflow)', value: 'ps5_jailbroken' },
          { name: 'Nintendo Switch (Switch 1 / Lite / OLED / Switch 2 — Homebrew)', value: 'switch_jailbroken' },
          { name: 'iOS (iPhone / iPad — all builds OT1-44.10)', value: 'ios_ch1_s3' },
          { name: 'Android (APK — LAN Bridge)', value: 'android' },
        ],
      },
      {
        name: 'host_ip',
        description: 'Private LAN IP of host (e.g. 192.168.1.50 or Tailscale 100.x) for LAN bridge targets',
        type: 3,
        required: false,
      },
    ],
  },
  {
    name: 'help',
    description: 'Show every Project R command, categories, and quick tips',
    type: 1,
    category: 'Diagnostics',
    example: '/help',
  },
  {
    name: 'play',
    description: 'Set playlist, bot fill, or version and queue an offline game session in one step',
    type: 1,
    category: 'Launcher',
    example: '/play playlist:Reload (Solo) bots:99',
    options: [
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
        description: 'Bot Fill count (0 - 99, placeholder bots)',
        type: 4,
        required: false,
        min_value: 0,
        max_value: 99,
      },
      {
        name: 'version',
        description: 'Optional build version override (OT1 - 44.10)',
        type: 3,
        required: false,
      },
    ],
  },
  {
    name: 'seasons',
    description: 'List supported Fortnite build versions (OT1 - 44.10) and the active season',
    type: 1,
    category: 'Launcher',
    example: '/seasons',
  },
  {
    name: 'loadout',
    description: 'View your equipped loadout, or equip a cosmetic by slot and template ID',
    type: 1,
    category: 'Game & Locker',
    example: '/loadout slot:Outfit template_id:AthenaCharacter:CID_028_Athena_Commando_F_RenegadeRaider',
    options: [
      {
        name: 'slot',
        description: 'Loadout slot to view or change',
        type: 3,
        required: false,
        choices: [
          { name: 'Outfit', value: 'outfit' },
          { name: 'Back Bling', value: 'back_bling' },
          { name: 'Pickaxe', value: 'pickaxe' },
          { name: 'Glider', value: 'glider' },
          { name: 'Emote', value: 'emote' },
          { name: 'Wrap', value: 'wrap' },
          { name: 'Kicks', value: 'shoes' },
          { name: 'Vehicle', value: 'vehicle' },
        ],
      },
      {
        name: 'template_id',
        description: 'Template ID to equip (find IDs with /search)',
        type: 3,
        required: false,
      },
    ],
  },
  {
    name: 'search',
    description: 'Search the cosmetic index by name and return template IDs for /grant and /loadout',
    type: 1,
    category: 'Game & Locker',
    example: '/search query:renegade category:Outfits limit:5',
    options: [
      {
        name: 'query',
        description: 'Cosmetic name or ID text to search for',
        type: 3,
        required: true,
      },
      {
        name: 'category',
        description: 'Optional category filter',
        type: 3,
        required: false,
        choices: [
          { name: 'All', value: 'all' },
          { name: 'Outfits', value: 'outfits' },
          { name: 'Back Blings', value: 'back_blings' },
          { name: 'Pickaxes', value: 'pickaxes' },
          { name: 'Gliders', value: 'gliders' },
          { name: 'Emotes', value: 'emotes' },
          { name: 'Wraps', value: 'wraps' },
          { name: 'Kicks', value: 'kicks' },
          { name: 'Vehicles', value: 'vehicles' },
          { name: 'Jam Tracks', value: 'jam_tracks' },
          { name: 'Extras', value: 'extras' },
          { name: 'Exclusives', value: 'exclusives' },
        ],
      },
      {
        name: 'limit',
        description: 'Maximum results to show (1 - 15, default 8)',
        type: 4,
        required: false,
        min_value: 1,
        max_value: 15,
      },
    ],
  },
  {
    name: 'revoke',
    description: 'Remove a granted cosmetic template ID from your offline locker',
    type: 1,
    category: 'Game & Locker',
    example: '/revoke template_id:AthenaCharacter:CID_028_Athena_Commando_F_RenegadeRaider',
    options: [
      {
        name: 'template_id',
        description: 'Template ID to remove from granted items',
        type: 3,
        required: true,
      },
    ],
  },
  {
    name: 'buy',
    description: 'Buy an item from the current Item Shop using your offline V-Bucks',
    type: 1,
    category: 'Shop & STW',
    example: '/buy item:Star Wand',
    options: [
      {
        name: 'item',
        description: 'Item title or offer ID from /shop',
        type: 3,
        required: true,
      },
    ],
  },
  {
    name: 'ping',
    description: 'Check bot gateway, vault speed, and backend reachability',
    type: 1,
    category: 'Diagnostics',
    example: '/ping',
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
// Trust one reverse proxy only for protocol/host detection (OAuth redirects).
// Rate-limit buckets key on the socket peer address, never on spoofable
// X-Forwarded-For values.
app.set('trust proxy', 1);
app.use(express.json({ limit: '12mb' }));
app.use(cookieParser());

// Lightweight gzip for JSON/text responses (Node zlib only, no extra packages).
// Express res.json() and res.send() both funnel through res.send(), so wrapping
// it once covers API responses without touching every route.
app.use((req, res, next) => {
  if (req.method === 'HEAD' || !/\bgzip\b/i.test(String(req.headers['accept-encoding'] || ''))) {
    next();
    return;
  }
  const originalSend = res.send.bind(res);
  res.send = ((body?: unknown) => {
    try {
      if (
        !res.headersSent &&
        !res.getHeader('Content-Encoding') &&
        res.statusCode !== 204 &&
        res.statusCode !== 304 &&
        (typeof body === 'string' || Buffer.isBuffer(body))
      ) {
        const type = String(res.getHeader('Content-Type') || '').toLowerCase();
        const compressible = /^(application\/(json|javascript|xml)|text\/|image\/svg\+xml)/.test(type);
        if (compressible) {
          const raw = Buffer.isBuffer(body) ? body : Buffer.from(body, 'utf8');
          if (raw.length >= 1024) {
            const compressed = zlib.gzipSync(raw, { level: 6 });
            if (compressed.length < raw.length) {
              res.setHeader('Content-Encoding', 'gzip');
              res.setHeader('Vary', 'Accept-Encoding');
              res.removeHeader('Content-Length');
              res.removeHeader('ETag');
              body = compressed;
            }
          }
        }
      }
    } catch {
      // Compression is best effort; fall through with the original body.
    }
    return originalSend(body);
  }) as express.Response['send'];
  next();
});

const PUBLIC_API_PATHS = new Set([
  '/api/bot/config',
  '/api/bot/commands',
  '/api/auth/url',
  '/api/bot/invite-url',
  '/api/auth/status',
  '/api/auth/logout',
  '/api/bot/register-commands',
  '/api/bot/guilds',
  '/api/discord/link',
]);

function isLoopbackAddress(address: string | undefined): boolean {
  if (!address) return false;
  return address === '127.0.0.1' || address === '::1' || address === '::ffff:127.0.0.1';
}

interface RateBucket {
  hits: number;
  resetAt: number;
}

const rateBuckets = new Map<string, RateBucket>();
const MAX_RATE_BUCKETS = 2048;

function pruneRateBuckets(now: number): void {
  for (const [bucketKey, entry] of rateBuckets) {
    if (entry.resetAt <= now) rateBuckets.delete(bucketKey);
  }
  // If every bucket is still live, evict the oldest insertions so memory stays bounded.
  while (rateBuckets.size >= MAX_RATE_BUCKETS) {
    const oldest = rateBuckets.keys().next().value as string | undefined;
    if (oldest === undefined) break;
    rateBuckets.delete(oldest);
  }
}

function rateLimit(req: express.Request, res: express.Response, maxHits: number, windowMs: number): boolean {
  const address = req.socket.remoteAddress || 'unknown';
  const routeGroup =
    req.path === '/api/auth/url' || req.path === '/api/bot/invite-url'
      ? req.path
      : req.path.startsWith('/auth/callback')
        ? 'oauth-callback'
        : req.path.startsWith('/api/downloads/') || req.path.startsWith('/api/ios/')
          ? 'downloads'
          : 'api';
  const key = `${address}:${routeGroup}`;
  const now = Date.now();
  const bucket = rateBuckets.get(key);
  if (!bucket || bucket.resetAt <= now) {
    if (bucket) rateBuckets.delete(key);
    if (rateBuckets.size >= MAX_RATE_BUCKETS) pruneRateBuckets(now);
    rateBuckets.set(key, { hits: 1, resetAt: now + windowMs });
    return true;
  }
  bucket.hits += 1;
  if (bucket.hits > maxHits) {
    res.setHeader('Retry-After', Math.ceil((bucket.resetAt - now) / 1000));
    res.status(429).json({ error: 'Too many requests.' });
    return false;
  }
  return true;
}

function isPublicApiPath(req: express.Request): boolean {
  if (req.method === 'GET' && req.path.startsWith('/api/downloads/')) return true;
  if (req.method === 'GET' && req.path.startsWith('/api/ios/')) return true;
  if (req.method === 'GET' && req.path.startsWith('/auth/callback')) return true;
  if (req.path.startsWith('/api/vault')) return true;
  if (req.path.startsWith('/api/locker')) return true;
  if (req.path.startsWith('/api/cosmetics')) return true;
  if (req.path.startsWith('/api/projectr')) return true;
  if (req.method === 'GET' && req.path === '/api/shop/tile.png') return true;
  return PUBLIC_API_PATHS.has(req.path);
}

app.use((req, res, next) => {
  if (req.path === '/api/auth/url' || req.path === '/api/bot/invite-url') {
    if (!rateLimit(req, res, 10, 10 * 60 * 1000)) return;
  } else if (
    req.path.startsWith('/auth/callback') ||
    req.path.startsWith('/api/downloads/') ||
    req.path.startsWith('/api/ios/')
  ) {
    if (!rateLimit(req, res, 30, 60 * 1000)) return;
  } else if (req.path.startsWith('/api/')) {
    if (!rateLimit(req, res, 120, 60 * 1000)) return;
  }

  if (
    (req.path === '/api/locker/cache-warm' || req.path === '/api/locker/render') &&
    req.method !== 'GET' &&
    !isAllowedRequestOrigin(req.headers.origin)
  ) {
    res.status(403).json({ error: 'Forbidden.' });
    return;
  }

  if (!req.path.startsWith('/api/') || isPublicApiPath(req)) {
    next();
    return;
  }

  const sid = req.cookies?.[SESSION_COOKIE_NAME] as string | undefined;
  if (!getSessionEntry(sid)) {
    res.status(401).json({ error: 'Authentication required.' });
    return;
  }
  if (!isAllowedRequestOrigin(req.headers.origin) && req.method !== 'GET') {
    res.status(403).json({ error: 'Forbidden.' });
    return;
  }
  next();
});

// Rust-backed vault and Discord OAuth routes (no local profile writers).
app.use(rustPortalRouter);

function hasExactJsonKeys(body: unknown, allowedKeys: string[]): body is Record<string, unknown> {
  if (!body || typeof body !== 'object' || Array.isArray(body)) return false;
  return Object.keys(body).every((key) => allowedKeys.includes(key));
}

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
  path: '/',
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
    gatewayStatus: getBotGatewayStatus(),
  });
});

// Return canonical Discord slash commands supported by ProjectR-Bot.exe
app.get('/api/bot/commands', (_req, res) => {
  res.json({
    hasBotToken: Boolean((process.env['DISCORD_BOT_TOKEN'] || '').trim()),
    commands: DISCORD_SLASH_COMMANDS,
  });
});

// ---------- Auto-update manifest, scan proxy, and cosmetics catalog ----------
const BACKEND_BASE_URL = (
  process.env['PROJECTR_BACKEND_URL'] ||
  `http://127.0.0.1:${process.env['PROJECTR_HTTP_PORT'] || '3551'}`
).replace(/\/+$/, '');

function autoUpdateManifestPaths(): string[] {
  return [
    process.env['PROJECTR_AUTO_UPDATE_MANIFEST'] || '',
    path.resolve('data', 'auto_update_manifest.json'),
    dataPath('auto_update_manifest.json'),
  ].filter(Boolean);
}

let localManifestCache: { stamp: string; manifest: Record<string, unknown> | null } | null = null;

function readLocalAutoUpdateManifestWithStamp(): { manifest: Record<string, unknown> | null; stamp: string } {
  for (const file of autoUpdateManifestPaths()) {
    try {
      const stat = fs.statSync(file);
      if (!stat.isFile()) continue;
      const stamp = `${file}|${stat.mtimeMs}|${stat.size}`;
      if (localManifestCache && localManifestCache.stamp === stamp) {
        return { manifest: localManifestCache.manifest, stamp };
      }
      const manifest = JSON.parse(fs.readFileSync(file, 'utf8')) as Record<string, unknown>;
      localManifestCache = { stamp, manifest };
      return { manifest, stamp };
    } catch {
      // Try the next location.
    }
  }
  localManifestCache = null;
  return { manifest: null, stamp: 'none' };
}

function readLocalAutoUpdateManifest(): Record<string, unknown> | null {
  return readLocalAutoUpdateManifestWithStamp().manifest;
}

async function fetchBackendJson(
  pathname: string,
  init: RequestInit = {},
  timeoutMs = 4000,
): Promise<{ ok: boolean; status: number; body: unknown }> {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  try {
    // Attach the admin key on the server side only, so portal browser code can
    // use protected backend routes without ever seeing the secret.
    const backendAdminKey = (
      process.env['PROJECTR_ADMIN_API_KEY'] ||
      process.env['PROJECTR_ADMIN_TOKEN'] ||
      ''
    ).trim();
    const resp = await fetch(`${BACKEND_BASE_URL}${pathname}`, {
      ...init,
      signal: controller.signal,
      headers: {
        Accept: 'application/json',
        ...(backendAdminKey ? { Authorization: `Bearer ${backendAdminKey}` } : {}),
        ...(init.headers || {}),
      },
    });
    const text = await resp.text();
    let body: unknown = null;
    try {
      body = text ? JSON.parse(text) : null;
    } catch {
      body = text;
    }
    return { ok: resp.ok, status: resp.status, body };
  } catch (err) {
    return {
      ok: false,
      status: 0,
      body: { error: err instanceof Error ? err.message : String(err) },
    };
  } finally {
    clearTimeout(timer);
  }
}

app.get('/api/projectr/auto-update/status', async (_req, res) => {
  const backend = await fetchBackendJson('/api/projectr/auto-update/manifest', {}, 2500);
  const backendManifest =
    backend.ok && backend.body && typeof backend.body === 'object'
      ? ((backend.body as Record<string, unknown>)['manifest'] ?? backend.body)
      : null;
  const localManifest = backendManifest ? null : readLocalAutoUpdateManifest();
  res.json({
    ok: true,
    backendReachable: backend.ok,
    backendUrl: BACKEND_BASE_URL,
    manifestPath: autoUpdateManifestPaths().find((file) => fs.existsSync(file)) || null,
    source: backendManifest ? 'backend' : localManifest ? 'local' : 'none',
    manifest: backendManifest || localManifest,
  });
});

app.get('/api/projectr/auto-update/manifest', async (_req, res) => {
  const backend = await fetchBackendJson('/api/projectr/auto-update/manifest', {}, 2500);
  if (backend.ok && backend.body && typeof backend.body === 'object') {
    const wrapper = backend.body as Record<string, unknown>;
    res.json(wrapper['manifest'] ?? wrapper);
    return;
  }
  const local = readLocalAutoUpdateManifest();
  if (local) {
    res.json(local);
    return;
  }
  res.status(404).json({ error: 'No auto-update manifest exists yet. Run a scan first.' });
});

app.post('/api/projectr/auto-update/scan', async (req, res) => {
  if (!isAllowedRequestOrigin(req.headers.origin)) {
    res.status(403).json({ error: 'Forbidden origin' });
    return;
  }
  const body = (req.body || {}) as Record<string, unknown>;
  const forward: Record<string, unknown> = {};
  if (typeof body['build_folder'] === 'string') forward['build_folder'] = body['build_folder'];
  if (typeof body['build_version'] === 'string') forward['build_version'] = body['build_version'];
  if (Array.isArray(body['extra_dirs'])) {
    forward['extra_dirs'] = body['extra_dirs'].filter((v): v is string => typeof v === 'string');
  }
  const backend = await fetchBackendJson(
    '/api/projectr/auto-update/scan',
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(forward),
    },
    60000,
  );
  if (!backend.ok) {
    res.status(backend.status === 0 ? 503 : backend.status).json({
      error: 'Backend scan failed. Start ProjectR-Backend first.',
      detail: backend.body,
      backendUrl: BACKEND_BASE_URL,
    });
    return;
  }
  res.json(backend.body);
});

app.get('/api/projectr/console/history', async (req, res) => {
  const rawLimit = typeof req.query['limit'] === 'string' ? req.query['limit'] : '40';
  const limit = /^\d{1,3}$/.test(rawLimit) ? rawLimit : '40';
  const backend = await fetchBackendJson(`/api/projectr/console/history?limit=${limit}`, {}, 2500);
  if (backend.ok && backend.body && typeof backend.body === 'object') {
    res.json(backend.body);
    return;
  }
  res.status(503).json({
    ok: false,
    backendReachable: false,
    hookConnected: false,
    pending: 0,
    records: [],
    allowed: [],
    error: 'Backend console bridge is offline. Start ProjectR-Backend first.',
    detail: backend.body,
    backendUrl: BACKEND_BASE_URL,
  });
});

app.post('/api/projectr/console/command', async (req, res) => {
  if (!isAllowedRequestOrigin(req.headers.origin)) {
    res.status(403).json({ error: 'Forbidden origin' });
    return;
  }
  const body = (req.body || {}) as Record<string, unknown>;
  const command = typeof body['command'] === 'string' ? body['command'] : '';
  const forward = { command, source: 'portal' };
  const backend = await fetchBackendJson(
    '/api/projectr/console/command',
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(forward),
    },
    3000,
  );
  if (!backend.ok) {
    const status = backend.status === 0 ? 503 : backend.status;
    const detail = backend.body && typeof backend.body === 'object' ? (backend.body as Record<string, unknown>) : {};
    res.status(status).json({
      error:
        typeof detail['error'] === 'string'
          ? detail['error']
          : 'Backend console bridge is offline. Start ProjectR-Backend first.',
      detail: backend.body,
      backendUrl: BACKEND_BASE_URL,
    });
    return;
  }
  res.json(backend.body);
});

interface CatalogCosmetic {
  id: string;
  templateId: string;
  name: string;
  kind: string;
  category: string;
  source: string;
  owned: boolean;
  rarity?: string;
  iconUrl?: string | null;
  path?: string;
  isReleased?: boolean;
  styleChannels?: ResolvedStyleChannel[];
}

let athenaCatalogCache: { mtimeMs: number; items: CatalogCosmetic[] } | null = null;
let cosmeticMetaCache: { mtimeMs: number; byTemplate: Map<string, { name?: string; rarity?: string; iconUrl?: string | null }> } | null = null;

function readCosmeticMetaMap(): Map<string, { name?: string; rarity?: string; iconUrl?: string | null }> {
  const file = cosmeticsMetaPath();
  try {
    if (!fs.existsSync(file)) return new Map();
    const stat = fs.statSync(file);
    if (cosmeticMetaCache && cosmeticMetaCache.mtimeMs === stat.mtimeMs) {
      return cosmeticMetaCache.byTemplate;
    }
    const parsed = JSON.parse(fs.readFileSync(file, 'utf8')) as {
      itemsById?: Record<string, { templateId?: string; name?: string; rarity?: string; iconUrl?: string | null }>;
    };
    const byTemplate = new Map<string, { name?: string; rarity?: string; iconUrl?: string | null }>();
    for (const meta of Object.values(parsed.itemsById || {})) {
      if (meta.templateId) {
        byTemplate.set(meta.templateId, { name: meta.name, rarity: meta.rarity, iconUrl: meta.iconUrl });
      }
    }
    cosmeticMetaCache = { mtimeMs: stat.mtimeMs, byTemplate };
    return byTemplate;
  } catch {
    return new Map();
  }
}

function categoryForKind(kind: string, templateId: string): string {
  const raw = `${kind} ${templateId}`.toLowerCase();
  if (raw.includes('athenacharacter') || raw.includes('cid_')) return 'Outfit';
  if (raw.includes('athenabackpack') || raw.includes('bid_')) return 'Back Bling';
  if (raw.includes('athenapickaxe') || raw.includes('pickaxe_')) return 'Pickaxe';
  if (raw.includes('athenaglider') || raw.includes('glider_')) return 'Glider';
  if (raw.includes('athenadance') || raw.includes('eid_')) return 'Emote';
  if (raw.includes('athenaitemwrap') || raw.includes('wrap_')) return 'Wrap';
  if (raw.includes('skydivecontrail') || raw.includes('contrail_')) return 'Contrail';
  if (raw.includes('cosmeticshoes') || raw.includes('shoes_')) return 'Kicks';
  if (raw.includes('sparkssong') || raw.includes('jamtrack')) return 'Jam Track';
  if (raw.includes('sparks') || raw.includes('instrument') || raw.includes('music')) return 'Instrument';
  if (raw.includes('companion') || raw.includes('sidekick')) return 'Companion';
  if (raw.includes('vehicle')) return 'Vehicle';
  if (raw.includes('juno') || raw.includes('legokit')) return 'LEGO Kit';
  if (raw.includes('weapon') || raw.includes('wid_')) return 'Weapon';
  return 'Other';
}

function readAthenaCosmetics(): CatalogCosmetic[] {
  const file = athenaExportPath();
  try {
    if (!fs.existsSync(file)) return [];
    const stat = fs.statSync(file);
    if (athenaCatalogCache && athenaCatalogCache.mtimeMs === stat.mtimeMs) {
      return athenaCatalogCache.items;
    }
    const parsed = JSON.parse(fs.readFileSync(file, 'utf8')) as {
      profileChanges?: Array<{ profile?: { items?: Record<string, { templateId?: string }> } }>;
    };
    const profile = parsed.profileChanges?.[0]?.profile;
    const metaByTemplate = readCosmeticMetaMap();
    const items: CatalogCosmetic[] = [];
    for (const templateId of Object.keys(profile?.items || {})) {
      const [kind, id] = templateId.split(':', 2);
      if (!id) continue;
      const meta = metaByTemplate.get(templateId);
      items.push({
        id,
        templateId,
        name: meta?.name || prettifyTemplateName(templateId),
        kind: kind || 'Item',
        category: categoryForKind(kind || '', templateId),
        source: 'athena',
        owned: true,
        rarity: meta?.rarity,
        iconUrl: meta?.iconUrl ?? null,
      });
    }
    athenaCatalogCache = { mtimeMs: stat.mtimeMs, items };
    return items;
  } catch {
    return [];
  }
}

interface CosmeticsCatalog {
  items: CatalogCosmetic[];
  counts: Record<string, number>;
  sources: Record<string, number>;
}

function fileFingerprint(file: string): string {
  try {
    const stat = fs.statSync(file);
    return `${stat.mtimeMs}:${stat.size}`;
  } catch {
    return 'missing';
  }
}

let cosmeticsCatalogCache: Array<{ key: string; catalog: CosmeticsCatalog }> = [];

function cosmeticsCatalogKey(vault: PortalVaultState, manifestStamp: string): string {
  const granted = vault.grantedItems.map((item) => item.templateId).join(',');
  const equipped = Object.values(vault.equipped).join(',');
  return [
    manifestStamp,
    fileFingerprint(athenaExportPath()),
    fileFingerprint(cosmeticsMetaPath()),
    vault.progressionMode,
    granted,
    equipped,
    JSON.stringify(vault.itemStyles || {}),
  ].join('|');
}

function buildCosmeticsCatalog(): CosmeticsCatalog {
  const manifestInfo = readLocalAutoUpdateManifestWithStamp();
  const vault = getVault();
  const key = cosmeticsCatalogKey(vault, manifestInfo.stamp);
  const cached = cosmeticsCatalogCache.find((entry) => entry.key === key);
  if (cached) return cached.catalog;
  const catalog = buildCosmeticsCatalogUncached(vault, manifestInfo.manifest);
  cosmeticsCatalogCache = [{ key, catalog }, ...cosmeticsCatalogCache.filter((entry) => entry.key !== key)].slice(0, 4);
  return catalog;
}

function readReleasedCosmeticMetas(): CosmeticMetadata[] {
  const file = cosmeticsMetaPath();
  try {
    if (!fs.existsSync(file)) return [];
    const parsed = JSON.parse(fs.readFileSync(file, 'utf8')) as {
      schemaVersion?: number;
      itemsById?: Record<string, CosmeticMetadata>;
    };
    if ((parsed.schemaVersion !== 3 && parsed.schemaVersion !== 4) || !parsed.itemsById) return [];
    return Object.values(parsed.itemsById).filter((m) => m && m.isReleased === true && m.templateId);
  } catch {
    return [];
  }
}

function buildCosmeticsCatalogUncached(
  vault: PortalVaultState,
  manifest: Record<string, unknown> | null,
): CosmeticsCatalog {
  const ownedTemplates = new Set<string>();
  if (vault.progressionMode === 'unlock_all') {
    for (const item of readAthenaCosmetics()) ownedTemplates.add(item.templateId);
  }
  for (const item of vault.grantedItems) ownedTemplates.add(item.templateId);
  const equipped = vault.equipped as unknown as Record<string, string>;
  for (const value of Object.values(equipped)) {
    if (typeof value === 'string' && value) ownedTemplates.add(value);
  }

  const byTemplate = new Map<string, CatalogCosmetic>();
  const add = (item: CatalogCosmetic) => {
    const key = item.templateId || item.id;
    if (!key) return;
    const existing = byTemplate.get(key);
    if (existing) {
      if (item.owned) existing.owned = true;
      if (item.styleChannels && !existing.styleChannels) existing.styleChannels = item.styleChannels;
      if (item.iconUrl && !existing.iconUrl) existing.iconUrl = item.iconUrl;
      if (item.rarity && !existing.rarity) existing.rarity = item.rarity;
      if (item.isReleased) existing.isReleased = true;
      return;
    }
    byTemplate.set(key, { ...item, owned: item.owned || ownedTemplates.has(key) });
  };

  const manifestCosmetics = Array.isArray(manifest?.['cosmetics'])
    ? (manifest['cosmetics'] as Array<Record<string, unknown>>)
    : [];
  const releasedMetas = readReleasedCosmeticMetas();
  const unlockAll = vault.progressionMode === 'unlock_all';
  for (const meta of releasedMetas) {
    add({
      id: meta.id,
      templateId: meta.templateId,
      name: meta.name,
      kind: meta.backendType,
      category: meta.category || categoryForKind(meta.backendType, meta.templateId),
      source: 'cosmetic-index',
      owned: unlockAll,
      rarity: meta.rarity,
      iconUrl: meta.iconUrl,
      isReleased: true,
      styleChannels: resolveItemStyleState(meta, vault.itemStyles),
    });
  }
  for (const entry of manifestCosmetics) {
    const id = String(entry['id'] || entry['name'] || '');
    if (!id) continue;
    const kind = String(entry['kind'] || 'Cosmetic');
    const templateId = String(entry['templateId'] || `${kind}:${id}`);
    add({
      id,
      templateId,
      name: String(entry['name'] || id),
      kind,
      category: categoryForKind(kind, templateId),
      source: String(entry['source'] || 'auto-update'),
      owned: false,
      path: typeof entry['path'] === 'string' ? entry['path'] : undefined,
    });
  }
  for (const item of readAthenaCosmetics()) add(item);
  for (const item of vault.grantedItems) {
    add({
      id: item.templateId.split(':')[1] || item.templateId,
      templateId: item.templateId,
      name: item.name,
      kind: item.templateId.split(':')[0] || 'Item',
      category: item.category,
      source: 'vault',
      owned: true,
    });
  }

  const items = Array.from(byTemplate.values()).sort((a, b) => a.name.localeCompare(b.name));
  const counts: Record<string, number> = { All: items.length };
  const sources: Record<string, number> = {};
  for (const item of items) {
    counts[item.category] = (counts[item.category] || 0) + 1;
    sources[item.source] = (sources[item.source] || 0) + 1;
  }
  return { items, counts, sources };
}

function serveCosmeticsCatalog(req: express.Request, res: express.Response) {
  const catalog = buildCosmeticsCatalog();
  const search = String(req.query['search'] || '').trim().toLowerCase();
  const category = String(req.query['category'] || '').trim().toLowerCase();
  const kind = String(req.query['kind'] || '').trim().toLowerCase();
  const ownedOnly = req.query['owned'] === '1' || req.query['owned'] === 'true';
  const limitRaw = Number.parseInt(String(req.query['limit'] || '250'), 10);
  const offsetRaw = Number.parseInt(String(req.query['offset'] || '0'), 10);
  const limit = Number.isFinite(limitRaw) ? Math.max(1, Math.min(2000, limitRaw)) : 250;
  const offset = Number.isFinite(offsetRaw) ? Math.max(0, offsetRaw) : 0;
  const filtered = catalog.items.filter((item) => {
    if (ownedOnly && !item.owned) return false;
    if (category && category !== 'all' && item.category.toLowerCase() !== category) return false;
    if (kind && item.kind.toLowerCase() !== kind) return false;
    if (search) {
      const hay = `${item.name} ${item.id} ${item.templateId} ${item.source}`.toLowerCase();
      if (!hay.includes(search)) return false;
    }
    return true;
  });
  res.json({
    ok: true,
    total: filtered.length,
    allTotal: catalog.items.length,
    counts: catalog.counts,
    sources: catalog.sources,
    limit,
    offset,
    items: filtered.slice(offset, offset + limit),
  });
}

app.get('/api/cosmetics', serveCosmeticsCatalog);
app.get('/api/projectr/cosmetics', serveCosmeticsCatalog);

// Creative 1v1 creator + mnemonic links are owned by the Rust backend. The
// portal only proxies these requests so server.ts keeps no duplicate logic.
async function proxyCreativeBackend(req: express.Request, res: express.Response, pathname: string, method = 'GET') {
  const init: RequestInit = { method };
  if (method !== 'GET' && method !== 'HEAD') {
    init.headers = { 'Content-Type': 'application/json' };
    init.body = JSON.stringify(req.body ?? {});
  }
  const backend = await fetchBackendJson(pathname, init, 6000);
  if (!backend.ok && backend.status === 0) {
    res.status(503).json({
      error: 'ProjectR-Backend is offline. Start it to create or look up 1v1 creative islands.',
      backendUrl: BACKEND_BASE_URL,
    });
    return;
  }
  res.status(backend.status || 502).json(backend.body ?? { error: 'Backend returned an empty response.' });
}

app.post('/api/projectr/creative/1v1/create', (req, res) => {
  void proxyCreativeBackend(req, res, '/api/projectr/creative/1v1/create', 'POST');
});
app.get('/api/projectr/creative/1v1/:code', (req, res) => {
  void proxyCreativeBackend(req, res, `/api/projectr/creative/1v1/${encodeURIComponent(String(req.params.code || ''))}`);
});
app.get('/api/projectr/creative/islands', (req, res) => {
  void proxyCreativeBackend(req, res, '/api/projectr/creative/islands');
});
app.get('/links/api/fn/mnemonic/:mnemonic/related', (req, res) => {
  void proxyCreativeBackend(req, res, `/links/api/fn/mnemonic/${encodeURIComponent(String(req.params.mnemonic || ''))}/related`);
});

// Direct allowlisted downloads for one-click installer scripts & pre-configured ProjectR.toml
const DOWNLOAD_ALLOWLIST: Record<string, { diskPath: string; contentType: string; downloadName: string }> = {
  'Install-ProjectR.bat': {
    diskPath: 'installers/Install-ProjectR.bat',
    contentType: 'application/octet-stream',
    downloadName: 'Install-ProjectR.bat',
  },
  'Install-ProjectR-Cert.bat': {
    diskPath: 'installers/Install-ProjectR-Cert.bat',
    contentType: 'application/octet-stream',
    downloadName: 'Install-ProjectR-Cert.bat',
  },
  'install-root-ca.ps1': {
    diskPath: 'installers/install-root-ca.ps1',
    contentType: 'text/plain; charset=utf-8',
    downloadName: 'install-root-ca.ps1',
  },
  'Install-ProjectR.command': {
    diskPath: 'installers/Install-ProjectR.command',
    contentType: 'application/octet-stream',
    downloadName: 'Install-ProjectR.command',
  },
  'install-projectr.sh': {
    diskPath: 'installers/install-projectr.sh',
    contentType: 'text/x-shellscript; charset=utf-8',
    downloadName: 'install-projectr.sh',
  },
  'ProjectR-Setup.iss': {
    diskPath: 'installers/ProjectR-Setup.iss',
    contentType: 'text/plain; charset=utf-8',
    downloadName: 'ProjectR-Setup.iss',
  },
  'ProjectR.toml': {
    diskPath: 'ProjectR.toml',
    contentType: 'text/plain; charset=utf-8',
    downloadName: 'ProjectR.toml',
  },
  'patch_ios_ipa.py': {
    diskPath: 'installers/patch_ios_ipa.py',
    contentType: 'text/x-python; charset=utf-8',
    downloadName: 'patch_ios_ipa.py',
  },
  'patch_android_apk.py': {
    diskPath: 'installers/patch_android_apk.py',
    contentType: 'text/x-python; charset=utf-8',
    downloadName: 'patch_android_apk.py',
  },
};

app.get('/api/downloads/:file', (req, res) => {
  const fileKey = String(req.params['file'] || '');
  const entry = DOWNLOAD_ALLOWLIST[fileKey];
  if (!entry) {
    res.status(404).json({ error: 'Requested installer file not found.' });
    return;
  }
  const resolved = path.resolve(entry.diskPath);
  const root = path.resolve('.');
  const relative = path.relative(root, resolved);
  if (relative.startsWith('..') || path.isAbsolute(relative)) {
    res.status(404).json({ error: 'Requested installer file not found.' });
    return;
  }
  if (!fs.existsSync(resolved)) {
    res.status(404).json({ error: 'File unavailable on server.' });
    return;
  }
  let body = fs.readFileSync(resolved, 'utf8');
  if (fileKey === 'ProjectR.toml') {
    const clientId = (process.env['DISCORD_CLIENT_ID'] || '').trim();
    if (isSnowflake(clientId)) {
      body = body.replace(/client_id\s*=\s*"[^"]+"/, `client_id = "${clientId}"`);
    }
  }
  res.setHeader('Content-Type', entry.contentType);
  res.setHeader('Content-Disposition', `attachment; filename="${entry.downloadName}"`);
  res.send(body);
});

// iOS Chapter 1 Season 3 (v3.5) hosting. Put the patched, decrypted IPA and your
// Root CA in ios-dist/ (or IOS_DIST_DIR). Never commit the IPA to this repository.
const IOS_DIST_DIR = path.resolve(process.env['IOS_DIST_DIR'] || 'ios-dist');
const IOS_IPA_FILENAME = 'ProjectR-3.5.ipa';
const IOS_ROOT_CA_FILENAME = 'projectr-root-ca.crt';
const IOS_BUNDLE_ID = 'com.epicgames.FortniteGame';
const IOS_BUILD_VERSION = '3.5';

function iosPublicBaseUrl(req: express.Request): string {
  const configured = (process.env['IOS_PUBLIC_BASE_URL'] || process.env['APP_URL'] || '')
    .trim()
    .replace(/\/+$/, '');
  if (configured) return configured;
  return `${req.protocol}://${req.get('host')}`;
}

function xmlEscape(value: string): string {
  return value
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&apos;');
}

function buildIosManifestPlist(baseUrl: string): string {
  const ipaUrl = `${baseUrl}/ios/${IOS_IPA_FILENAME}`;
  return `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>items</key>
  <array>
    <dict>
      <key>assets</key>
      <array>
        <dict>
          <key>kind</key>
          <string>software-package</string>
          <key>url</key>
          <string>${xmlEscape(ipaUrl)}</string>
        </dict>
      </array>
      <key>metadata</key>
      <dict>
        <key>bundle-identifier</key>
        <string>${IOS_BUNDLE_ID}</string>
        <key>bundle-version</key>
        <string>${IOS_BUILD_VERSION}</string>
        <key>kind</key>
        <string>software</string>
        <key>title</key>
        <string>Project R — Chapter 1 Season 3 (v3.5)</string>
      </dict>
    </dict>
  </array>
</dict>
</plist>
`;
}

app.get('/api/ios/status', (req, res) => {
  const baseUrl = iosPublicBaseUrl(req);
  const ipaUrl = `${baseUrl}/ios/${IOS_IPA_FILENAME}`;
  const rootCaUrl = `${baseUrl}/ios/${IOS_ROOT_CA_FILENAME}`;
  const manifestUrl = `${baseUrl}/api/ios/manifest.plist`;
  res.json({
    platform: 'ios_ch1_s3',
    label: 'iOS (iPhone / iPad — Chapter 1 Season 3, v3.5)',
    bundleIdentifier: IOS_BUNDLE_ID,
    version: IOS_BUILD_VERSION,
    publicBaseUrl: baseUrl,
    ipaAvailable: fs.existsSync(path.join(IOS_DIST_DIR, IOS_IPA_FILENAME)),
    rootCaAvailable: fs.existsSync(path.join(IOS_DIST_DIR, IOS_ROOT_CA_FILENAME)),
    ipaUrl,
    rootCaUrl,
    manifestUrl,
    otaInstallUrl: `itms-services://?action=download-manifest&url=${encodeURIComponent(manifestUrl)}`,
    patchScriptUrl: `${baseUrl}/api/downloads/patch_ios_ipa.py`,
    distHint: `Place ${IOS_IPA_FILENAME} and ${IOS_ROOT_CA_FILENAME} in the portal ios-dist/ folder and serve this portal over HTTPS for OTA installs.`,
  });
});

app.get('/api/ios/manifest.plist', (req, res) => {
  res.setHeader('Content-Type', 'application/xml; charset=utf-8');
  res.setHeader('Content-Disposition', 'inline; filename="manifest.plist"');
  res.send(buildIosManifestPlist(iosPublicBaseUrl(req)));
});

app.use('/ios', express.static(IOS_DIST_DIR, { index: false, dotfiles: 'deny' }));

// Persistent Cloud/Portal Locker & Stats API (works without launching the game)

async function syncBackendShop(
  kind: 'rotate' | 'auto' | 'custom',
  payload?: Record<string, unknown>,
): Promise<boolean> {
  const pathname = kind === 'rotate'
    ? '/api/projectr/shop/rotate'
    : kind === 'auto'
      ? '/api/projectr/shop/auto'
      : '/api/projectr/shop/custom';
  const backend = await fetchBackendJson(
    pathname,
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload ?? {}),
    },
    2500,
  );
  return backend.ok;
}



app.get('/api/shop/tile.png', async (req, res) => {
  const query = req.query as Record<string, unknown>;
  const read = (key: string, fallback: string): string => {
    const value = query[key];
    return typeof value === 'string' ? value : fallback;
  };
  const title = read('title', 'Shop Offer').replace(/[\u0000-\u001f\u007f]/g, ' ').trim().slice(0, 64) || 'Shop Offer';
  const rawSection = read('section', 'Featured').trim();
  const section = ['Featured', 'Daily', 'Curated Bundles', 'Weekly', 'Seasonal'].includes(rawSection) ? rawSection : 'Featured';
  const rawRarity = read('rarity', 'Epic').trim();
  const rarity = ['Common', 'Uncommon', 'Rare', 'Epic', 'Legendary', 'Icon', 'Marvel', 'Gaming'].includes(rawRarity) ? rawRarity : 'Epic';
  const rawCategory = read('category', 'Other').trim();
  const category = ['Outfit', 'Back Bling', 'Pickaxe', 'Glider', 'Emote', 'Wrap', 'Kicks', 'Vehicle', 'Instrument', 'Other'].includes(rawCategory) ? rawCategory : 'Other';
  const parsedPrice = Number.parseInt(read('price', '0'), 10);
  const priceVbucks = Number.isFinite(parsedPrice) ? Math.min(1_000_000, Math.max(0, parsedPrice)) : 0;
  try {
    const png = await renderShopTilePng({ title, section, rarity, category, priceVbucks });
    res.setHeader('Content-Type', 'image/png');
    res.setHeader('Cache-Control', 'public, max-age=3600');
    res.setHeader('X-Content-Type-Options', 'nosniff');
    res.send(png);
  } catch {
    res.status(500).json({ error: 'Could not render shop tile.' });
  }
});








async function syncBackendEquip(slot: string, templateId: string): Promise<boolean> {
  const adminToken = process.env['PROJECTR_ADMIN_TOKEN']?.trim();
  const backend = await fetchBackendJson(
    '/api/projectr/equip',
    {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        ...(adminToken ? { Authorization: `Bearer ${adminToken}` } : {}),
      },
      body: JSON.stringify({ slot, templateId }),
    },
    2500,
  );
  return backend.ok;
}


app.get('/api/locker/cache-status', (_req, res) => {
  res.json({ ok: true, cache: getCosmeticCacheStats() });
});

app.post('/api/locker/cache-warm', async (req, res) => {
  const body = (req.body ?? {}) as Record<string, unknown>;
  if (!hasExactJsonKeys(body, ['sprites', 'refresh'])) {
    res.status(400).json({ error: 'Invalid request payload.' });
    return;
  }
  if (body.refresh !== undefined && typeof body.refresh !== 'boolean') {
    res.status(400).json({ error: 'refresh must be true or false.' });
    return;
  }
  if (body.sprites !== undefined && (typeof body.sprites !== 'number' || !Number.isFinite(body.sprites))) {
    res.status(400).json({ error: 'sprites must be a number.' });
    return;
  }
  const spriteLimit = typeof body.sprites === 'number' ? Math.max(1, Math.min(2000, Math.trunc(body.sprites))) : 250;
  try {
    await getCosmeticIndex(body.refresh === true);
    const warm = await warmReleasedSprites(spriteLimit);
    res.json({ ok: true, cache: getCosmeticCacheStats(), warm });
  } catch (err) {
    res.status(502).json({
      ok: false,
      error: err instanceof Error ? err.message : 'Failed to refresh cosmetic index.',
    });
  }
});


app.post('/api/locker/render', async (req, res) => {
  try {
    const body = (req.body || {}) as Record<string, unknown>;
    if (!hasExactJsonKeys(body, [
      'source',
      'target',
      'athenaJson',
      'theme',
      'category',
      'sort',
      'exclusivesOnly',
      'displayName',
    ])) {
      res.status(400).json({ error: 'Invalid request payload.' });
      return;
    }
    const sources = ['account', 'fortnite_gg', 'athena_json', 'athena'];
    const themes = ['ak47', 'fortnite_gg'];
    const categories = [
      'all',
      'exclusives',
      'outfits',
      'back_blings',
      'pickaxes',
      'gliders',
      'emotes',
      'wraps',
      'kicks',
      'vehicles',
      'jam_tracks',
      'extras',
    ];
    const sorts = ['rarity', 'price', 'season', 'alphabetical'];
    if (
      (body['source'] !== undefined &&
        (typeof body['source'] !== 'string' || !sources.includes(body['source']))) ||
      (body['target'] !== undefined &&
        (typeof body['target'] !== 'string' || body['target'].length > 4096)) ||
      (body['athenaJson'] !== undefined && typeof body['athenaJson'] !== 'string') ||
      (body['theme'] !== undefined &&
        (typeof body['theme'] !== 'string' || !themes.includes(body['theme']))) ||
      (body['category'] !== undefined &&
        (typeof body['category'] !== 'string' || !categories.includes(body['category']))) ||
      (body['sort'] !== undefined &&
        (typeof body['sort'] !== 'string' || !sorts.includes(body['sort']))) ||
      (body['exclusivesOnly'] !== undefined && typeof body['exclusivesOnly'] !== 'boolean') ||
      (body['displayName'] !== undefined &&
        (typeof body['displayName'] !== 'string' || body['displayName'].length > 80))
    ) {
      res.status(400).json({ error: 'Invalid request payload.' });
      return;
    }
    const rawSource = String(body['source'] || 'account').toLowerCase();
    const source: LockerSource =
      rawSource === 'fortnite_gg'
        ? 'fortnite_gg'
        : rawSource === 'athena_json' || rawSource === 'athena'
          ? 'athena_json'
          : 'account';
    const rawTheme = String(body['theme'] || 'ak47');
    const theme: LockerTheme = rawTheme === 'fortnite_gg' ? 'fortnite_gg' : 'ak47';
    const allowedCats = new Set<LockerCategoryFilter>([
      'all',
      'exclusives',
      'outfits',
      'back_blings',
      'pickaxes',
      'gliders',
      'emotes',
      'wraps',
      'kicks',
      'vehicles',
      'jam_tracks',
      'extras',
    ]);
    const rawCat = String(body['category'] || 'all') as LockerCategoryFilter;
    const category: LockerCategoryFilter = allowedCats.has(rawCat) ? rawCat : 'all';
    const allowedSorts = new Set<LockerSortMode>(['rarity', 'price', 'season', 'alphabetical']);
    const rawSort = String(body['sort'] || 'rarity') as LockerSortMode;
    const sort: LockerSortMode = allowedSorts.has(rawSort) ? rawSort : 'rarity';

    const result = await renderLockerCollage({
      source,
      target: typeof body['target'] === 'string' ? body['target'] : undefined,
      athenaJson: body['athenaJson'],
      theme,
      category,
      sort,
      exclusivesOnly: Boolean(body['exclusivesOnly']),
      displayNameOverride:
        typeof body['displayName'] === 'string' && body['displayName'].trim()
          ? body['displayName'].trim()
          : undefined,
    });

    const isVaultBacked =
      source === 'account' ||
      (source === 'athena_json' &&
        !(typeof body['athenaJson'] === 'string' && body['athenaJson'].trim()) &&
        !(typeof body['target'] === 'string' && body['target'].trim()));
    const v = isVaultBacked ? getVault() : null;

    res.json({
      ok: true,
      summary: result.summary,
      accountStats: v
        ? {
            buildVersion: v.buildVersion,
            progressionMode: v.progressionMode,
            vbucks: v.vbucks,
            returnTickets: v.returnTickets,
            battlePassLevel: v.battlePassLevel,
            xp: v.xp,
            wins: v.stats.wins,
            eliminations: v.stats.eliminations,
            matchesPlayed: v.stats.matchesPlayed,
            stwPowerLevel: v.stwPowerLevel,
            solidGoldPeelyPercent: v.solidGoldPeelyPercent,
            scratched8BallPercent: v.scratched8BallPercent,
          }
        : undefined,
      imageDataUrl: `data:${result.summary.mimeType};base64,${result.buffer.toString('base64')}`,
    });
  } catch (err) {
    res.status(400).json({
      ok: false,
      error: err instanceof Error ? err.message : 'Failed to generate locker image.',
    });
  }
});







// Start Discord OAuth 2.0 user + guild linking flow

// Start Discord OAuth 2.0 Code Grant flow that BOTH links user account AND adds the bot to a server

// Discord OAuth callback (both with and without trailing slash)

// Return connection state, linked Discord account profile, and manageable Discord servers

// Link the user's selected Discord server to their ProjectR-Bot configuration

// List Discord servers the bot application itself has already joined
app.get('/api/bot/guilds', async (_req, res) => {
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
    // Register canonical commands ONCE globally and clear any duplicate per-guild overrides
    // so Discord never displays the same slash commands twice inside a server.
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
        // Send empty [] to clear duplicate guild-scoped commands; Global commands handle all servers cleanly.
        const gResp = await fetch(
          `${DISCORD_API_BASE}/applications/${clientId}/guilds/${g.id}/commands`,
          { method: 'PUT', headers, body: '[]' },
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

  // Single-target sync: clear global commands when registering guild-only to avoid duplicates
  if (rawGuildId) {
    await fetch(`${DISCORD_API_BASE}/applications/${clientId}/commands`, {
      method: 'PUT',
      headers,
      body: '[]',
    }).catch(() => {});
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
  const clientId = (process.env['DISCORD_CLIENT_ID'] || '').trim();
  const botToken = (process.env['DISCORD_BOT_TOKEN'] || '').trim();
  if (!isSnowflake(clientId)) {
    res.status(400).json({ error: 'DISCORD_CLIENT_ID must be a valid Discord Application Snowflake.' });
    return;
  }
  if (!botToken) {
    res.status(400).json({
      error:
        'DISCORD_BOT_TOKEN is not configured locally. Set $env:DISCORD_BOT_TOKEN on Windows or export DISCORD_BOT_TOKEN on Linux/macOS before running ProjectR-Bot.',
    });
    return;
  }

  if (!hasExactJsonKeys(req.body, ['guildId', 'syncAll'])) {
    res.status(400).json({ error: 'Invalid request payload.' });
    return;
  }
  const body = req.body as { guildId?: unknown; syncAll?: unknown };
  if (
    (body.guildId !== undefined && typeof body.guildId !== 'string') ||
    (body.syncAll !== undefined && typeof body.syncAll !== 'boolean')
  ) {
    res.status(400).json({ error: 'Invalid request payload.' });
    return;
  }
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


interface StaticGzipEntry {
  stamp: string;
  body: Buffer;
  compressed: boolean;
  contentType: string;
  cacheControl: string;
  etag: string;
}

const staticGzipCache = new Map<string, StaticGzipEntry>();
const STATIC_GZIP_TYPES: Record<string, string> = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.json': 'application/json; charset=utf-8',
};

/** Serve production static text assets with gzip from a small mtime-keyed cache. */
function serveCompressedStatic(
  distPath: string,
  req: express.Request,
  res: express.Response,
  overridePath?: string,
): boolean {
  if (req.method !== 'GET' && req.method !== 'HEAD') return false;
  if (!/\bgzip\b/i.test(String(req.headers['accept-encoding'] || ''))) return false;
  let pathname = overridePath ?? req.path;
  if (!overridePath) {
    try {
      pathname = decodeURIComponent(pathname);
    } catch {
      return false;
    }
  }
  if (pathname === '/' || pathname === '') pathname = '/index.html';
  if (pathname.includes('\0')) return false;
  const ext = path.extname(pathname).toLowerCase();
  const contentType = STATIC_GZIP_TYPES[ext];
  if (!contentType) return false;
  const filePath = path.resolve(distPath, pathname.replace(/^\/+/, ''));
  if (filePath !== distPath && !filePath.startsWith(distPath + path.sep)) return false;
  let stat: fs.Stats;
  try {
    stat = fs.statSync(filePath);
  } catch {
    return false;
  }
  if (!stat.isFile()) return false;
  const stamp = `${filePath}:${stat.mtimeMs}:${stat.size}`;
  let entry = staticGzipCache.get(filePath);
  if (!entry || entry.stamp !== stamp) {
    try {
      const raw = fs.readFileSync(filePath);
      const gzip = raw.length >= 1024 ? zlib.gzipSync(raw, { level: 6 }) : raw;
      const compressed = gzip !== raw && gzip.length < raw.length;
      const cacheControl = overridePath || ext === '.html'
        ? 'no-cache'
        : pathname.startsWith('/assets/')
          ? 'public, max-age=31536000, immutable'
          : 'public, max-age=3600';
      entry = {
        stamp,
        body: compressed ? gzip : raw,
        compressed,
        contentType,
        cacheControl,
        etag: `W/"${stat.size.toString(16)}-${Math.floor(stat.mtimeMs).toString(16)}"`,
      };
      staticGzipCache.delete(filePath);
      staticGzipCache.set(filePath, entry);
      while (staticGzipCache.size > 64) {
        const oldest = staticGzipCache.keys().next().value as string | undefined;
        if (oldest === undefined) break;
        staticGzipCache.delete(oldest);
      }
    } catch {
      return false;
    }
  }
  res.setHeader('Content-Type', entry.contentType);
  res.setHeader('Cache-Control', entry.cacheControl);
  res.setHeader('Vary', 'Accept-Encoding');
  res.setHeader('ETag', entry.etag);
  res.setHeader('X-Content-Type-Options', 'nosniff');
  if (String(req.headers['if-none-match'] || '') === entry.etag) {
    res.status(304).end();
    return true;
  }
  if (entry.compressed) res.setHeader('Content-Encoding', 'gzip');
  res.setHeader('Content-Length', String(entry.body.length));
  res.status(200);
  if (req.method === 'HEAD') res.end();
  else res.end(entry.body);
  return true;
}

async function startServer() {
  const port = Number(process.env['PORT'] || 3000);
  // Refresh the all-category Fortnite-API + Fortnite.GG index in the background
  // when the local cache is missing, stale or an older schema.
  void getCosmeticIndex(false).catch((err) => {
    console.warn('Cosmetic index warmup failed:', err instanceof Error ? err.message : err);
  });
  if (process.env['NODE_ENV'] !== 'production') {
    const vite = await createViteServer({
      server: { middlewareMode: true, hmr: false },
      appType: 'spa',
    });

    // Serve a WebSocket-free Vite client runtime in local offline/preview mode so CSS
    // style injection and module helpers work cleanly without failing WS connections.
    app.get('/@vite/client', (_req, res) => {
      res.type('application/javascript; charset=utf-8').send(`
const sheetsMap = new Map();
if (typeof document !== 'undefined') {
  document.querySelectorAll('style[data-vite-dev-id]').forEach((el) => {
    const id = el.getAttribute('data-vite-dev-id');
    if (id) sheetsMap.set(id, el);
  });
}
export function updateStyle(id, content) {
  if (typeof document === 'undefined') return;
  let style = sheetsMap.get(id);
  if (!style) {
    style = document.createElement('style');
    style.setAttribute('type', 'text/css');
    style.setAttribute('data-vite-dev-id', id);
    style.textContent = content;
    document.head.appendChild(style);
    sheetsMap.set(id, style);
  } else if (style.textContent !== content) {
    style.textContent = content;
  }
}
export function removeStyle(id) {
  const style = sheetsMap.get(id);
  if (style && style.parentNode) {
    style.parentNode.removeChild(style);
  }
  sheetsMap.delete(id);
}
export function createHotContext() {
  return {
    data: {},
    accept() {},
    acceptExports() {},
    dispose() {},
    prune() {},
    invalidate() {},
    on() {},
    off() {},
    send() {},
  };
}
export function injectQuery(url, queryToInject) {
  if (!url || (url[0] !== '.' && url[0] !== '/')) return url;
  const pathname = url.replace(/[?#].*$/, '');
  const { search, hash } = new URL(url, 'http://vite.dev');
  return pathname + '?' + queryToInject + (search ? '&' + search.slice(1) : '') + (hash || '');
}
export class ErrorOverlay extends HTMLElement {}
`);
    });

    app.use(vite.middlewares);
  } else {
    const distPath = path.resolve('dist');
    app.use((req, res, next) => {
      if (serveCompressedStatic(distPath, req, res)) return;
      next();
    });
    app.use(express.static(distPath, {
      index: false,
      setHeaders: (res, filePath) => {
        if (filePath.includes(`${path.sep}assets${path.sep}`)) {
          res.setHeader('Cache-Control', 'public, max-age=31536000, immutable');
        } else if (filePath.endsWith(`${path.sep}index.html`) || filePath.endsWith('.html')) {
          res.setHeader('Cache-Control', 'no-cache');
        } else {
          res.setHeader('Cache-Control', 'public, max-age=3600');
        }
      },
    }));
    app.get(/.*/, (req, res) => {
      if (serveCompressedStatic(distPath, req, res, '/index.html')) return;
      res.setHeader('Cache-Control', 'no-cache');
      res.sendFile(path.join(distPath, 'index.html'));
    });
  }

  // Loopback by default. Preview runs can opt into 0.0.0.0 with HOST=0.0.0.0.
  const listenHost = (process.env['HOST'] || '127.0.0.1').trim() || '127.0.0.1';
  app.listen(port, listenHost, () => {
    console.log(`Project R Discord Portal listening on http://${listenHost}:${port}`);
    void syncVaultAthenaFile().catch(() => {});

    const clientId = (process.env['DISCORD_CLIENT_ID'] || '').trim();
    const botToken = (process.env['DISCORD_BOT_TOKEN'] || '').trim();
    if (botToken) {
      startDiscordBotGateway(botToken);
    }
    if (isSnowflake(clientId) && botToken) {
      const syncStateFile = dataPath('discord_sync_state.json');
      const commandHash = crypto
        .createHash('sha256')
        .update(`${clientId}:${JSON.stringify(DISCORD_SLASH_COMMANDS)}`)
        .digest('hex');

      let alreadySynced: CommandSyncSummary | null = null;
      try {
        if (fs.existsSync(syncStateFile)) {
          const parsed = JSON.parse(fs.readFileSync(syncStateFile, 'utf8')) as {
            hash?: string;
            summary?: CommandSyncSummary;
          };
          if (parsed.hash === commandHash && parsed.summary?.ok) {
            alreadySynced = parsed.summary;
          }
        }
      } catch {
        // Re-sync cleanly if cache file is unreadable
      }

      if (alreadySynced) {
        lastCommandSync = alreadySynced;
        console.log(
          `Discord slash commands (${alreadySynced.count}) already up to date; skipping redundant sync.`,
        );
      } else {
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
              try {
                fs.mkdirSync(path.dirname(syncStateFile), { recursive: true });
                fs.writeFileSync(
                  syncStateFile,
                  JSON.stringify({ hash: commandHash, summary: lastCommandSync }, null, 2),
                  'utf8',
                );
              } catch {
                // Non-fatal cache write error
              }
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
    }
  });
}

startServer();
