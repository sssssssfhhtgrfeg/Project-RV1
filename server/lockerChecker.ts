import fs from 'node:fs';
import path from 'node:path';
import sharp, { type OverlayOptions } from 'sharp';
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
  | 'jam_tracks';
export type LockerSortMode = 'rarity' | 'price' | 'season' | 'alphabetical';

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
  exclusive: boolean;
  ogReason: string | null;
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
  | 'Jam Tracks';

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

const CACHE_DIR = path.resolve('cache', 'cosmetics');
const ICONS_DIR = path.join(CACHE_DIR, 'icons');
const META_CACHE_FILE = path.join(CACHE_DIR, 'metadata_index.json');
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
  if (bt === 'athenabackpack' || tid.startsWith('athenabackpack:')) return 'Back Blings';
  if (bt === 'athenapickaxe' || tid.startsWith('athenapickaxe:')) return 'Pickaxes';
  if (bt === 'athenaglider' || tid.startsWith('athenaglider:')) return 'Gliders';
  if (bt === 'athenadance' || tid.startsWith('athenadance:')) return 'Emotes';
  if (bt === 'athenaitemwrap' || tid.startsWith('athenaitemwrap:')) return 'Wraps';
  if (bt.includes('shoe') || tid.startsWith('cosmeticshoes:')) return 'Kicks';
  if (bt.includes('vehicle') || tid.startsWith('vehiclecosmetics')) return 'Vehicles';
  if (bt.includes('sparks') || bt.includes('track') || tid.startsWith('sparks')) return 'Jam Tracks';
  return 'Outfits';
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
  fetchedAt: string;
  itemsById: Record<string, CosmeticMetadata>;
  itemsByName: Record<string, string>;
}

let metaIndexMem: CompactMetaIndex | null = null;
let metaLoadPromise: Promise<CompactMetaIndex> | null = null;

function ensureCacheDirs() {
  fs.mkdirSync(ICONS_DIR, { recursive: true });
}

interface FortniteApiItem {
  id?: string;
  name?: string;
  type?: { value?: string; backendValue?: string };
  rarity?: { value?: string; backendValue?: string };
  series?: { value?: string; backendValue?: string };
  images?: { smallIcon?: string; icon?: string; featured?: string };
  introduction?: { chapter?: string; season?: string; text?: string; backendValue?: number };
  variants?: Array<{ options?: unknown[] }>;
}

