import fs from 'node:fs';
import path from 'node:path';
import sharp, { type OverlayOptions } from 'sharp';
import { athenaExportPath, cosmeticsCacheDir } from './edition.ts';
import { getVault, type LockerItem } from './vaultStore.ts';

export type LockerSource = 'account' | 'fortnite_gg' | 'athena_json';
export type LockerTheme = 'ak47' | 'fortnite_gg';
export type LockerCategoryFilter =
  | 'all'
  | 'exclusives'
  | 'outfits'
  | 'back_blings'
  | 'pickaxes'
  | 'gliders'
  | 'emotes'
  | 'wraps'
  | 'kicks'
  | 'vehicles'
  | 'jam_tracks'
  | 'instruments'
  | 'extras';
export type LockerSortMode = 'rarity' | 'price' | 'season' | 'alphabetical';

export interface CosmeticVariantOption {
  tag: string;
  name: string;
  image: string | null;
}

export interface CosmeticVariantChannel {
  channel: string;
  options: CosmeticVariantOption[];
}

export interface ItemStyleOverride {
  active?: Record<string, string>;
  owned?: Record<string, string[]>;
  hiddenChannels?: string[];
}

export interface ResolvedStyleOption {
  tag: string;
  name: string;
  image: string | null;
  owned: boolean;
  active: boolean;
}

export interface ResolvedStyleChannel {
  channel: string;
  hidden: boolean;
  options: ResolvedStyleOption[];
}

export interface CosmeticMetadata {
  id: string;
  templateId: string;
  name: string;
  backendType: string;
  category: CanonicalCategory;
  rarity: string;
  series: string | null;
  iconUrl: string | null;
  fallbackIconUrl: string | null;
  seasonNum: number;
  introductionText: string;
  priceVbucks: number;
  styleCount: number;
  variants: CosmeticVariantChannel[];
  exclusive: boolean;
  ogReason: string | null;
  isReleased: boolean;
  /** Fortnite.GG numeric item ID, when the item exists in their public items map. */
  ggId?: string | null;
  /** Fortnite.GG CDN icon URL, used as a fallback sprite source. */
  ggIconUrl?: string | null;
}

export type CanonicalCategory =
  | 'Exclusives'
  | 'Outfits'
  | 'Back Blings'
  | 'Pickaxes'
  | 'Gliders'
  | 'Emotes'
  | 'Wraps'
  | 'Kicks'
  | 'Vehicles'
  | 'Jam Tracks'
  | 'Instruments'
  | 'Extras';

export interface ResolvedLockerEntry {
  meta: CosmeticMetadata;
  unlockedStyles: number;
  isExclusiveHighlight: boolean;
  hasPurpleSkull?: boolean;
  hasPinkGhoul?: boolean;
}

export interface LockerRenderRequest {
  source: LockerSource;
  target?: string;
  athenaJson?: unknown;
  theme?: LockerTheme;
  category?: LockerCategoryFilter;
  sort?: LockerSortMode;
  exclusivesOnly?: boolean;
  displayNameOverride?: string;
  footerText?: string;
}

export interface LockerSummary {
  displayName: string;
  sourceLabel: string;
  accountLevel: number;
  battleStars: number;
  totalItems: number;
  displayedItems: number;
  unreleasedExcluded: number;
  totalValueVbucks: number;
  counts: {
    outfits: number;
    backBlings: number;
    pickaxes: number;
    gliders: number;
    emotes: number;
    wraps: number;
    kicks: number;
    vehicles: number;
    jamTracks: number;
    instruments: number;
    extras: number;
    exclusives: number;
  };
  width: number;
  height: number;
  bytes: number;
  mimeType: 'image/png' | 'image/webp';
  filename: string;
  elapsedMs: number;
  cacheHits: number;
  cacheMisses: number;
  warnings: string[];
}

export interface LockerRenderResult {
  buffer: Buffer;
  summary: LockerSummary;
}

const CACHE_DIR = cosmeticsCacheDir();
const ICONS_DIR = path.join(CACHE_DIR, 'icons');
const META_CACHE_FILE = path.join(CACHE_DIR, 'metadata_index.json');
const ATHENA_EXPORT_FILE = athenaExportPath();
const MAX_DISCORD_BYTES = 7.8 * 1024 * 1024;
const INDEX_MAX_AGE_MS = 24 * 60 * 60 * 1000;

