// Single backend bridge: the Node/Express portal keeps only UI, static,
// cosmetic-art, and bot-management routes. All vault and player identity
// operations are read from or written to the Rust backend on 127.0.0.1:3551.
// There are no flat-file vault/profile writers on this path.

import type { Request, Response } from 'express';
import {
  getShopPoolOffers,
  getShopSchedule,
  STW_MISSIONS,
  type ItemStyleOverride,
  type LockerItem,
  type PortalVaultState,
} from './vaultStore.ts';
import { DatabaseSync } from 'node:sqlite';
import { IS_MULTIPLAYER, PROJECT_EDITION, dataPath } from './edition.ts';

export function rustApiBase(): string {
  return (process.env['PROJECTR_RUST_API_URL'] || 'http://127.0.0.1:3551').replace(/\/+$/, '');
}

function localAdminTokenFromStore(): string {
  try {
    const db = new DatabaseSync(dataPath('project_r.sqlite'), { readOnly: true });
    try {
      const row = db
        .prepare(
          "SELECT value FROM registry_kv WHERE table_name = 'runtime_meta' AND key = 'admin_token' LIMIT 1",
        )
        .get() as { value?: unknown } | undefined;
      return typeof row?.value === 'string' ? row.value.trim() : '';
    } finally {
      db.close();
    }
  } catch {
    return '';
  }
}

export function rustAdminToken(): string {
  const envToken = (process.env['PROJECTR_ADMIN_API_KEY'] || process.env['PROJECTR_ADMIN_TOKEN'] || '').trim();
  return envToken || localAdminTokenFromStore();
}

export class RustUnavailableError extends Error {
  constructor(message: string) {
    super(message);
    this.name = 'RustUnavailableError';
  }
}

export async function rustFetch(
  path: string,
  init: RequestInit = {},
  timeoutMs = 5000,
): Promise<globalThis.Response> {
  const url = `${rustApiBase()}${path.startsWith('/') ? path : `/${path}`}`;
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  const headers = new Headers(init.headers || {});
  if (!headers.has('Authorization')) {
    const token = rustAdminToken();
    if (token) headers.set('Authorization', `Bearer ${token}`);
  }
  if (init.body !== undefined && !headers.has('Content-Type')) {
    headers.set('Content-Type', 'application/json');
  }
  try {
    return await fetch(url, { ...init, headers, signal: controller.signal });
  } catch (err) {
    const detail = err instanceof Error ? err.message : String(err);
    throw new RustUnavailableError(`Rust backend unreachable at ${rustApiBase()}: ${detail}`);
  } finally {
    clearTimeout(timer);
  }
}

export async function rustJson<T = unknown>(
  path: string,
  init: RequestInit = {},
  timeoutMs = 5000,
): Promise<{ status: number; ok: boolean; data: T }> {
  const resp = await rustFetch(path, init, timeoutMs);
  const text = await resp.text();
  let data: unknown = {};
  try {
    data = text ? JSON.parse(text) : {};
  } catch {
    data = { error: text.slice(0, 400) };
  }
  return { status: resp.status, ok: resp.ok, data: data as T };
}

export function sendRustError(res: Response, status: number, data: unknown): void {
  const message =
    data && typeof data === 'object' && typeof (data as { error?: unknown }).error === 'string'
      ? (data as { error: string }).error
      : `Rust backend returned HTTP ${status}.`;
  res.status(status >= 400 ? status : 502).json({ ok: false, error: message });
}

export function sendRustUnavailable(res: Response, err: unknown): void {
  const message = err instanceof Error ? err.message : String(err);
  res.status(502).json({
    ok: false,
    error: message,
    hint: `Start ProjectR-Backend and set PROJECTR_RUST_API_URL (current: ${rustApiBase()}).`,
  });
}

interface RustItem {
  template_id?: string;
  quantity?: number;
  attributes?: Record<string, unknown>;
}

interface RustProfile {
  profile_id?: string;
  version?: string;
  items?: Record<string, RustItem>;
  stats?: { attributes?: Record<string, unknown> };
  updated?: string;
}