export async function getCosmeticIndex(forceRefresh = false): Promise<CompactMetaIndex> {
  ensureCacheDirs();
  if (!forceRefresh && metaIndexMem) return metaIndexMem;

  if (!forceRefresh && fs.existsSync(META_CACHE_FILE)) {
    try {
      const stat = fs.statSync(META_CACHE_FILE);
      const parsed = JSON.parse(fs.readFileSync(META_CACHE_FILE, 'utf8')) as CompactMetaIndex;
      if (parsed?.itemsById && Object.keys(parsed.itemsById).length > 100) {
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

    try {
      const resp = await fetch('https://fortnite-api.com/v2/cosmetics/br?language=en', {
        headers: { 'User-Agent': 'ProjectR-LockerChecker/1.0' },
        signal: AbortSignal.timeout(15000),
      });
      if (resp.ok) {
        const json = (await resp.json()) as { data?: FortniteApiItem[] };
        for (const raw of json.data || []) {
          if (!raw.id || !raw.name) continue;
          const backendType = raw.type?.backendValue || 'AthenaCharacter';
          const category = backendTypeToCategory(backendType, `${backendType}:${raw.id}`);
          const rarityKey = normalizeRarityKey(raw.rarity?.value, raw.series?.value);
          const excl = detectExclusive(raw.id, raw.name);
          const seasonNum =
            typeof raw.introduction?.backendValue === 'number'
              ? raw.introduction.backendValue
              : Number.parseInt(raw.introduction?.season || '1', 10) || 1;
          const maxOpts = (raw.variants || []).reduce(
            (acc, v) => acc + (Array.isArray(v.options) ? v.options.length : 0),
            0,
          );
          const styleCount = maxOpts > 1 ? Math.min(24, maxOpts) : 0;
          const iconUrl = raw.images?.smallIcon || raw.images?.icon || raw.images?.featured || null;
          const lowerId = raw.id.toLowerCase();

          itemsById[lowerId] = {
            id: raw.id,
            templateId: `${backendType}:${raw.id}`,
            name: raw.name,
            backendType,
            category,
            rarity: rarityKey,
            series: raw.series?.value || null,
            iconUrl,
            fallbackIconUrl: `https://fortnite.gg/img/items/${raw.id}/icon.png`,
            seasonNum,
            introductionText: raw.introduction?.text || `Season ${seasonNum}`,
            priceVbucks: inferPriceVbucks(category, rarityKey, excl.exclusive),
            styleCount,
            exclusive: excl.exclusive,
            ogReason: excl.reason,
          };
          const normName = raw.name.toLowerCase().trim();
          if (!(normName in itemsByName)) {
            itemsByName[normName] = lowerId;
          }
        }
      }
    } catch (err) {
      console.warn('Could not refresh fortnite-api.com index:', err instanceof Error ? err.message : err);
    }

    const index: CompactMetaIndex = {
      fetchedAt: new Date().toISOString(),
      itemsById,
      itemsByName,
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
  if (metaIndexMem) {
    return {
      metadataCached: true,
      metadataCount: Object.keys(metaIndexMem.itemsById).length,
      iconFilesCached,
      fetchedAt: metaIndexMem.fetchedAt,
    };
  }
  if (fs.existsSync(META_CACHE_FILE)) {
    try {
      const parsed = JSON.parse(fs.readFileSync(META_CACHE_FILE, 'utf8')) as CompactMetaIndex;
      metaIndexMem = parsed;
      return {
        metadataCached: true,
        metadataCount: Object.keys(parsed.itemsById || {}).length,
        iconFilesCached,
        fetchedAt: parsed.fetchedAt || null,
      };
    } catch {
      // Fall through
    }
  }
  return {
    metadataCached: false,
    metadataCount: 0,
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
    iconUrl: `https://fortnite-api.com/images/cosmetics/br/${rawId.toLowerCase()}/smallicon.png`,
    fallbackIconUrl: `https://fortnite.gg/img/items/${rawId}/icon.png`,
    seasonNum,
    introductionText: `S${seasonNum}`,
    priceVbucks: inferPriceVbucks(category, rarityKey, excl.exclusive),
    styleCount: 0,
    exclusive: excl.exclusive,
    ogReason: excl.reason,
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
    throw new Error(
      `Fortnite.gg blocked automated lookup for locker #${lockerId} (HTTP ${status || 403}). Save or paste the page HTML/item IDs, or switch Source to Account / athena.json.`,
    );
  }

  if (status >= 400) {
    throw new Error(`Fortnite.gg returned HTTP ${status} for locker #${lockerId}.`);
  }

  const titleMatch = html.match(/<title[^>]*>([^<]+)<\/title>/i);
  const titleName = titleMatch?.[1]?.replace(/\s*[-|•]\s*Fortnite\.GG.*/i, '').trim();
  const extracted = extractCosmeticIdsFromText(html);

  if (extracted.length === 0) {
    warnings.push(`No embedded cosmetic IDs were detected on Fortnite.gg locker #${lockerId}.`);
    throw new Error(
      `Fortnite.gg locker #${lockerId} did not expose item IDs in static HTML. Paste the locker JSON/item IDs or upload athena.json.`,
    );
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
      unlockedStyles: meta.styleCount,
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

function importFromAthenaJson(
  payload: unknown,
  index: CompactMetaIndex,
): { displayName: string; accountLevel: number; entries: ResolvedLockerEntry[]; warnings: string[] } {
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
  const displayName = String(
    parsed.displayName || statsAttrs['displayName'] || (profile as { accountId?: string }).accountId || 'Athena Profile',
  ).slice(0, 40);

  const entries: ResolvedLockerEntry[] = [];
  const seen = new Set<string>();
  const SUPPORTED_PREFIX = /^(AthenaCharacter|AthenaBackpack|AthenaPickaxe|AthenaGlider|AthenaDance|AthenaItemWrap|CosmeticShoes|VehicleCosmetics|Sparks)/i;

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

  return { displayName, accountLevel, entries, warnings };
}

function importFromAccountVault(index: CompactMetaIndex): {
  displayName: string;
  accountLevel: number;
  entries: ResolvedLockerEntry[];
  warnings: string[];
} {
  const vault = getVault();
  const entries: ResolvedLockerEntry[] = vault.grantedItems.map((item) => {
    const meta = lookupCosmetic(index, item.templateId, item);
    return {
      meta,
      unlockedStyles: meta.styleCount,
      isExclusiveHighlight: meta.exclusive,
    };
  });
  return {
    displayName: vault.displayName,
    accountLevel: vault.battlePassLevel,
    entries,
    warnings: [],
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

  const urls = [meta.iconUrl, meta.fallbackIconUrl].filter((u): u is string => Boolean(u));
  for (const url of urls) {
    try {
      const resp = await fetch(url, {
        headers: { 'User-Agent': 'ProjectR-LockerChecker/1.0' },
        signal: AbortSignal.timeout(4500),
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
    entries: ResolvedLockerEntry[];
    warnings: string[];
  };
  let sourceLabel = 'Project R Account Vault';

  if (req.source === 'fortnite_gg') {
    sourceLabel = 'Fortnite.gg Locker';
    imported = await importFromFortniteGg(req.target || '', index);
  } else if (req.source === 'athena_json') {
    sourceLabel = 'Epic MCP / athena.json';
    imported = importFromAthenaJson(req.athenaJson ?? req.target, index);
  } else {
    imported = importFromAccountVault(index);
  }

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
    }
  };

  const filtered = allEntries.filter(matchesFilter);

  // Strict AK47 category section order
  const sections: Array<{ title: string; items: ResolvedLockerEntry[]; accent: string }> = [];
  if (categoryFilter === 'all' && !exclusivesOnly) {
    const exclusiveHighlights = sortEntries(
      filtered.filter((e) => e.isExclusiveHighlight),
      sortMode,
    );
    if (exclusiveHighlights.length > 0) {
      sections.push({
        title: 'Exclusive & Rare Highlights',
        items: exclusiveHighlights,
        accent: '#f5c542',
      });
    }
    const orderedCats: Array<{ cat: CanonicalCategory; accent: string }> = [
      { cat: 'Outfits', accent: '#38bdf8' },
      { cat: 'Back Blings', accent: '#a78bfa' },
      { cat: 'Pickaxes', accent: '#f59e0b' },
      { cat: 'Gliders', accent: '#34d399' },
      { cat: 'Emotes', accent: '#f472b6' },
      { cat: 'Wraps', accent: '#60a5fa' },
      { cat: 'Kicks', accent: '#fb923c' },
      { cat: 'Vehicles', accent: '#22d3ee' },
      { cat: 'Jam Tracks', accent: '#c084fc' },
    ];
    for (const { cat, accent } of orderedCats) {
      const catItems = sortEntries(
        filtered.filter((e) => e.meta.category === cat),
        sortMode,
      );
      if (catItems.length > 0) {
        sections.push({ title: cat, items: catItems, accent });
      }
    }
  } else {
    sections.push({
      title: exclusivesOnly
        ? 'Exclusive & Rare Highlights'
        : categoryFilter.replace(/_/g, ' ').replace(/\b\w/g, (c) => c.toUpperCase()),
      items: sortEntries(filtered, sortMode),
      accent: exclusivesOnly ? '#f5c542' : '#38bdf8',
    });
  }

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

  // Fetch & cache icons for every displayed item
  const iconRes = await fetchIconsWithConcurrency(filtered, 12);

  // Build SVG background, header, section labels, and tile chrome
  const bgTop = theme === 'fortnite_gg' ? '#101827' : '#0d1117';
  const bgBottom = theme === 'fortnite_gg' ? '#0b0f19' : '#151b26';
  const displayName = truncateText(
    (req.displayNameOverride || imported.displayName || 'ProjectRPlayer').trim(),
    28,
  );
  const battleStars = Math.max(5, imported.accountLevel * 5);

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
      pillSvgs.push(`
        <rect x="${px}" y="${py}" width="${pw}" height="50" rx="8" fill="rgba(2,6,23,0.75)" stroke="rgba(148,163,184,0.22)" stroke-width="1"/>
        <text x="${px + pw / 2}" y="${py + 23}" text-anchor="middle" fill="${p.color}" font-family="sans-serif" font-size="18" font-weight="900">${p.count}</text>
        <text x="${px + pw / 2}" y="${py + 40}" text-anchor="middle" fill="#94a3b8" font-family="sans-serif" font-size="8.5" font-weight="700" letter-spacing="0.4">${p.label}</text>
      `);
    });
  } else {
    let pillX = canvasW - PADDING - 16;
    for (let i = pills.length - 1; i >= 0; i--) {
      const p = pills[i];
      const pw = Math.max(76, p.label.length * 6.5 + 22);
      pillX -= pw;
      pillSvgs.push(`
        <rect x="${pillX}" y="38" width="${pw}" height="52" rx="8" fill="rgba(2,6,23,0.75)" stroke="rgba(148,163,184,0.22)" stroke-width="1"/>
        <text x="${pillX + pw / 2}" y="61" text-anchor="middle" fill="${p.color}" font-family="sans-serif" font-size="18" font-weight="900">${p.count}</text>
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
      <text x="${PADDING + 14 + sec.title.length * 11.4 + 20}" y="${sec.y + 24}" fill="#94a3b8" font-family="sans-serif" font-size="13" font-weight="700">${sec.items.length} ITEMS</text>
      <line x1="${PADDING}" y1="${sec.y + 34}" x2="${canvasW - PADDING}" y2="${sec.y + 34}" stroke="rgba(148,163,184,0.16)" stroke-width="1"/>
    `,
      )
      .join('')}
    <line x1="${PADDING}" y1="${canvasH - FOOTER_H + 4}" x2="${canvasW - PADDING}" y2="${canvasH - FOOTER_H + 4}" stroke="rgba(148,163,184,0.18)" stroke-width="1"/>
    <text x="${PADDING}" y="${canvasH - 20}" fill="#94a3b8" font-family="sans-serif" font-size="12" font-weight="700">${escapeXml(footerText)}</text>
    <text x="${canvasW - PADDING}" y="${canvasH - 20}" text-anchor="end" fill="#64748b" font-family="sans-serif" font-size="11" font-weight="600">${filtered.length} SHOWN / ${allEntries.length} TOTAL • ${canvasW}×${canvasH}px</text>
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
    displayedItems: filtered.length,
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