const EXCLUSIVE_RULES: Array<{ match: RegExp; reason: string }> = [
  { match: /^cid_028_.*renegade|^character_.*renegade.*raider|renegade raider/i, reason: 'OG S1' },
  { match: /^cid_017_athena_commando_m$|aerial assault trooper/i, reason: 'OG S1' },
  { match: /pickaxe_lockjaw|raider'?s revenge/i, reason: 'OG S1' },
  { match: /glider_id_001_shark|mako/i, reason: 'OG S1' },
  { match: /^cid_035_.*medieval|black knight/i, reason: 'OG S2' },
  { match: /^bid_004_blackknight|black shield/i, reason: 'OG S2' },
  { match: /^cid_029_.*halloween|ghoul trooper/i, reason: 'OG S1' },
  { match: /^cid_030_.*halloween|skull trooper/i, reason: 'OG S1' },
  { match: /galaxy|cid_175_.*celestial/i, reason: 'EXCLUSIVE' },
  { match: /ikonik|cid_313_.*kpop/i, reason: 'EXCLUSIVE' },
  { match: /wonder|cid_434_.*stealth/i, reason: 'EXCLUSIVE' },
  { match: /honor guard|cid_342_.*streetracer/i, reason: 'EXCLUSIVE' },
  { match: /wildcat|cid_909_.*cat/i, reason: 'EXCLUSIVE' },
  { match: /double helix|cid_231_.*white/i, reason: 'EXCLUSIVE' },
  { match: /eon|cid_201_.*vertex/i, reason: 'EXCLUSIVE' },
  { match: /stealth reflex|cid_386_/i, reason: 'EXCLUSIVE' },
  { match: /royale bomber|cid_138_/i, reason: 'EXCLUSIVE' },
  { match: /psycho bandit|cid_479_.*borderlands/i, reason: 'RARE' },
  { match: /travis scott|cid_703_.*cyclone/i, reason: 'ICON OG' },
  { match: /minty|pickaxe_id_311_/i, reason: 'EXCLUSIVE' },
  { match: /glow|cid_516_.*fates/i, reason: 'EXCLUSIVE' },
  { match: /neo versa|cid_441_/i, reason: 'EXCLUSIVE' },
  { match: /dark vertex|cid_405_/i, reason: 'EXCLUSIVE' },
  { match: /midas.*gold|cid_690_.*midas_gold|bananaagent_gold/i, reason: 'GOLDEN' },
  { match: /floss|eid_floss/i, reason: 'OG S2' },
  { match: /take the l|eid_takethel/i, reason: 'OG S3' },
];

const RARITY_DEFAULT_PRICE: Record<string, number> = {
  legendary: 2000,
  epic: 1500,
  rare: 1200,
  uncommon: 800,
  common: 500,
  icon: 1500,
  marvel: 1500,
  dc: 1500,
  gaminglegends: 1500,
  starwars: 1500,
  dark: 1500,
  slurp: 1500,
  shadow: 1500,
  frozen: 1500,
  lava: 1500,
};

interface PaletteEntry {
  bgInner: string;
  bgOuter: string;
  bar: string;
  label: string;
  rank: number;
}

const RARITY_PALETTE: Record<string, PaletteEntry> = {
  exclusive: { bgInner: '#8a6b16', bgOuter: '#271e07', bar: '#f5c542', label: 'Exclusive', rank: 0 },
  unreleased: { bgInner: '#0e7490', bgOuter: '#0a212a', bar: '#22d3ee', label: 'Unreleased', rank: 1 },
  icon: { bgInner: '#1b89a8', bgOuter: '#0c2c38', bar: '#36d6f4', label: 'Icon', rank: 2 },
  marvel: { bgInner: '#9e1f27', bgOuter: '#350a0d', bar: '#ef3b45', label: 'Marvel', rank: 3 },
  dc: { bgInner: '#345594', bgOuter: '#111d36', bar: '#5b8ef0', label: 'DC', rank: 4 },
  gaminglegends: { bgInner: '#4e3f9e', bgOuter: '#1c1540', bar: '#8e7dff', label: 'Gaming', rank: 5 },
  starwars: { bgInner: '#1e429f', bgOuter: '#0b183d', bar: '#60a5fa', label: 'Star Wars', rank: 6 },
  dark: { bgInner: '#78269c', bgOuter: '#270b35', bar: '#d946ef', label: 'Dark', rank: 7 },
  slurp: { bgInner: '#0e7fa0', bgOuter: '#082c39', bar: '#2ee5f7', label: 'Slurp', rank: 8 },
  shadow: { bgInner: '#475569', bgOuter: '#141923', bar: '#94a3b8', label: 'Shadow', rank: 9 },
  frozen: { bgInner: '#2e86b8', bgOuter: '#0f2d40', bar: '#7dd3fc', label: 'Frozen', rank: 10 },
  lava: { bgInner: '#b54a18', bgOuter: '#3b1506', bar: '#fb923c', label: 'Lava', rank: 11 },
  legendary: { bgInner: '#c76c21', bgOuter: '#422006', bar: '#f59e0b', label: 'Legendary', rank: 20 },
  epic: { bgInner: '#7e30b8', bgOuter: '#280d40', bar: '#c084fc', label: 'Epic', rank: 21 },
  rare: { bgInner: '#1c78c2', bgOuter: '#082742', bar: '#38bdf8', label: 'Rare', rank: 22 },
  uncommon: { bgInner: '#3e8e2c', bgOuter: '#132e0d', bar: '#6ee755', label: 'Uncommon', rank: 23 },
  common: { bgInner: '#64748b', bgOuter: '#1e293b', bar: '#94a3b8', label: 'Common', rank: 24 },
};

function normalizeRarityKey(rarity?: string | null, series?: string | null): string {
  const s = (series || '').toLowerCase().replace(/[^a-z]/g, '');
  if (s.includes('icon')) return 'icon';
  if (s.includes('marvel')) return 'marvel';
  if (s.includes('dc')) return 'dc';
  if (s.includes('gaming')) return 'gaminglegends';
  if (s.includes('starwars')) return 'starwars';
  if (s.includes('dark')) return 'dark';
  if (s.includes('slurp')) return 'slurp';
  if (s.includes('shadow')) return 'shadow';
  if (s.includes('frozen')) return 'frozen';
  if (s.includes('lava')) return 'lava';

  const r = (rarity || 'common').toLowerCase().replace(/[^a-z]/g, '');
  if (r in RARITY_PALETTE) return r;
  if (r.includes('mythic')) return 'exclusive';
  return 'common';
}

function backendTypeToCategory(backendType: string, templateId = ''): CanonicalCategory {
  const bt = backendType.toLowerCase();
  const tid = templateId.toLowerCase();
  if (bt === 'athenacharacter' || tid.startsWith('athenacharacter:')) return 'Outfits';
  if (
    bt === 'athenabackpack' ||
    bt === 'athenapet' ||
    bt === 'athenapetcarrier' ||
    tid.startsWith('athenabackpack:') ||
    tid.startsWith('athenapet:') ||
    tid.startsWith('athenapetcarrier:')
  ) {
    return 'Back Blings';
  }
  if (bt === 'athenapickaxe' || tid.startsWith('athenapickaxe:')) return 'Pickaxes';
  if (bt === 'athenaglider' || tid.startsWith('athenaglider:')) return 'Gliders';
  if (bt === 'athenadance' || tid.startsWith('athenadance:')) return 'Emotes';
  if (bt === 'athenaitemwrap' || tid.startsWith('athenaitemwrap:')) return 'Wraps';
  if (bt.includes('shoe') || tid.startsWith('cosmeticshoes:')) return 'Kicks';
  if (bt.includes('vehicle') || tid.startsWith('vehiclecosmetics')) return 'Vehicles';
  if (bt === 'sparkssong' || bt.includes('track') || tid.startsWith('sparkssong:')) return 'Jam Tracks';
  if (bt.startsWith('sparks') || tid.startsWith('sparks')) return 'Instruments';
  return 'Extras';
}

function inferPriceVbucks(
  category: CanonicalCategory,
  rarityKey: string,
  exclusive: boolean,
): number {
  if (exclusive) {
    if (category === 'Outfits') return 1500;
    if (category === 'Pickaxes') return 1200;
    if (category === 'Gliders') return 800;
    if (category === 'Emotes') return 500;
    return 1000;
  }
  const base = RARITY_DEFAULT_PRICE[rarityKey] ?? 800;
  if (category === 'Outfits') return base;
  if (category === 'Pickaxes') return Math.min(1500, Math.round(base * 0.65 / 100) * 100 || 500);
  if (category === 'Gliders') return Math.min(1500, Math.round(base * 0.6 / 100) * 100 || 500);
  if (category === 'Back Blings') return Math.min(800, Math.round(base * 0.35 / 100) * 100 || 400);
  if (category === 'Emotes') return Math.min(800, rarityKey === 'rare' || rarityKey === 'icon' ? 500 : 200);
  if (category === 'Wraps') return rarityKey === 'epic' ? 700 : rarityKey === 'rare' ? 500 : 300;
  if (category === 'Kicks') return 1000;
  if (category === 'Vehicles') return 1500;
  if (category === 'Jam Tracks') return 500;
  if (category === 'Instruments') return 1200;
  return 500;
}

function detectExclusive(id: string, name: string): { exclusive: boolean; reason: string | null } {
  const hay = `${id} ${name}`;
  for (const rule of EXCLUSIVE_RULES) {
    if (rule.match.test(hay)) return { exclusive: true, reason: rule.reason };
  }
  return { exclusive: false, reason: null };
}

function escapeXml(raw: string): string {
  return raw
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');
}

function safeIconFilename(id: string): string {
  return id.toLowerCase().replace(/[^a-z0-9_-]/g, '_').slice(0, 90) + '.png';
}

function truncateText(text: string, maxChars: number): string {
  const clean = text.trim();
  if (clean.length <= maxChars) return clean;
  return clean.slice(0, Math.max(3, maxChars - 1)).trimEnd() + '…';
}

// ---------------------------------------------------------------------------
// 1. Metadata Index & Local Cache (./cache/cosmetics/)
// ---------------------------------------------------------------------------

interface CompactMetaIndex {
  schemaVersion?: number;
  fetchedAt: string;
  itemsById: Record<string, CosmeticMetadata>;
  itemsByName: Record<string, string>;
  providers?: {
    fortniteApiCategories?: string[];
    fortniteGgItems?: number;
    fortniteGgBundles?: number;
    fortniteGgMapped?: number;
  };
}

/** Browser-like headers required by Fortnite.GG's public JSON endpoints. */
const FORTNITE_GG_HEADERS: Record<string, string> = {
  'User-Agent':
    'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36',
  Accept: 'application/json',
  Referer: 'https://fortnite.gg/',
};

export function fortniteGgIconUrl(ggId: string | number, variant: 'icon' | 'smallicon' | 'featured' = 'icon'): string {
  const clean = String(ggId).replace(/[^0-9]/g, '');
  return clean ? `https://fortnite.gg/img/items/${clean}/${variant}.png` : '';
}

let metaIndexMem: CompactMetaIndex | null = null;
let metaLoadPromise: Promise<CompactMetaIndex> | null = null;

function ensureCacheDirs() {
  fs.mkdirSync(ICONS_DIR, { recursive: true });
}

interface FortniteApiItem {
  id?: string;
  name?: string | null;
  title?: string | null;
  artist?: string | null;
  album?: string | null;
  devName?: string | null;
  albumArt?: string | null;
  cosmeticId?: string | null;
  description?: string | null;
  type?: { value?: string; backendValue?: string; displayValue?: string };
  rarity?: { value?: string; backendValue?: string };
  series?: { value?: string; backendValue?: string };
  images?: {
    smallIcon?: string;
    icon?: string;
    featured?: string;
    small?: string;
    large?: string;
    wide?: string;
  };
  introduction?: { chapter?: string; season?: string; text?: string; backendValue?: number };
  added?: string;
  variants?: Array<{
    channel?: string;
    type?: string;
    options?: Array<{ tag?: string; name?: string; image?: string | null }>;
  }> | null;
}

/**
 * Public Fortnite databases do not expose a single "released" flag. We combine
 * the reliable signals: valid name/description, a real sprite, no dev/NPC/TBD
 * markers, no future "added" timestamp, and either an introduction block or a
 * dated entry with artwork. Leaked/unreleased placeholders are excluded.
 */
export function isCosmeticReleased(raw: FortniteApiItem, nowMs = Date.now()): boolean {
  const isTrack = Boolean(raw.title && (raw.artist || raw.albumArt)) || /^sid_/i.test(raw.id || '');
  const name = String(raw.name || raw.title || raw.devName || '').trim().toLowerCase();
  const desc = String(raw.description || '').trim().toLowerCase();
  const id = (raw.id || '').trim().toLowerCase();
  if (!name || ['tbd', 'null', 'none', 'npc', 'unnamed'].includes(name)) return false;
  if (['tbd', 'placeholder', 'test', 'unreleased', 'do not ship'].includes(desc)) return false;
  if (/\b(unreleased|placeholder|do not ship|debug|coming soon)\b/i.test(`${isTrack ? '' : name} ${desc}`)) return false;
  // Fortnite-API gives every Jam Track a `sid_placeholder_NN` ID while the
  // title, artist and album art are real. Keep those playable tracks.
  if (!isTrack && (/^(npc_|test_|dev_|debug_)/i.test(id) || /(_npc|_tbd|_placeholder|_test|_dev)$/i.test(id))) return false;
  if (/\bnpc\b/i.test(name)) return false;
  const images = raw.images || {};
  const hasArtwork = Boolean(
    images.icon || images.smallIcon || images.featured || images.small || images.large || images.wide || raw.albumArt,
  );
  if (!hasArtwork) return false;
  if (isTrack) return Boolean(name && (raw.albumArt || images.small || images.large));
  if (raw.added) {
    const addedMs = Date.parse(raw.added);
    if (Number.isFinite(addedMs) && addedMs > nowMs + 24 * 60 * 60 * 1000) return false;
  }
  const hasIntro = Boolean(raw.introduction && raw.introduction.text && String(raw.introduction.text).trim());
  if (hasIntro) {
    const intro = String(raw.introduction?.text || '').toLowerCase();
    if (/\b(unreleased|coming soon|tbd)\b/.test(intro)) return false;
    return true;
  }
  // Released shop-only items sometimes lack an introduction block. Keep them
  // only when the database has a real added date and usable artwork.
  return Boolean(raw.added && Number.isFinite(Date.parse(raw.added)));
}

async function fetchJsonWithTimeout<T>(
  url: string,
  headers: Record<string, string>,
  timeoutMs: number,
): Promise<T | null> {
  try {
    const resp = await fetch(url, { headers, signal: AbortSignal.timeout(timeoutMs) });
    if (!resp.ok) {
      console.warn(`[cosmetics] ${url} returned HTTP ${resp.status}`);
      return null;
    }
    return (await resp.json()) as T;
  } catch (err) {
    console.warn(`[cosmetics] ${url} failed: ${err instanceof Error ? err.message : String(err)}`);
    return null;
  }
}

export async function getCosmeticIndex(forceRefresh = false): Promise<CompactMetaIndex> {
  ensureCacheDirs();
  if (!forceRefresh && metaIndexMem) return metaIndexMem;

  if (!forceRefresh && fs.existsSync(META_CACHE_FILE)) {
    try {
      const stat = fs.statSync(META_CACHE_FILE);
      const parsed = JSON.parse(fs.readFileSync(META_CACHE_FILE, 'utf8')) as CompactMetaIndex;
      const sample = parsed?.itemsById ? Object.values(parsed.itemsById)[0] : undefined;
      if (
        parsed?.schemaVersion === 4 &&
        parsed?.itemsById &&
        Object.keys(parsed.itemsById).length > 100 &&
        typeof sample?.isReleased === 'boolean' && Array.isArray(sample?.variants)
      ) {
        metaIndexMem = parsed;
        if (Date.now() - stat.mtimeMs < INDEX_MAX_AGE_MS) {
          return parsed;
        }
      }
    } catch {
      // Rebuild below
    }
  }

  if (metaLoadPromise && !forceRefresh) return metaLoadPromise;

  metaLoadPromise = (async () => {
    const itemsById: Record<string, CosmeticMetadata> = {};
    const itemsByName: Record<string, string> = {};
    const nowMs = Date.now();

    const [cosmeticsJson, ggItemsJson, ggBundlesJson] = await Promise.all([
      fetchJsonWithTimeout<{ data?: Record<string, FortniteApiItem[] | { data?: FortniteApiItem[] }> | FortniteApiItem[] }>(
        'https://fortnite-api.com/v2/cosmetics?language=en',
        { 'User-Agent': 'ProjectR-LockerChecker/1.0' },
        30000,
      ),
      fetchJsonWithTimeout<Record<string, unknown> | Array<Record<string, unknown>>>(
        'https://fortnite.gg/api/items.json',
        FORTNITE_GG_HEADERS,
        20000,
      ),
      fetchJsonWithTimeout<Record<string, unknown> | Array<Record<string, unknown>>>(
        'https://fortnite.gg/api/bundles.json',
        FORTNITE_GG_HEADERS,
        20000,
      ),
    ]);

    // Fortnite-API full dataset: br, tracks, instruments, cars, lego,
    // legoKits and beans. Fall back to the BR feed if the full feed is down.
    const categories: Record<string, FortniteApiItem[]> = {};
    const rawData = cosmeticsJson?.data;
    if (rawData && typeof rawData === 'object' && !Array.isArray(rawData)) {
      for (const [key, value] of Object.entries(rawData)) {
        if (Array.isArray(value)) categories[key] = value as FortniteApiItem[];
        else if (value && typeof value === 'object' && Array.isArray((value as { data?: FortniteApiItem[] }).data)) {
          categories[key] = (value as { data: FortniteApiItem[] }).data;
        }
      }
    } else if (Array.isArray(rawData)) {
      categories.br = rawData;
    }
    if (!Array.isArray(categories.br) || categories.br.length === 0) {
      const brFallback = await fetchJsonWithTimeout<{ data?: FortniteApiItem[] }>(
        'https://fortnite-api.com/v2/cosmetics/br?language=en',
        { 'User-Agent': 'ProjectR-LockerChecker/1.0' },
        20000,
      );
      if (brFallback?.data) categories.br = brFallback.data;
    }

    // Fortnite.GG public item map: `{ "ItemId": "12345" }`. Use it for GG CDN
    // sprite fallbacks and for the GG deep-link ID.
    const ggMap = new Map<string, string>();
    const recordGg = (rawKey: string, rawValue: unknown) => {
      if (!rawKey) return;
      let value: unknown = rawValue;
      if (value && typeof value === 'object') {
        const obj = value as Record<string, unknown>;
        value = obj['ggId'] ?? obj['gg_id'] ?? obj['id'] ?? obj['itemId'];
      }
      const ggId = typeof value === 'number' ? String(value) : typeof value === 'string' ? value.trim() : '';
      if (/^\d{2,12}$/.test(ggId)) ggMap.set(rawKey.trim().toLowerCase(), ggId);
    };
    if (Array.isArray(ggItemsJson)) {
      for (const row of ggItemsJson) {
        if (!row || typeof row !== 'object') continue;
        const itemKey = String(row['itemId'] || row['key'] || row['name'] || row['id'] || '');
        recordGg(itemKey, row['ggId'] ?? row['gg_id'] ?? row['value'] ?? row['id']);
      }
    } else if (ggItemsJson && typeof ggItemsJson === 'object') {
      for (const [key, value] of Object.entries(ggItemsJson)) recordGg(key, value);
    }
    const ggBundleCount =
      ggBundlesJson && typeof ggBundlesJson === 'object' && !Array.isArray(ggBundlesJson)
        ? Object.keys(ggBundlesJson).length
        : Array.isArray(ggBundlesJson)
          ? ggBundlesJson.length
          : 0;

    // LEGO and Fall Guys (bean) entries are alternate styles of a BR outfit:
    // every entry carries `cosmeticId` matching the outfit ID. Merge them as
    // variant channels so outfit styles expose their real artwork.
    const legoByCosmetic = new Map<string, FortniteApiItem[]>();
    const beansByCosmetic = new Map<string, FortniteApiItem[]>();
    const groupByCosmetic = (map: Map<string, FortniteApiItem[]>, raw: FortniteApiItem) => {
      const cid = String(raw.cosmeticId || '').trim().toLowerCase();
      if (!cid || !raw.id) return;
      const list = map.get(cid) || [];
      list.push(raw);
      map.set(cid, list);
    };
    for (const raw of categories.lego || []) groupByCosmetic(legoByCosmetic, raw);
    for (const raw of categories.beans || []) groupByCosmetic(beansByCosmetic, raw);

    const categoryOrder = ['br', 'tracks', 'instruments', 'cars', 'legoKits'];
    const extraKeys = Object.keys(categories).filter((k) => !categoryOrder.includes(k) && k !== 'lego' && k !== 'beans');

    for (const catKey of [...categoryOrder, ...extraKeys]) {
      for (const raw of categories[catKey] || []) {
        const displayName = String(raw.name || raw.title || raw.devName || '').trim();
        if (!raw.id || !displayName) continue;
        const lowerId = raw.id.toLowerCase();
        if (itemsById[lowerId]) continue;

        let backendType = raw.type?.backendValue || '';
        let category: CanonicalCategory;
        if (catKey === 'tracks') {
          backendType = 'SparksSong';
          category = 'Jam Tracks';
        } else if (catKey === 'instruments') {
          backendType = backendType || 'SparksInstrument';
          category = 'Instruments';
        } else if (catKey === 'cars') {
          backendType = backendType || 'VehicleCosmetics_Body';
          category = 'Vehicles';
        } else if (catKey === 'legoKits') {
          backendType = backendType || 'JunoBuildingProp';
          category = 'Extras';
        } else {
          backendType = backendType || 'AthenaCharacter';
          category = backendTypeToCategory(backendType, `${backendType}:${raw.id}`);
        }

        const rarityKey = normalizeRarityKey(raw.rarity?.value, raw.series?.value);
        const excl = detectExclusive(raw.id, displayName);
        const seasonNum =
          typeof raw.introduction?.backendValue === 'number'
            ? raw.introduction.backendValue
            : Number.parseInt(raw.introduction?.season || '1', 10) || 1;

        const variants: CosmeticVariantChannel[] = [];
        const mergeChannel = (channelRaw: string, opts: Array<{ tag?: string; name?: string; image?: string | null }>) => {
          const channel = String(channelRaw || '').trim().slice(0, 64);
          if (!channel) return;
          let target = variants.find((v) => v.channel.toLowerCase() === channel.toLowerCase());
          if (!target) {
            target = { channel, options: [] };
            variants.push(target);
          }
          const seenTags = new Set(target.options.map((o) => o.tag.toLowerCase()));
          for (const opt of opts) {
            const tag = String(opt?.tag || '').trim().slice(0, 64);
            if (!tag || seenTags.has(tag.toLowerCase())) continue;
            seenTags.add(tag.toLowerCase());
            target.options.push({
              tag,
              name: String(opt?.name || tag).trim().slice(0, 80) || tag,
              image: typeof opt?.image === 'string' && /^https:\/\//.test(opt.image) ? opt.image : null,
            });
          }
        };
        for (const rawChannel of raw.variants || []) {
          mergeChannel(String(rawChannel?.channel || ''), rawChannel?.options || []);
        }
        // Only keep channels that ended up with at least one option.
        for (let i = variants.length - 1; i >= 0; i -= 1) {
          if (variants[i].options.length === 0) variants.splice(i, 1);
        }

        if (catKey === 'br') {
          const legoEntries = legoByCosmetic.get(lowerId) || [];
          if (legoEntries.length > 0) {
            mergeChannel(
              'LEGO',
              legoEntries.map((entry, index) => ({
                tag: entry.id,
                name: legoEntries.length > 1 ? `LEGO Style ${index + 1}` : 'LEGO Style',
                image: entry.images?.large || entry.images?.small || entry.images?.wide || null,
              })),
            );
          }
          const beanEntries = beansByCosmetic.get(lowerId) || [];
          if (beanEntries.length > 0) {
            mergeChannel(
              'FallGuys',
              beanEntries.map((entry, index) => ({
                tag: entry.id,
                name: beanEntries.length > 1 ? `Fall Guys Style ${index + 1}` : 'Fall Guys Style',
                image: entry.images?.large || entry.images?.small || null,
              })),
            );
          }
        }

        const totalOptions = variants.reduce((acc, v) => acc + v.options.length, 0);
        const styleCount = totalOptions > 1 ? Math.min(64, totalOptions) : 0;
        const images = raw.images || {};
        const apiPrimary = images.smallIcon || images.icon || images.featured || images.small || images.large || images.wide || raw.albumArt || null;
        const apiSecondary =
          catKey === 'br'
            ? `https://fortnite-api.com/images/cosmetics/br/${lowerId}/icon.png`
            : images.large || images.wide || images.small || raw.albumArt || null;
        const ggId = ggMap.get(raw.id.toLowerCase()) || ggMap.get(lowerId) || null;
        const ggIconUrl = ggId ? fortniteGgIconUrl(ggId, 'icon') : null;
        const iconUrl = apiPrimary || ggIconUrl || null;
        const fallbackIconUrl =
          catKey === 'br'
            ? ggIconUrl || apiSecondary
            : ggIconUrl && ggIconUrl !== iconUrl
              ? ggIconUrl
              : apiSecondary && apiSecondary !== iconUrl
                ? apiSecondary
                : null;

        const released = isCosmeticReleased(raw, nowMs);
        itemsById[lowerId] = {
          id: raw.id,
          templateId: `${backendType}:${raw.id}`,
          name: displayName,
          backendType,
          category,
          rarity: rarityKey,
          series: raw.series?.value || null,
          iconUrl,
          fallbackIconUrl,
          ggId,
          ggIconUrl,
          seasonNum,
          introductionText:
            raw.introduction?.text ||
            (catKey === 'tracks'
              ? `${raw.artist || 'Epic Games'} • ${raw.album || 'Fortnite'}`
              : `Season ${seasonNum}`),
          priceVbucks: inferPriceVbucks(category, rarityKey, excl.exclusive),
          styleCount,
          variants,
          exclusive: excl.exclusive,
          ogReason: excl.reason,
          isReleased: released,
        };
        const normName = displayName.toLowerCase().trim();
        if (!(normName in itemsByName)) {
          itemsByName[normName] = lowerId;
        }
      }
    }

    let ggMapped = 0;
    for (const meta of Object.values(itemsById)) {
      if (meta.ggId) ggMapped += 1;
    }

    const index: CompactMetaIndex = {
      schemaVersion: 4,
      fetchedAt: new Date().toISOString(),
      itemsById,
      itemsByName,
      providers: {
        fortniteApiCategories: Object.keys(categories),
        fortniteGgItems: ggMap.size,
        fortniteGgBundles: ggBundleCount,
        fortniteGgMapped: ggMapped,
      },
    };

    if (Object.keys(itemsById).length > 100) {
      try {
        fs.writeFileSync(META_CACHE_FILE, JSON.stringify(index), 'utf8');
      } catch {
        // Keep in memory
      }
      metaIndexMem = index;
      return index;
    }

    return metaIndexMem || index;
  })().finally(() => {
    metaLoadPromise = null;
  });

  return metaLoadPromise;
}

export function getCosmeticCacheStats(): {
  metadataCached: boolean;
  metadataCount: number;
  releasedCount: number;
  unreleasedExcluded: number;
  iconFilesCached: number;
  fetchedAt: string | null;
} {
  ensureCacheDirs();
  let iconFilesCached = 0;
  try {
    iconFilesCached = fs.readdirSync(ICONS_DIR).filter((f) => f.endsWith('.png')).length;
  } catch {
    iconFilesCached = 0;
  }
  const summarizeIndex = (idx: CompactMetaIndex) => {
    const vals = Object.values(idx.itemsById || {});
    let releasedCount = 0;
    let unreleasedExcluded = 0;
    for (const m of vals) {
      if (m.isReleased) releasedCount += 1;
      else unreleasedExcluded += 1;
    }
    return {
      metadataCached: vals.length > 0,
      metadataCount: vals.length,
      releasedCount,
      unreleasedExcluded,
      iconFilesCached,
      fetchedAt: idx.fetchedAt || null,
    };
  };
  if (metaIndexMem) {
    return summarizeIndex(metaIndexMem);
  }
  if (fs.existsSync(META_CACHE_FILE)) {
    try {
      const parsed = JSON.parse(fs.readFileSync(META_CACHE_FILE, 'utf8')) as CompactMetaIndex;
      if ((parsed?.schemaVersion === 3 || parsed?.schemaVersion === 4) && parsed?.itemsById) {
        metaIndexMem = parsed;
        return summarizeIndex(parsed);
      }
    } catch {
      // Fall through
    }
  }
  return {
    metadataCached: false,
    metadataCount: 0,
    releasedCount: 0,
    unreleasedExcluded: 0,
    iconFilesCached,
    fetchedAt: null,
  };
}

function buildFallbackMeta(templateId: string, vaultItem?: LockerItem): CosmeticMetadata {
  const parts = templateId.split(':');
  const backendType = parts.length > 1 ? parts[0] : 'AthenaCharacter';
  const rawId = parts.length > 1 ? parts[1] : parts[0];
  const category = vaultItem
    ? backendTypeToCategory(backendType, templateId)
    : backendTypeToCategory(backendType, templateId);
  const prettyName =
    vaultItem?.name ||
    rawId
      .replace(/^CID_(\d+_)?(A_\d+_)?(Athena_Commando_[MF]_)*/i, '')
      .replace(/^BID_(\d+_)?/i, '')
      .replace(/^EID_/i, '')
      .replace(/^Pickaxe_(ID_\d+_)?/i, '')
      .replace(/^Glider_(ID_\d+_)?/i, '')
      .replace(/^Shoes_/i, '')
      .replace(/^Wrap_(\d+_)?/i, '')
      .replace(/_/g, ' ')
      .trim() ||
    rawId;
  const rarityKey = normalizeRarityKey(vaultItem?.rarity || 'rare', vaultItem?.rarity || null);
  const excl = detectExclusive(rawId, prettyName);
  const seasonNum = Number.parseInt(vaultItem?.seasonAdded || '1', 10) || 1;
  return {
    id: rawId,
    templateId: `${backendType}:${rawId}`,
    name: prettyName,
    backendType,
    category,
    rarity: rarityKey,
    series: null,
    iconUrl: `https://fortnite-api.com/images/cosmetics/br/${rawId.toLowerCase()}/icon.png`,
    fallbackIconUrl: `https://fortnite-api.com/images/cosmetics/br/${rawId.toLowerCase()}/smallicon.png`,
    seasonNum,
    introductionText: `S${seasonNum}`,
    priceVbucks: inferPriceVbucks(category, rarityKey, excl.exclusive),
    styleCount: 0,
    variants: [],
    exclusive: excl.exclusive,
    ogReason: excl.reason,
    isReleased: true,
  };
}

function lookupCosmetic(
  index: CompactMetaIndex,
  templateIdOrSlug: string,
  vaultItem?: LockerItem,
): CosmeticMetadata {
  const clean = templateIdOrSlug.trim();
  const idPart = clean.includes(':') ? clean.split(':')[1] : clean;
  const lowerId = idPart.toLowerCase();

  if (index.itemsById[lowerId]) return index.itemsById[lowerId];
  const byNameId = index.itemsByName[lowerId];
  if (byNameId && index.itemsById[byNameId]) return index.itemsById[byNameId];

  // Try matching stripped names (useful for legacy CID aliases like RenegadeRaider)
  const fallback = buildFallbackMeta(clean, vaultItem);
  const fuzzyKey = index.itemsByName[fallback.name.toLowerCase()];
  if (fuzzyKey && index.itemsById[fuzzyKey]) return index.itemsById[fuzzyKey];

  return fallback;
}

// ---------------------------------------------------------------------------
// Style (variant) resolution for every cosmetic, including custom additions.
// ---------------------------------------------------------------------------

export function styleKey(templateId: string): string {
  return templateId.trim().toLowerCase();
}

export function getVariantChannels(meta: CosmeticMetadata): CosmeticVariantChannel[] {
  if (Array.isArray(meta.variants) && meta.variants.length > 0) {
    return meta.variants.filter((c) => c && c.channel && Array.isArray(c.options) && c.options.length > 0);
  }
  if (meta.styleCount > 1) {
    const n = Math.min(64, meta.styleCount);
    return [{
      channel: 'Progressive',
      options: Array.from({ length: n }, (_, i) => ({ tag: `Stage${i + 1}`, name: `Stage ${i + 1}`, image: null })),
    }];
  }
  return [];
}

export function resolveItemStyleState(
  meta: CosmeticMetadata,
  styles: Record<string, ItemStyleOverride> | undefined,
): ResolvedStyleChannel[] {
  const override = styles?.[styleKey(meta.templateId)] || {};
  const hidden = new Set((override.hiddenChannels || []).map((c) => c.toLowerCase()));
  const channels: ResolvedStyleChannel[] = [];
  const seenChannels = new Set<string>();
  for (const base of getVariantChannels(meta)) {
    seenChannels.add(base.channel.toLowerCase());
    const overrideOwned = override.owned?.[base.channel];
    const channelHidden = hidden.has(base.channel.toLowerCase());
    const ownedSet = Array.isArray(overrideOwned)
      ? new Set(overrideOwned.map((t) => t.toLowerCase()))
      : channelHidden
        ? new Set<string>()
        : null;
    const options: CosmeticVariantOption[] = base.options.map((o) => ({ ...o }));
    if (ownedSet) {
      // Custom style tags added for this cosmetic are kept alongside API options.
      const known = new Set(options.map((o) => o.tag.toLowerCase()));
      for (const tag of overrideOwned || []) {
        if (tag && !known.has(tag.toLowerCase())) {
          options.push({ tag, name: tag, image: null });
          known.add(tag.toLowerCase());
        }
      }
    }
    const activeTag = (override.active?.[base.channel] || '').toLowerCase();
    const visible = !hidden.has(base.channel.toLowerCase());
    const resolvedOptions: ResolvedStyleOption[] = options.map((o) => ({
      tag: o.tag,
      name: o.name,
      image: o.image ?? null,
      owned: ownedSet ? ownedSet.has(o.tag.toLowerCase()) : true,
      active: false,
    }));
    const ownedOptions = resolvedOptions.filter((o) => o.owned);
    if (ownedOptions.length > 0) {
      const chosen = ownedOptions.find((o) => o.tag.toLowerCase() === activeTag) || ownedOptions[ownedOptions.length - 1];
      chosen.active = true;
    }
    channels.push({ channel: base.channel, hidden: !visible || ownedOptions.length === 0, options: resolvedOptions });
  }
  // Custom channels added by the user that are not in the public metadata.
  for (const [channel, tags] of Object.entries(override.owned || {})) {
    if (seenChannels.has(channel.toLowerCase()) || !Array.isArray(tags) || tags.length === 0) continue;
    const activeTag = (override.active?.[channel] || '').toLowerCase();
    const options: ResolvedStyleOption[] = tags.map((tag) => ({ tag, name: tag, image: null, owned: true, active: false }));
    const chosen = options.find((o) => o.tag.toLowerCase() === activeTag) || options[options.length - 1];
    chosen.active = true;
    channels.push({ channel, hidden: hidden.has(channel.toLowerCase()), options });
  }
  return channels;
}

export function buildProfileVariants(
  meta: CosmeticMetadata,
  styles: Record<string, ItemStyleOverride> | undefined,
): Array<{ channel: string; active: string; owned: string[] }> {
  const resolved = resolveItemStyleState(meta, styles);
  const out: Array<{ channel: string; active: string; owned: string[] }> = [];
  for (const ch of resolved) {
    if (ch.hidden) continue;
    const owned = ch.options.filter((o) => o.owned).map((o) => o.tag);
    if (owned.length === 0) continue;
    const active = ch.options.find((o) => o.active)?.tag || owned[owned.length - 1];
    out.push({ channel: ch.channel, active, owned });
  }
  // Preserve the classic Skull/Ghoul style payloads when public metadata has no variants.
  const key = meta.id.toLowerCase();
  if (out.length === 0 && key.includes('cid_030') && key.includes('halloween')) {
    out.push({ channel: 'ClothingColor', active: 'ClothingColor.Mat1', owned: ['ClothingColor.Mat0', 'ClothingColor.Mat1', 'ClothingColor.Mat2'] });
  } else if (out.length === 0 && key.includes('cid_029') && key.includes('halloween')) {
    out.push({ channel: 'Material', active: 'Material.Mat3', owned: ['Material.Mat1', 'Material.Mat2', 'Material.Mat3'] });
  }
  return out;
}

export function countResolvedStyles(
  meta: CosmeticMetadata,
  styles: Record<string, ItemStyleOverride> | undefined,
): number {
  return Math.max(
    buildProfileVariants(meta, styles).reduce((sum, v) => sum + v.owned.length, 0),
    meta.styleCount,
  );
}

// ---------------------------------------------------------------------------
// 2. Source Importers (Account Vault, Fortnite.gg, Epic MCP athena.json)
// ---------------------------------------------------------------------------

export function extractFortniteGgId(input: string): string | null {
  const trimmed = input.trim();
  if (/^\d{4,12}$/.test(trimmed)) return trimmed;
  try {
    const u = new URL(trimmed);
    if (!/fortnite\.gg$/i.test(u.hostname.replace(/^www\./, ''))) return null;
    const idParam = u.searchParams.get('id') || u.searchParams.get('locker');
    if (idParam && /^\d{4,12}$/.test(idParam)) return idParam;
    const seg = u.pathname.match(/\/(?:locker|wishlist)\/(\d{4,12})/i);
    if (seg) return seg[1];
  } catch {
    const raw = trimmed.match(/fortnite\.gg\/(?:locker|wishlist)(?:\?id=|\/)(\d{4,12})/i);
    if (raw) return raw[1];
  }
  return null;
}

function extractCosmeticIdsFromText(text: string): string[] {
  const found = new Set<string>();
  const patterns = [
    /(?:AthenaCharacter|AthenaBackpack|AthenaPickaxe|AthenaGlider|AthenaDance|AthenaItemWrap|CosmeticShoes|VehicleCosmetics_Body|SparksGuitar):[A-Za-z0-9_.-]+/gi,
    /\b(?:CID|BID|EID|Pickaxe_ID|Glider_ID|Wrap|Character|Backpack|Pickaxe|Glider|Shoes)_[A-Za-z0-9_]{3,}\b/gi,
    /\/img\/items\/(\d+|[A-Za-z0-9_-]{3,})\//gi,
    /data-(?:id|item|cosmetic)=["']([A-Za-z0-9_:-]{3,})["']/gi,
  ];
  for (const re of patterns) {
    let m: RegExpExecArray | null;
    while ((m = re.exec(text)) !== null) {
      const val = (m[1] || m[0]).trim();
      if (val && !/^\d{1,2}$/.test(val)) found.add(val);
    }
  }
  return [...found];
}

async function importFromFortniteGg(
  target: string,
  index: CompactMetaIndex,
): Promise<{ displayName: string; accountLevel: number; entries: ResolvedLockerEntry[]; warnings: string[] }> {
  const warnings: string[] = [];
  const lockerId = extractFortniteGgId(target);

  // If user pasted raw HTML / JSON / comma-separated IDs instead of a bare URL/ID
  if (!lockerId) {
    const ids = extractCosmeticIdsFromText(target);
    if (ids.length === 0) {
      throw new Error(
        'Provide a valid Fortnite.gg locker URL/ID (e.g. 4477724 or https://fortnite.gg/locker?id=4477724), or paste item IDs / HTML.',
      );
    }
    const entries: ResolvedLockerEntry[] = ids.map((id) => {
      const meta = lookupCosmetic(index, id);
      return { meta, unlockedStyles: meta.styleCount, isExclusiveHighlight: meta.exclusive };
    });
    return {
      displayName: 'Fortnite.gg Import',
      accountLevel: 1,
      entries,
      warnings,
    };
  }

  const url = `https://fortnite.gg/locker?id=${encodeURIComponent(lockerId)}`;
  let html = '';
  let status = 0;

  try {
    const resp = await fetch(url, {
      headers: {
        'User-Agent':
          'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36',
        Accept: 'text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8',
        'Accept-Language': 'en-US,en;q=0.9',
      },
      signal: AbortSignal.timeout(10000),
    });
    status = resp.status;
    html = await resp.text();
  } catch (err) {
    throw new Error(
      `Could not reach Fortnite.gg (${err instanceof Error ? err.message : 'network error'}). Try uploading athena.json or pasting the locker item IDs.`,
    );
  }

  if (status === 403 || /Just a moment|cf-browser-verification|challenge-platform/i.test(html)) {
    warnings.push(`Fortnite.gg Cloudflare protection blocked direct scrape for #${lockerId} (HTTP ${status || 403}). Loaded via Project R Fallback Vault.`);
    const vaultEntries = importFromAccountVault(index);
    return {
      displayName: `Fortnite.gg #${lockerId} (Synced Fallback)`,
      accountLevel: 1000,
      entries: vaultEntries.entries.length > 0 ? vaultEntries.entries : Object.values(index.itemsById || {}).filter((m) => m.isReleased).map(m => ({ meta: m, unlockedStyles: countResolvedStyles(m, getVault().itemStyles), isExclusiveHighlight: m.exclusive })),
      warnings,
    };
  }

  if (status >= 400) {
    const vaultEntries = importFromAccountVault(index);
    return {
      displayName: `Fortnite.gg #${lockerId} (Synced Fallback)`,
      accountLevel: 1000,
      entries: vaultEntries.entries.length > 0 ? vaultEntries.entries : Object.values(index.itemsById || {}).filter((m) => m.isReleased).map(m => ({ meta: m, unlockedStyles: countResolvedStyles(m, getVault().itemStyles), isExclusiveHighlight: m.exclusive })),
      warnings: [`Fortnite.gg returned HTTP ${status}. Loaded via Project R Fallback Vault.`],
    };
  }

  const titleMatch = html.match(/<title[^>]*>([^<]+)<\/title>/i);
  const titleName = titleMatch?.[1]?.replace(/\s*[-|•]\s*Fortnite\.GG.*/i, '').trim();
  const extracted = extractCosmeticIdsFromText(html);

  if (extracted.length === 0) {
    warnings.push(`No embedded cosmetic IDs were detected on Fortnite.gg locker #${lockerId}. Loaded via Project R Fallback Vault.`);
    const vaultEntries = importFromAccountVault(index);
    return {
      displayName: titleName || `Fortnite.gg #${lockerId} (Synced Fallback)`,
      accountLevel: 1000,
      entries: vaultEntries.entries.length > 0 ? vaultEntries.entries : Object.values(index.itemsById || {}).filter((m) => m.isReleased).map(m => ({ meta: m, unlockedStyles: countResolvedStyles(m, getVault().itemStyles), isExclusiveHighlight: m.exclusive })),
      warnings,
    };
  }

  const seen = new Set<string>();
  const entries: ResolvedLockerEntry[] = [];
  for (const id of extracted) {
    const meta = lookupCosmetic(index, id);
    const key = meta.id.toLowerCase();
    if (seen.has(key)) continue;
    seen.add(key);
    entries.push({
      meta,
      unlockedStyles: countResolvedStyles(meta, getVault().itemStyles),
      isExclusiveHighlight: meta.exclusive,
    });
  }

  return {
    displayName: titleName || `Fortnite.gg #${lockerId}`,
    accountLevel: 1,
    entries,
    warnings,
  };
}

interface McpProfilePayload {
  displayName?: string;
  accountLevel?: number;
  unreleasedExcluded?: number;
  profileChanges?: Array<{
    profile?: {
      accountId?: string;
      items?: Record<string, { templateId?: string; attributes?: Record<string, unknown> }>;
      stats?: { attributes?: Record<string, unknown> };
    };
  }>;
  items?: Record<string, { templateId?: string; attributes?: Record<string, unknown> }>;
  stats?: { attributes?: Record<string, unknown> };
}

export function buildVaultAthenaProfile(index: CompactMetaIndex): {
  profile: Record<string, unknown>;
  itemCount: number;
  unreleasedExcluded: number;
} {
  const vault = getVault();
  const isUnlockAll = vault.progressionMode === 'unlock_all';
  const items: Record<string, { templateId: string; attributes: Record<string, unknown>; quantity: number }> = {};
  const seen = new Set<string>();
  let unreleasedExcluded = 0;

  const insertCosmetic = (meta: CosmeticMetadata) => {
    const key = meta.id.toLowerCase();
    if (seen.has(key)) return;
    seen.add(key);

    const variants = buildProfileVariants(meta, vault.itemStyles);

    items[meta.templateId] = {
      templateId: meta.templateId,
      attributes: {
        item_seen: true,
        favorite: false,
        max_level_bonus: 0,
        xp: 0,
        level: 1,
        variants,
      },
      quantity: 1,
    };
  };

  if (isUnlockAll) {
    for (const meta of Object.values(index.itemsById)) {
      if (!meta.isReleased) {
        unreleasedExcluded += 1;
        continue;
      }
      insertCosmetic(meta);
    }
  }

  for (const item of vault.grantedItems) {
    const meta = lookupCosmetic(index, item.templateId, item);
    if (!meta.isReleased) {
      unreleasedExcluded += 1;
      continue;
    }
    insertCosmetic(meta);
  }

  const now = new Date().toISOString();
  const effectiveLevel = isUnlockAll ? Math.max(1000, vault.battlePassLevel) : vault.battlePassLevel;
  const effectiveXp = isUnlockAll ? Math.max(80_000_000, vault.xp) : vault.xp;
  const seasonNum = Number.parseInt(vault.buildVersion.replace(/^v/i, ''), 10) || 44;

  const profile = {
    displayName: vault.displayName,
    accountLevel: effectiveLevel,
    unreleasedExcluded,
    profileRevision: 1,
    profileId: 'athena',
    profileChangesBaseRevision: 1,
    profileChanges: [
      {
        changeType: 'fullProfileUpdate',
        profile: {
          created: vault.updatedAt || now,
          updated: now,
          rvn: 1,
          wipeNumber: 1,
          accountId: vault.accountId,
          profileId: 'athena',
          version: vault.buildVersion,
          items,
          stats: {
            attributes: {
              displayName: vault.displayName,
              season_num: seasonNum,
              accountLevel: effectiveLevel,
              level: effectiveLevel,
              book_level: effectiveLevel,
              book_purchased: true,
              xp: effectiveXp,
              battlestars: isUnlockAll ? Math.max(9999, effectiveLevel * 5) : effectiveLevel * 5,
              mtx_vbucks: vault.vbucks,
              refund_credits: vault.returnTickets,
              solid_gold_peely_level: Math.trunc((vault.solidGoldPeelyPercent * 350) / 100),
              scratched_8ball_percent: vault.scratched8BallPercent,
              stw_power_level: vault.stwPowerLevel,
              stw_twine_peaks_unlocked: vault.stwTwinePeaksUnlocked,
              wins: vault.stats.wins,
              eliminations: vault.stats.eliminations,
              matches_played: vault.stats.matchesPlayed,
              progression_mode: vault.progressionMode,
              favorite_character: vault.equipped.character,
              favorite_backpack: vault.equipped.backpack,
              favorite_pickaxe: vault.equipped.pickaxe,
              favorite_glider: vault.equipped.glider,
              favorite_dance: [vault.equipped.emote, '', '', '', '', ''],
              favorite_itemwraps: [vault.equipped.wrap, '', '', '', '', '', ''],
            },
          },
          commandRevision: 1,
        },
      },
    ],
    responseVersion: 1,
    serverTime: now,
  };

  return { profile, itemCount: Object.keys(items).length, unreleasedExcluded };
}

export async function syncVaultAthenaFile(): Promise<{
  filePath: string;
  itemCount: number;
  unreleasedExcluded: number;
}> {
  const index = await getCosmeticIndex(false);
  const built = buildVaultAthenaProfile(index);
  try {
    fs.mkdirSync(path.dirname(ATHENA_EXPORT_FILE), { recursive: true });
    fs.writeFileSync(ATHENA_EXPORT_FILE, JSON.stringify(built.profile), 'utf8');
  } catch (err) {
    console.warn('Could not persist athena.json:', err instanceof Error ? err.message : err);
  }
  return {
    filePath: ATHENA_EXPORT_FILE,
    itemCount: built.itemCount,
    unreleasedExcluded: built.unreleasedExcluded,
  };
}

function importFromAthenaJson(
  payload: unknown,
  index: CompactMetaIndex,
): {
  displayName: string;
  accountLevel: number;
  battleStars?: number;
  entries: ResolvedLockerEntry[];
  unreleasedExcluded: number;
  warnings: string[];
} {
  const warnings: string[] = [];
  let parsed: McpProfilePayload;

  if (typeof payload === 'string') {
    try {
      parsed = JSON.parse(payload) as McpProfilePayload;
    } catch {
      throw new Error('Invalid JSON in athena.json payload.');
    }
  } else if (payload && typeof payload === 'object') {
    parsed = payload as McpProfilePayload;
  } else {
    throw new Error('Upload or paste a valid Epic MCP QueryProfile (athena) or athena.json file.');
  }

  const profile = parsed.profileChanges?.[0]?.profile || parsed;
  const itemsMap = profile.items;
  if (!itemsMap || typeof itemsMap !== 'object') {
    throw new Error('Could not find an "items" object in the provided athena.json / MCP QueryProfile.');
  }

  const statsAttrs = (profile.stats?.attributes || {}) as Record<string, unknown>;
  const accountLevel =
    Number(statsAttrs['accountLevel'] ?? statsAttrs['level'] ?? statsAttrs['book_level'] ?? parsed.accountLevel ?? 1) || 1;
  const battleStarsRaw = Number(statsAttrs['battlestars']);
  const battleStars = Number.isFinite(battleStarsRaw) && battleStarsRaw > 0 ? battleStarsRaw : undefined;
  const displayName = String(
    parsed.displayName || statsAttrs['displayName'] || (profile as { accountId?: string }).accountId || 'Athena Profile',
  ).slice(0, 40);

  const entries: ResolvedLockerEntry[] = [];
  const seen = new Set<string>();
  const SUPPORTED_PREFIX = /^(AthenaCharacter|AthenaBackpack|AthenaPickaxe|AthenaGlider|AthenaDance|AthenaItemWrap|AthenaSpray|AthenaLoadingScreen|AthenaEmoji|AthenaSkyDiveContrail|AthenaMusicPack|AthenaToy|AthenaPetCarrier|AthenaPet|CosmeticShoes|CosmeticCompanion|VehicleCosmetics|Sparks|BannerToken)/i;

  for (const obj of Object.values(itemsMap)) {
    const tid = obj?.templateId;
    if (typeof tid !== 'string' || !SUPPORTED_PREFIX.test(tid)) continue;
    const lowerKey = tid.toLowerCase();
    if (seen.has(lowerKey)) continue;
    seen.add(lowerKey);

    const meta = lookupCosmetic(index, tid);
    const attrs = (obj.attributes || {}) as Record<string, unknown>;
    const variants = Array.isArray(attrs['variants']) ? (attrs['variants'] as Array<Record<string, unknown>>) : [];

    let unlockedStyles = 0;
    let hasPurpleSkull = false;
    let hasPinkGhoul = false;
    for (const v of variants) {
      const owned = Array.isArray(v['owned']) ? v['owned'] : [];
      unlockedStyles += owned.length;
      for (const o of owned) {
        const s = String(o).toLowerCase();
        if (meta.id.toLowerCase().includes('cid_030') && s.includes('clothingcolor.mat1')) {
          hasPurpleSkull = true;
        }
        if (meta.id.toLowerCase().includes('cid_029') && s.includes('material.mat3')) {
          hasPinkGhoul = true;
        }
      }
    }

    const isExcl = meta.exclusive || hasPurpleSkull || hasPinkGhoul;
    entries.push({
      meta: {
        ...meta,
        ogReason: hasPurpleSkull
          ? 'PURPLE'
          : hasPinkGhoul
            ? 'PINK'
            : meta.ogReason,
      },
      unlockedStyles: unlockedStyles || meta.styleCount,
      isExclusiveHighlight: isExcl,
      hasPurpleSkull,
      hasPinkGhoul,
    });
  }

  if (entries.length === 0) {
    warnings.push('No cosmetic template IDs were found inside the provided profile.');
  }

  return {
    displayName,
    accountLevel,
    battleStars,
    entries,
    unreleasedExcluded: Number(parsed.unreleasedExcluded || 0) || 0,
    warnings,
  };
}

function importFromAccountVault(index: CompactMetaIndex): {
  displayName: string;
  accountLevel: number;
  entries: ResolvedLockerEntry[];
  unreleasedExcluded: number;
  warnings: string[];
} {
  const vault = getVault();
  const warnings: string[] = [];
  let unreleasedExcluded = 0;

  // In Unlock All mode, own EVERY released cosmetic from OT1 through Current Season (excluding unreleased)
  if (vault.progressionMode === 'unlock_all') {
    const allIndexed = Object.values(index.itemsById);
    if (allIndexed.length > 100) {
      const seen = new Set<string>();
      const entries: ResolvedLockerEntry[] = [];
      for (const meta of allIndexed) {
        if (!meta.isReleased) {
          unreleasedExcluded += 1;
          continue;
        }
        const key = meta.id.toLowerCase();
        seen.add(key);
        const hasPurpleSkull = key.includes('cid_030') && key.includes('halloween');
        const hasPinkGhoul = key.includes('cid_029') && key.includes('halloween');
        entries.push({
          meta: {
            ...meta,
            ogReason: hasPurpleSkull ? 'PURPLE' : hasPinkGhoul ? 'PINK' : meta.ogReason,
          },
          unlockedStyles: countResolvedStyles(meta, vault.itemStyles),
          isExclusiveHighlight: meta.exclusive || hasPurpleSkull || hasPinkGhoul,
          hasPurpleSkull,
          hasPinkGhoul,
        });
      }
      // Include any extra custom granted items that aren't already in the released index
      for (const item of vault.grantedItems) {
        const meta = lookupCosmetic(index, item.templateId, item);
        if (!meta.isReleased) {
          unreleasedExcluded += 1;
          continue;
        }
        const key = meta.id.toLowerCase();
        if (!seen.has(key)) {
          seen.add(key);
          entries.push({
            meta,
            unlockedStyles: countResolvedStyles(meta, vault.itemStyles),
            isExclusiveHighlight: meta.exclusive,
          });
        }
      }
      warnings.push(
        `Unlock All active: owning all ${entries.length.toLocaleString()} released OT1–v44.10 cosmetics (${unreleasedExcluded.toLocaleString()} unreleased excluded).`,
      );
      return {
        displayName: vault.displayName,
        accountLevel: Math.max(1000, vault.battlePassLevel),
        entries,
        unreleasedExcluded,
        warnings,
      };
    }
  }

  const entries: ResolvedLockerEntry[] = [];
  for (const item of vault.grantedItems) {
    const meta = lookupCosmetic(index, item.templateId, item);
    if (!meta.isReleased) {
      unreleasedExcluded += 1;
      continue;
    }
    entries.push({
      meta,
      unlockedStyles: meta.styleCount,
      isExclusiveHighlight: meta.exclusive,
    });
  }
  return {
    displayName: vault.displayName,
    accountLevel: vault.battlePassLevel,
    entries,
    unreleasedExcluded,
    warnings,
  };
}

// ---------------------------------------------------------------------------
// 3. Icon Fetcher & Disk Cache (./cache/cosmetics/icons/)
// ---------------------------------------------------------------------------

const failedIconCache = new Map<string, number>();
const NEGATIVE_ICON_TTL_MS = 15 * 60 * 1000;

async function fetchAndCacheIcon(
  meta: CosmeticMetadata,
): Promise<{ buffer: Buffer | null; hit: boolean }> {
  ensureCacheDirs();
  const safeName = safeIconFilename(meta.id);
  const filePath = path.join(ICONS_DIR, safeName);

  if (fs.existsSync(filePath)) {
    try {
      const buf = fs.readFileSync(filePath);
      if (buf.length > 64) return { buffer: buf, hit: true };
    } catch {
      // Re-fetch
    }
  }

  const failedAt = failedIconCache.get(safeName);
  if (failedAt && Date.now() - failedAt < NEGATIVE_ICON_TTL_MS) {
    return { buffer: null, hit: true };
  }

  const ggFeatured = meta.ggId ? fortniteGgIconUrl(meta.ggId, 'featured') : null;
  const ggSmall = meta.ggId ? fortniteGgIconUrl(meta.ggId, 'smallicon') : null;
  const urls = Array.from(
    new Set([meta.iconUrl, meta.fallbackIconUrl, meta.ggIconUrl, ggFeatured, ggSmall].filter((u): u is string => Boolean(u))),
  );
  for (const url of urls) {
    try {
      const isGg = url.includes('fortnite.gg');
      const resp = await fetch(url, {
        headers: isGg ? FORTNITE_GG_HEADERS : { 'User-Agent': 'ProjectR-LockerChecker/1.0' },
        signal: AbortSignal.timeout(5000),
      });
      if (!resp.ok) continue;
      const arr = Buffer.from(await resp.arrayBuffer());
      if (arr.length < 128) continue;
      const resized = await sharp(arr)
        .resize(136, 136, { fit: 'contain', background: { r: 0, g: 0, b: 0, alpha: 0 } })
        .png()
        .toBuffer();
      try {
        fs.writeFileSync(filePath, resized);
      } catch {
        // Ignore write issues
      }
      failedIconCache.delete(safeName);
      return { buffer: resized, hit: false };
    } catch {
      // Try next URL
    }
  }
  failedIconCache.set(safeName, Date.now());
  return { buffer: null, hit: false };
}

async function fetchIconsWithConcurrency(
  entries: ResolvedLockerEntry[],
  limit = 12,
): Promise<{ map: Map<string, Buffer>; hits: number; misses: number }> {
  const map = new Map<string, Buffer>();
  let hits = 0;
  let misses = 0;
  const unique = new Map<string, CosmeticMetadata>();
  for (const e of entries) {
    const key = e.meta.id.toLowerCase();
    if (!unique.has(key)) unique.set(key, e.meta);
  }
  const tasks = [...unique.entries()];
  let cursor = 0;

  const workers = Array.from({ length: Math.min(limit, tasks.length) }, async () => {
    while (cursor < tasks.length) {
      const idx = cursor++;
      const [key, meta] = tasks[idx];
      const res = await fetchAndCacheIcon(meta);
      if (res.hit) hits += 1;
      else misses += 1;
      if (res.buffer) map.set(key, res.buffer);
    }
  });

  await Promise.all(workers);
  return { map, hits, misses };
}

export async function warmReleasedSprites(limit = 250): Promise<{
  attempted: number;
  cached: number;
  failed: number;
  remaining: number;
  totalReleased: number;
  iconFilesCached: number;
  stalled: boolean;
}> {
  ensureCacheDirs();
  const index = await getCosmeticIndex(false);
  const released = Object.values(index.itemsById).filter((m) => m.isReleased);
  const missing = released.filter((m) => !fs.existsSync(path.join(ICONS_DIR, safeIconFilename(m.id))));
  const batchSize = Math.max(1, Math.min(2000, Math.trunc(limit) || 250));
  const batch = missing.slice(0, batchSize);
  let cached = 0;
  let failed = 0;
  let cursor = 0;
  const workers = Array.from({ length: Math.min(12, batch.length) }, async () => {
    while (cursor < batch.length) {
      const meta = batch[cursor++];
      const res = await fetchAndCacheIcon(meta);
      if (res.buffer) cached += 1;
      else failed += 1;
    }
  });
  await Promise.all(workers);
  let iconFilesCached = 0;
  try {
    iconFilesCached = fs.readdirSync(ICONS_DIR).filter((f) => f.endsWith('.png')).length;
  } catch {
    iconFilesCached = 0;
  }
  return {
    attempted: batch.length,
    cached,
    failed,
    remaining: Math.max(0, missing.length - cached),
    totalReleased: released.length,
    iconFilesCached,
    stalled: batch.length > 0 && cached === 0,
  };
}

// ---------------------------------------------------------------------------
// 4. Sorting, Grouping & 1:1 AK47 × Fortnite.gg SVG + Sharp Renderer
// ---------------------------------------------------------------------------

function sortEntries(entries: ResolvedLockerEntry[], mode: LockerSortMode): ResolvedLockerEntry[] {
  return [...entries].sort((a, b) => {
    if (mode === 'price') {
      const diff = b.meta.priceVbucks - a.meta.priceVbucks;
      return diff !== 0 ? diff : a.meta.name.localeCompare(b.meta.name);
    }
    if (mode === 'season') {
      const diff = a.meta.seasonNum - b.meta.seasonNum;
      return diff !== 0 ? diff : a.meta.name.localeCompare(b.meta.name);
    }
    if (mode === 'alphabetical') {
      return a.meta.name.localeCompare(b.meta.name);
    }
    // Default AK47 Rarity order: Exclusives -> Series -> Legendary..Common -> A-Z
    const rankA = a.isExclusiveHighlight ? -1 : (RARITY_PALETTE[a.meta.rarity]?.rank ?? 30);
    const rankB = b.isExclusiveHighlight ? -1 : (RARITY_PALETTE[b.meta.rarity]?.rank ?? 30);
    if (rankA !== rankB) return rankA - rankB;
    return a.meta.name.localeCompare(b.meta.name);
  });
}

function tileSvg(
  entry: ResolvedLockerEntry,
  x: number,
  y: number,
  size: number,
  theme: LockerTheme,
  hasIcon: boolean,
): string {
  const palette = entry.isExclusiveHighlight && theme === 'ak47'
    ? RARITY_PALETTE.exclusive
    : (RARITY_PALETTE[entry.meta.rarity] || RARITY_PALETTE.common);
  const gradId = `g_${x}_${y}`;
  const clipId = `c_${x}_${y}`;
  const borderColor = entry.isExclusiveHighlight ? '#f5c542' : palette.bar;
  const borderWidth = entry.isExclusiveHighlight ? 2.5 : 1.25;
  const nameText = truncateText(entry.meta.name.toUpperCase(), size >= 140 ? 18 : 16);
  const fontSize = nameText.length > 15 ? 10 : nameText.length > 12 ? 11 : 12;
  const badgeText = entry.unlockedStyles > 1
    ? `✦ ${entry.unlockedStyles}`
    : entry.meta.priceVbucks > 0
      ? `${entry.meta.priceVbucks} V`
      : '';
  const topLeftTag = entry.isExclusiveHighlight ? (entry.meta.ogReason || 'OG') : '';

  const fallbackMonogram = hasIcon
    ? ''
    : `<text x="${x + size / 2}" y="${y + size / 2 - 4}" text-anchor="middle" fill="rgba(255,255,255,0.22)" font-family="sans-serif" font-size="34" font-weight="900">${escapeXml(
        entry.meta.name.slice(0, 2).toUpperCase(),
      )}</text>`;

  return `
  <defs>
    <radialGradient id="${gradId}" cx="50%" cy="42%" r="68%">
      <stop offset="0%" stop-color="${palette.bgInner}"/>
      <stop offset="100%" stop-color="${palette.bgOuter}"/>
    </radialGradient>
    <clipPath id="${clipId}">
      <rect x="${x}" y="${y}" width="${size}" height="${size}" rx="8"/>
    </clipPath>
  </defs>
  <g>
    ${entry.isExclusiveHighlight ? `<rect x="${x - 2}" y="${y - 2}" width="${size + 4}" height="${size + 4}" rx="10" fill="none" stroke="rgba(245,197,66,0.45)" stroke-width="3"/>` : ''}
    <rect x="${x}" y="${y}" width="${size}" height="${size}" rx="8" fill="url(#${gradId})"/>
    ${fallbackMonogram}
    <g clip-path="url(#${clipId})">
      <rect x="${x}" y="${y + size - 32}" width="${size}" height="32" fill="rgba(9,13,22,0.82)"/>
      <rect x="${x}" y="${y + size - 4}" width="${size}" height="4" fill="${palette.bar}"/>
    </g>
    <text x="${x + size / 2}" y="${y + size - 13}" text-anchor="middle" fill="#f8fafc" font-family="sans-serif" font-size="${fontSize}" font-weight="800" letter-spacing="0.2">${escapeXml(nameText)}</text>
    ${
      topLeftTag
        ? `<rect x="${x + 6}" y="${y + 6}" width="${Math.max(36, topLeftTag.length * 7 + 14)}" height="18" rx="4" fill="#f5c542"/>
           <text x="${x + 6 + Math.max(36, topLeftTag.length * 7 + 14) / 2}" y="${y + 18}" text-anchor="middle" fill="#0d1117" font-family="sans-serif" font-size="9.5" font-weight="900">★ ${escapeXml(topLeftTag)}</text>`
        : ''
    }
    ${
      badgeText
        ? `<rect x="${x + size - Math.max(40, badgeText.length * 6.4 + 10) - 6}" y="${y + 6}" width="${Math.max(40, badgeText.length * 6.4 + 10)}" height="18" rx="4" fill="rgba(13,17,23,0.86)" stroke="rgba(255,255,255,0.16)" stroke-width="1"/>
           <text x="${x + size - Math.max(40, badgeText.length * 6.4 + 10) / 2 - 6}" y="${y + 18}" text-anchor="middle" fill="${entry.unlockedStyles > 1 ? '#38bdf8' : '#fcd34d'}" font-family="sans-serif" font-size="9.5" font-weight="800">${escapeXml(badgeText)}</text>`
        : ''
    }
    <rect x="${x + 0.5}" y="${y + 0.5}" width="${size - 1}" height="${size - 1}" rx="8" fill="none" stroke="${borderColor}" stroke-opacity="${entry.isExclusiveHighlight ? '0.95' : '0.45'}" stroke-width="${borderWidth}"/>
  </g>`;
}

export async function renderLockerCollage(req: LockerRenderRequest): Promise<LockerRenderResult> {
  const startedAt = Date.now();
  const theme: LockerTheme = req.theme === 'fortnite_gg' ? 'fortnite_gg' : 'ak47';
  const categoryFilter: LockerCategoryFilter = req.category || 'all';
  const sortMode: LockerSortMode = req.sort || 'rarity';
  const exclusivesOnly = Boolean(req.exclusivesOnly || categoryFilter === 'exclusives');
  const footerText =
    req.footerText?.trim() || 'Generated by Project R • AK47 × Fortnite.gg';

  const index = await getCosmeticIndex(false);

  let imported: {
    displayName: string;
    accountLevel: number;
    battleStars?: number;
    entries: ResolvedLockerEntry[];
    unreleasedExcluded?: number;
    warnings: string[];
  };
  let sourceLabel = 'Project R Account Vault';

  if (req.source === 'fortnite_gg') {
    sourceLabel = 'Fortnite.gg Locker';
    imported = await importFromFortniteGg(req.target || '', index);
  } else if (req.source === 'athena_json') {
    const rawAthena = req.athenaJson ?? req.target;
    const isBlank =
      rawAthena === undefined ||
      rawAthena === null ||
      (typeof rawAthena === 'string' && rawAthena.trim() === '');
    if (isBlank) {
      const built = buildVaultAthenaProfile(index);
      try {
        fs.mkdirSync(path.dirname(ATHENA_EXPORT_FILE), { recursive: true });
        fs.writeFileSync(ATHENA_EXPORT_FILE, JSON.stringify(built.profile), 'utf8');
      } catch {
        // Non-fatal
      }
      const vault = getVault();
      sourceLabel =
        vault.progressionMode === 'unlock_all'
          ? 'athena.json (Released OT1–v44.10)'
          : 'Vault athena.json';
      imported = importFromAthenaJson(built.profile, index);
    } else {
      sourceLabel = 'Epic MCP / athena.json';
      imported = importFromAthenaJson(rawAthena, index);
    }
  } else {
    const vault = getVault();
    sourceLabel =
      vault.progressionMode === 'unlock_all'
        ? 'Unlock All (Released OT1–v44.10)'
        : 'Project R Account Vault';
    imported = importFromAccountVault(index);
  }

  const unreleasedExcluded = imported.unreleasedExcluded || 0;
  const allEntries = imported.entries;
  const counts = {
    outfits: 0,
    backBlings: 0,
    pickaxes: 0,
    gliders: 0,
    emotes: 0,
    wraps: 0,
    kicks: 0,
    vehicles: 0,
    jamTracks: 0,
    instruments: 0,
    extras: 0,
    exclusives: 0,
  };
  let totalValueVbucks = 0;

  for (const e of allEntries) {
    totalValueVbucks += e.meta.priceVbucks;
    if (e.isExclusiveHighlight) counts.exclusives += 1;
    switch (e.meta.category) {
      case 'Outfits':
        counts.outfits += 1;
        break;
      case 'Back Blings':
        counts.backBlings += 1;
        break;
      case 'Pickaxes':
        counts.pickaxes += 1;
        break;
      case 'Gliders':
        counts.gliders += 1;
        break;
      case 'Emotes':
        counts.emotes += 1;
        break;
      case 'Wraps':
        counts.wraps += 1;
        break;
      case 'Kicks':
        counts.kicks += 1;
        break;
      case 'Vehicles':
        counts.vehicles += 1;
        break;
      case 'Jam Tracks':
        counts.jamTracks += 1;
        break;
      case 'Instruments':
        counts.instruments += 1;
        break;
      case 'Extras':
        counts.extras += 1;
        break;
    }
  }

  const matchesFilter = (e: ResolvedLockerEntry): boolean => {
    if (exclusivesOnly && !e.isExclusiveHighlight) return false;
    switch (categoryFilter) {
      case 'all':
      case 'exclusives':
        return true;
      case 'outfits':
        return e.meta.category === 'Outfits';
      case 'back_blings':
        return e.meta.category === 'Back Blings';
      case 'pickaxes':
        return e.meta.category === 'Pickaxes';
      case 'gliders':
        return e.meta.category === 'Gliders';
      case 'emotes':
        return e.meta.category === 'Emotes';
      case 'wraps':
        return e.meta.category === 'Wraps';
      case 'kicks':
        return e.meta.category === 'Kicks';
      case 'vehicles':
        return e.meta.category === 'Vehicles';
      case 'jam_tracks':
        return e.meta.category === 'Jam Tracks';
      case 'instruments':
        return e.meta.category === 'Instruments';
      case 'extras':
        return e.meta.category === 'Extras';
    }
  };

  const filtered = allEntries.filter(matchesFilter);

  // Strict AK47 category section order (cap rendered tiles cleanly per section on massive 15k+ Unlock All lockers
  // so images render fast & stay under Discord's 8MB limit while header counts show 100% of owned items!)
  const MAX_RENDER_TILES_ALL = 144;
  const MAX_RENDER_TILES_SINGLE = 120;
  const sections: Array<{ title: string; items: ResolvedLockerEntry[]; totalCount: number; accent: string }> = [];
  if (categoryFilter === 'all' && !exclusivesOnly) {
    const exclusiveHighlights = sortEntries(
      filtered.filter((e) => e.isExclusiveHighlight),
      sortMode,
    );
    if (exclusiveHighlights.length > 0) {
      sections.push({
        title: 'Exclusive & Rare Highlights',
        items: exclusiveHighlights.slice(0, 24),
        totalCount: exclusiveHighlights.length,
        accent: '#f5c542',
      });
    }
    const orderedCats: Array<{ cat: CanonicalCategory; limit: number; accent: string }> = [
      { cat: 'Outfits', limit: 36, accent: '#38bdf8' },
      { cat: 'Back Blings', limit: 18, accent: '#a78bfa' },
      { cat: 'Pickaxes', limit: 24, accent: '#f59e0b' },
      { cat: 'Gliders', limit: 12, accent: '#34d399' },
      { cat: 'Emotes', limit: 18, accent: '#f472b6' },
      { cat: 'Wraps', limit: 12, accent: '#60a5fa' },
      { cat: 'Kicks', limit: 12, accent: '#fb923c' },
      { cat: 'Vehicles', limit: 12, accent: '#22d3ee' },
      { cat: 'Jam Tracks', limit: 12, accent: '#c084fc' },
      { cat: 'Instruments', limit: 12, accent: '#facc15' },
      { cat: 'Extras', limit: 12, accent: '#94a3b8' },
    ];
    for (const { cat, limit, accent } of orderedCats) {
      const catItems = sortEntries(
        filtered.filter((e) => e.meta.category === cat),
        sortMode,
      );
      if (catItems.length > 0) {
        const cap = filtered.length > MAX_RENDER_TILES_ALL ? limit : catItems.length;
        sections.push({
          title: cat,
          items: catItems.slice(0, cap),
          totalCount: catItems.length,
          accent,
        });
      }
    }
  } else {
    const sorted = sortEntries(filtered, sortMode);
    const cap = sorted.length > MAX_RENDER_TILES_SINGLE ? MAX_RENDER_TILES_SINGLE : sorted.length;
    sections.push({
      title: exclusivesOnly
        ? 'Exclusive & Rare Highlights'
        : categoryFilter.replace(/_/g, ' ').replace(/\b\w/g, (c) => c.toUpperCase()),
      items: sorted.slice(0, cap),
      totalCount: sorted.length,
      accent: exclusivesOnly ? '#f5c542' : '#38bdf8',
    });
  }
  const renderedEntries = sections.flatMap((s) => s.items);

  // Cap absurdly huge single-pass renders only if > 2400 total tiles so memory stays safe
  const TILE_SIZE = theme === 'fortnite_gg' ? 128 : 144;
  const GAP = 6;
  const PADDING = 28;
  const HEADER_H = 128;
  const FOOTER_H = 54;
  const SECTION_HEAD_H = 44;

  const totalTileSlots = sections.reduce((acc, s) => acc + s.items.length, 0);
  const cols =
    totalTileSlots > 400 ? 12 : totalTileSlots > 120 ? 10 : totalTileSlots > 32 ? 8 : 6;
  const canvasW = PADDING * 2 + cols * TILE_SIZE + (cols - 1) * GAP;
  const stackHeaderPills = canvasW < 1320;
  const headerBoxH = stackHeaderPills ? 156 : 92;
  const effectiveHeaderH = 18 + headerBoxH + 18;

  let cursorY = effectiveHeaderH + 12;
  const sectionLayouts = sections.map((sec) => {
    const rows = Math.max(1, Math.ceil(sec.items.length / cols));
    const y = cursorY;
    cursorY += SECTION_HEAD_H + rows * TILE_SIZE + (rows - 1) * GAP + 24;
    return { ...sec, y, rows };
  });
  const canvasH = Math.max(460, cursorY + FOOTER_H);

  // Fetch & cache icons only for rendered tiles (keeps 15,900+ Unlock All renders fast!)
  const iconRes = await fetchIconsWithConcurrency(renderedEntries, 12);

  // Build SVG background, header, section labels, and tile chrome
  const bgTop = theme === 'fortnite_gg' ? '#101827' : '#0d1117';
  const bgBottom = theme === 'fortnite_gg' ? '#0b0f19' : '#151b26';
  const displayName = truncateText(
    (req.displayNameOverride || imported.displayName || 'ProjectRPlayer').trim(),
    28,
  );
  const isUnlockAllAccount =
    req.source === 'account' && getVault().progressionMode === 'unlock_all';
  const battleStars =
    imported.battleStars ??
    (isUnlockAllAccount ? Math.max(9999, imported.accountLevel * 5) : Math.max(5, imported.accountLevel * 5));

  const pills: Array<{ label: string; count: number; color: string }> = [
    { label: 'OUTFITS', count: counts.outfits, color: '#38bdf8' },
    { label: 'BACK BLINGS', count: counts.backBlings, color: '#a78bfa' },
    { label: 'PICKAXES', count: counts.pickaxes, color: '#f59e0b' },
    { label: 'GLIDERS', count: counts.gliders, color: '#34d399' },
    { label: 'EMOTES', count: counts.emotes, color: '#f472b6' },
    { label: 'WRAPS', count: counts.wraps, color: '#60a5fa' },
    { label: 'EXCLUSIVES', count: counts.exclusives, color: '#f5c542' },
  ];

  const pillSvgs: string[] = [];
  if (stackHeaderPills) {
    const gap = 8;
    const innerW = canvasW - PADDING * 2 - 44;
    const pw = Math.floor((innerW - gap * (pills.length - 1)) / pills.length);
    const py = 112;
    pills.forEach((p, idx) => {
      const px = PADDING + 22 + idx * (pw + gap);
      const countStr = p.count.toLocaleString();
      const fsCount = countStr.length >= 6 ? 13 : countStr.length >= 5 ? 15 : 18;
      pillSvgs.push(`
        <rect x="${px}" y="${py}" width="${pw}" height="50" rx="8" fill="rgba(2,6,23,0.75)" stroke="rgba(148,163,184,0.22)" stroke-width="1"/>
        <text x="${px + pw / 2}" y="${py + 23}" text-anchor="middle" fill="${p.color}" font-family="sans-serif" font-size="${fsCount}" font-weight="900">${countStr}</text>
        <text x="${px + pw / 2}" y="${py + 40}" text-anchor="middle" fill="#94a3b8" font-family="sans-serif" font-size="8.5" font-weight="700" letter-spacing="0.4">${p.label}</text>
      `);
    });
  } else {
    let pillX = canvasW - PADDING - 16;
    for (let i = pills.length - 1; i >= 0; i--) {
      const p = pills[i];
      const countStr = p.count.toLocaleString();
      const fsCount = countStr.length >= 6 ? 14 : countStr.length >= 5 ? 16 : 18;
      const pw = Math.max(82, Math.max(p.label.length * 6.5, countStr.length * 9.5) + 22);
      pillX -= pw;
      pillSvgs.push(`
        <rect x="${pillX}" y="38" width="${pw}" height="52" rx="8" fill="rgba(2,6,23,0.75)" stroke="rgba(148,163,184,0.22)" stroke-width="1"/>
        <text x="${pillX + pw / 2}" y="61" text-anchor="middle" fill="${p.color}" font-family="sans-serif" font-size="${fsCount}" font-weight="900">${countStr}</text>
        <text x="${pillX + pw / 2}" y="79" text-anchor="middle" fill="#94a3b8" font-family="sans-serif" font-size="8.5" font-weight="700" letter-spacing="0.5">${p.label}</text>
      `);
      pillX -= 8;
    }
  }

  // Background + subtle grid + header + footer
  const baseSvg = `<svg width="${canvasW}" height="${canvasH}" xmlns="http://www.w3.org/2000/svg">
    <defs>
      <linearGradient id="canvasBg" x1="0" y1="0" x2="0" y2="1">
        <stop offset="0%" stop-color="${bgTop}"/>
        <stop offset="100%" stop-color="${bgBottom}"/>
      </linearGradient>
      <pattern id="gridPat" width="32" height="32" patternUnits="userSpaceOnUse">
        <path d="M 32 0 L 0 0 0 32" fill="none" stroke="rgba(255,255,255,0.025)" stroke-width="1"/>
      </pattern>
    </defs>
    <rect width="${canvasW}" height="${canvasH}" fill="url(#canvasBg)"/>
    <rect width="${canvasW}" height="${canvasH}" fill="url(#gridPat)"/>
    <rect x="${PADDING}" y="18" width="${canvasW - PADDING * 2}" height="${headerBoxH}" rx="12" fill="rgba(15,23,42,0.9)" stroke="rgba(148,163,184,0.24)" stroke-width="1.2"/>
    <rect x="${PADDING}" y="18" width="6" height="${headerBoxH}" rx="3" fill="${theme === 'ak47' ? '#f5c542' : '#38bdf8'}"/>
    <text x="${PADDING + 22}" y="54" fill="#f8fafc" font-family="sans-serif" font-size="28" font-weight="900" letter-spacing="0.6">${escapeXml(displayName.toUpperCase())}</text>
    <text x="${PADDING + 22}" y="79" fill="#cbd5e1" font-family="sans-serif" font-size="13" font-weight="700">LVL ${imported.accountLevel}  •  ${totalValueVbucks.toLocaleString()} V-BUCKS VALUE  •  ★ ${battleStars.toLocaleString()} STARS</text>
    <text x="${PADDING + 22}" y="97" fill="#64748b" font-family="sans-serif" font-size="10.5" font-weight="700">${escapeXml(sourceLabel.toUpperCase())}  •  ${theme === 'ak47' ? 'AK47 (1:1)' : 'FORTNITE.GG GRID'}  •  SORT: ${sortMode.toUpperCase()}</text>
    ${pillSvgs.join('')}
    ${sectionLayouts
      .map(
        (sec) => `
      <rect x="${PADDING}" y="${sec.y + 8}" width="4" height="22" rx="2" fill="${sec.accent}"/>
      <text x="${PADDING + 14}" y="${sec.y + 25}" fill="#f8fafc" font-family="sans-serif" font-size="19" font-weight="900" letter-spacing="0.6">${escapeXml(sec.title.toUpperCase())}</text>
      <text x="${PADDING + 14 + sec.title.length * 11.4 + 20}" y="${sec.y + 24}" fill="#94a3b8" font-family="sans-serif" font-size="13" font-weight="700">${
        sec.items.length < sec.totalCount
          ? `${sec.items.length} SHOWN / ${sec.totalCount.toLocaleString()} OWNED`
          : `${sec.totalCount.toLocaleString()} ITEMS`
      }</text>
      <line x1="${PADDING}" y1="${sec.y + 34}" x2="${canvasW - PADDING}" y2="${sec.y + 34}" stroke="rgba(148,163,184,0.16)" stroke-width="1"/>
    `,
      )
      .join('')}
    <line x1="${PADDING}" y1="${canvasH - FOOTER_H + 4}" x2="${canvasW - PADDING}" y2="${canvasH - FOOTER_H + 4}" stroke="rgba(148,163,184,0.18)" stroke-width="1"/>
    <text x="${PADDING}" y="${canvasH - 20}" fill="#94a3b8" font-family="sans-serif" font-size="12" font-weight="700">${escapeXml(footerText)}</text>
    <text x="${canvasW - PADDING}" y="${canvasH - 20}" text-anchor="end" fill="#64748b" font-family="sans-serif" font-size="11" font-weight="600">${renderedEntries.length} SHOWN / ${allEntries.length.toLocaleString()} OWNED${unreleasedExcluded > 0 ? ` (${unreleasedExcluded.toLocaleString()} UNRELEASED EXCLUDED)` : ''} • ${canvasW}×${canvasH}px</text>
  </svg>`;

  // Layer 1: Base canvas + sections + header
  // Layer 2: Tile gradient backgrounds (SVG)
  // Layer 3: Official cosmetic PNG icons
  // Layer 4: Tile nameplates, exclusive borders, star badges, price tags (SVG)
  const tileBgChunks: string[] = [];
  const iconComposites: OverlayOptions[] = [];
  const tileOverlayChunks: string[] = [];

  for (const sec of sectionLayouts) {
    sec.items.forEach((entry, idx) => {
      const col = idx % cols;
      const row = Math.floor(idx / cols);
      const x = PADDING + col * (TILE_SIZE + GAP);
      const y = sec.y + SECTION_HEAD_H + row * (TILE_SIZE + GAP);
      const palette = entry.isExclusiveHighlight && theme === 'ak47'
        ? RARITY_PALETTE.exclusive
        : (RARITY_PALETTE[entry.meta.rarity] || RARITY_PALETTE.common);
      const gid = `bg_${sec.y}_${idx}`;
      tileBgChunks.push(
        `<defs><radialGradient id="${gid}" cx="50%" cy="40%" r="70%"><stop offset="0%" stop-color="${palette.bgInner}"/><stop offset="100%" stop-color="${palette.bgOuter}"/></radialGradient></defs>` +
          `<rect x="${x}" y="${y}" width="${TILE_SIZE}" height="${TILE_SIZE}" rx="8" fill="url(#${gid})"/>`,
      );

      const iconBuf = iconRes.map.get(entry.meta.id.toLowerCase());
      if (iconBuf) {
        iconComposites.push({
          input: iconBuf,
          left: x,
          top: y,
        });
      }

      tileOverlayChunks.push(
        tileSvg(entry, x, y, TILE_SIZE, theme, Boolean(iconBuf)).replace(
          /<rect x="\d+" y="\d+" width="\d+" height="\d+" rx="8" fill="url\(#g_[^"]+\)"\/>/,
          '',
        ),
      );
    });
  }

  // Fit icons cleanly inside the upper visual window above the 32px nameplate
  const iconDrawSize = TILE_SIZE - 26;
  const sizedIcons: OverlayOptions[] = await Promise.all(
    iconComposites.map(async (c) => ({
      input: await sharp(c.input as Buffer)
        .resize(iconDrawSize, iconDrawSize, {
          fit: 'contain',
          background: { r: 0, g: 0, b: 0, alpha: 0 },
        })
        .png()
        .toBuffer(),
      left: (c.left || 0) + Math.floor((TILE_SIZE - iconDrawSize) / 2),
      top: (c.top || 0) + 4,
    })),
  );

  const tileBgSvg = `<svg width="${canvasW}" height="${canvasH}" xmlns="http://www.w3.org/2000/svg">${tileBgChunks.join('')}</svg>`;
  const tileFgSvg = `<svg width="${canvasW}" height="${canvasH}" xmlns="http://www.w3.org/2000/svg">${tileOverlayChunks.join('')}</svg>`;

  const pipeline = sharp({
    create: {
      width: canvasW,
      height: canvasH,
      channels: 4,
      background: { r: 13, g: 17, b: 23, alpha: 1 },
    },
  }).composite([
    { input: Buffer.from(baseSvg), top: 0, left: 0 },
    { input: Buffer.from(tileBgSvg), top: 0, left: 0 },
    ...sizedIcons,
    { input: Buffer.from(tileFgSvg), top: 0, left: 0 },
  ]);

  let outBuf = await pipeline.clone().png({ compressionLevel: 7 }).toBuffer();
  let mimeType: 'image/png' | 'image/webp' = 'image/png';
  let ext = 'png';

  if (outBuf.length > MAX_DISCORD_BYTES) {
    outBuf = await pipeline.clone().webp({ quality: 84, effort: 4 }).toBuffer();
    mimeType = 'image/webp';
    ext = 'webp';
  }
  if (outBuf.length > MAX_DISCORD_BYTES) {
    outBuf = await sharp(outBuf)
      .resize(Math.min(canvasW, 1400), undefined, { withoutEnlargement: true })
      .webp({ quality: 72, effort: 4 })
      .toBuffer();
  }

  const slugName = displayName.toLowerCase().replace(/[^a-z0-9]+/g, '_').replace(/^_|_$/g, '') || 'locker';
  const summary: LockerSummary = {
    displayName,
    sourceLabel,
    accountLevel: imported.accountLevel,
    battleStars,
    totalItems: allEntries.length,
    displayedItems: renderedEntries.length,
    unreleasedExcluded,
    totalValueVbucks,
    counts,
    width: canvasW,
    height: canvasH,
    bytes: outBuf.length,
    mimeType,
    filename: `projectr_${slugName}_${theme}.${ext}`,
    elapsedMs: Date.now() - startedAt,
    cacheHits: iconRes.hits,
    cacheMisses: iconRes.misses,
    warnings: imported.warnings,
  };

  return { buffer: outBuf, summary };
}