interface RustVault {
  account_id?: string;
  display_name?: string;
  progression_mode?: string;
  vbucks?: number;
  return_tickets?: number;
  battle_pass_level?: number;
  xp?: number;
  solid_gold_peely_level?: number;
  scratched_8ball_percent?: number;
  stw_power_level?: number;
  stw_twine_peaks_unlocked?: boolean;
  item_styles?: Record<
    string,
    {
      active?: Record<string, string>;
      owned?: Record<string, string[]>;
      hidden_channels?: string[];
    }
  >;
  updated_at?: string;
  profiles?: Record<string, RustProfile>;
}

interface RustLauncherRemote {
  pending_action?: string | null;
  build_version?: string;
  playlist_id?: string;
  bot_count?: number;
  session_active?: boolean;
  updated_at?: string;
}

function categoryFor(templateId: string): LockerItem['category'] {
  const prefix = templateId.split(':')[0]?.toLowerCase() || '';
  switch (prefix) {
    case 'athenacharacter':
      return 'Outfit';
    case 'athenabackpack':
      return 'Back Bling';
    case 'athenapickaxe':
      return 'Pickaxe';
    case 'athenaglider':
      return 'Glider';
    case 'athenadance':
      return 'Emote';
    case 'athenaitemwrap':
      return 'Wrap';
    case 'cosmeticshoes':
    case 'athenashoe':
      return 'Kicks';
    case 'vehiclecosmetics':
    case 'vehiclecosmetics_body':
      return 'Vehicle';
    case 'sparksguitar':
    case 'sparkssong':
    case 'athenamusicpack':
      return 'Instrument';
    default:
      return 'Other';
  }
}

function prettyName(templateId: string): string {
  const id = templateId.split(':')[1] || templateId;
  return id.replace(/^(CID|BID|Pickaxe_ID|Glider_ID|EID|Wrap)_/i, '').replace(/_/g, ' ') || id;
}

function num(value: unknown, fallback = 0): number {
  return typeof value === 'number' && Number.isFinite(value) ? value : fallback;
}

function str(value: unknown, fallback = ''): string {
  return typeof value === 'string' ? value : fallback;
}

/** Convert Rust AccountVault (snake_case) into the portal's expected camelCase shape. */
export function adaptRustVault(
  core: RustVault,
  remote: RustLauncherRemote | null = null,
): PortalVaultState {
  const athena = core.profiles?.['athena'] || {};
  const commonCore = core.profiles?.['common_core'] || {};
  const attrs = (athena.stats?.attributes || {}) as Record<string, unknown>;
  const coreAttrs = (commonCore.stats?.attributes || {}) as Record<string, unknown>;
  const updatedAt = str(core.updated_at, new Date().toISOString());
  const buildVersion = str(athena.version, str(remote?.build_version, '44.10')) || '44.10';
  const progressionMode: PortalVaultState['progressionMode'] = IS_MULTIPLAYER
    ? 'progression'
    : String(core.progression_mode || '').toLowerCase() === 'progression'
      ? 'progression'
      : 'unlock_all';

  const grantedItems: LockerItem[] = [];
  for (const [templateId, item] of Object.entries(athena.items || {})) {
    if (!templateId.includes(':')) continue;
    if (/^(CosmeticLocker|Currency|GiftBox):/i.test(templateId)) continue;
    if (item && typeof item === 'object' && (item as { template_id?: string }).template_id === templateId && grantedItems.some((g) => g.templateId === templateId)) {
      continue;
    }
    grantedItems.push({
      templateId,
      name: prettyName(templateId),
      category: categoryFor(templateId),
      rarity: 'Epic',
      seasonAdded: buildVersion,
      grantedAt: updatedAt,
    });
  }

  const equipped = {
    character: str(attrs['favorite_character']),
    backpack: str(attrs['favorite_backpack']),
    pickaxe: str(attrs['favorite_pickaxe']),
    glider: str(attrs['favorite_glider']),
    emote: Array.isArray(attrs['favorite_dance']) ? str((attrs['favorite_dance'] as unknown[])[0]) : str(attrs['favorite_emote']),
    wrap: Array.isArray(attrs['favorite_itemwraps']) ? str((attrs['favorite_itemwraps'] as unknown[])[0]) : str(attrs['favorite_wrap']),
    shoes: str(attrs['favorite_shoes']),
    vehicle: str(attrs['favorite_vehicle']),
  };

  const itemStyles: Record<string, ItemStyleOverride> = {};
  for (const [key, entry] of Object.entries(core.item_styles || {})) {
    if (!entry || typeof entry !== 'object') continue;
    itemStyles[key.toLowerCase()] = {
      active: entry.active && typeof entry.active === 'object' ? entry.active : {},
      owned: entry.owned && typeof entry.owned === 'object' ? entry.owned : {},
      hiddenChannels: Array.isArray(entry.hidden_channels) ? entry.hidden_channels : [],
    };
  }

  const adapter: PortalVaultState = {
    accountId: str(core.account_id, 'ProjectR_OfflineUser'),
    displayName: str(core.display_name, 'ProjectRUser'),
    buildVersion,
    progressionMode,
    vbucks: num(core.vbucks),
    returnTickets: num(core.return_tickets),
    battlePassLevel: num(core.battle_pass_level, 1),
    xp: num(core.xp),
    solidGoldPeelyPercent: num(core.solid_gold_peely_level),
    scratched8BallPercent: num(core.scratched_8ball_percent),
    stwPowerLevel: num(core.stw_power_level, 1),
    stwTwinePeaksUnlocked: Boolean(core.stw_twine_peaks_unlocked),
    targetDevice: str(coreAttrs['target_device'], 'windows_desktop'),
    lanHostIp: str(coreAttrs['lan_host_ip'], '127.0.0.1'),
    playlistId: str(remote?.playlist_id, 'Playlist_DefaultSolo'),
    botCount: num(remote?.bot_count, 99),
    launcherPendingAction: remote?.pending_action ?? null,
    sessionActive: Boolean(remote?.session_active),
    lastModifiedBy: 'Rust Backend',
    updatedAt,
    stats: {
      wins: num(attrs['wins'], num(coreAttrs['wins'], 0)),
      eliminations: num(attrs['eliminations'], num(coreAttrs['eliminations'], 0)),
      matchesPlayed: num(attrs['matches_played'], num(coreAttrs['matches_played'], 0)),
      stwMissionsCompleted: num(attrs['stw_missions_completed'], 0),
      creativeMinutes: num(attrs['creative_minutes'], 0),
    },
    equipped,
    grantedItems,
    itemStyles,
    shopRotationId: 'rust_storefront',
    shopRotatedAt: updatedAt,
    shopMode: 'auto',
    shopSlotKey: '',
    shopCustomName: null,
    shopManualCounter: 0,
    shopOffers: [],
  };
  try {
    const schedule = getShopSchedule(adapter);
    adapter.shopSlotKey = schedule.slotKey;
  } catch {
    // Schedule is cosmetic metadata only.
  }
  return adapter;
}

export async function fetchRustVaultState(): Promise<PortalVaultState> {
  const [vaultRes, remoteRes] = await Promise.all([
    rustJson<RustVault>('/api/projectr/admin/vault'),
    rustJson<RustLauncherRemote>('/api/projectr/launcher/remote').catch(() => null),
  ]);
  if (!vaultRes.ok) {
    throw new RustUnavailableError(
      `Rust vault request failed (HTTP ${vaultRes.status}): ${JSON.stringify(vaultRes.data).slice(0, 300)}`,
    );
  }
  return adaptRustVault(vaultRes.data, remoteRes?.ok ? remoteRes.data : null);
}

export async function vaultEnvelope(): Promise<Record<string, unknown>> {
  const vault = await fetchRustVaultState();
  return {
    vault,
    edition: PROJECT_EDITION,
    isMultiplayer: IS_MULTIPLAYER,
    stwMissions: STW_MISSIONS,
    gatewayStatus: null,
    cacheStats: null,
    shopSchedule: getShopSchedule(vault),
    shopPool: getShopPoolOffers(),
    backend: 'rust',
    rustApi: rustApiBase(),
  };
}

export function requestToken(req: Request): string | undefined {
  const auth = req.headers.authorization;
  if (typeof auth === 'string' && auth.toLowerCase().startsWith('bearer ')) {
    return auth.slice(7).trim() || undefined;
  }
  const cookie = req.cookies?.['projectr_discord_token'];
  return typeof cookie === 'string' && cookie.trim() ? cookie.trim() : undefined;
}
