import fs from 'node:fs';
import path from 'node:path';

export interface LockerItem {
  templateId: string;
  name: string;
  category: 'Outfit' | 'Back Bling' | 'Pickaxe' | 'Glider' | 'Emote' | 'Wrap' | 'Kicks' | 'Vehicle' | 'Instrument' | 'Other';
  rarity: 'Common' | 'Uncommon' | 'Rare' | 'Epic' | 'Legendary' | 'Icon' | 'Marvel' | 'Gaming';
  seasonAdded: string;
  grantedAt: string;
}

export interface EquippedLoadout {
  character: string;
  backpack: string;
  pickaxe: string;
  glider: string;
  emote: string;
  wrap: string;
  shoes: string;
  vehicle: string;
}

export interface ShopCatalogOffer {
  offerId: string;
  title: string;
  description: string;
  section: 'Featured' | 'Daily' | 'Curated Bundles';
  templateId: string;
  category: LockerItem['category'];
  rarity: LockerItem['rarity'];
  priceVbucks: number;
}

export interface StwMission {
  zone: string;
  missionName: string;
  powerLevel: number;
  vbucksReward: number;
}

export interface PlayerCareerStats {
  wins: number;
  eliminations: number;
  matchesPlayed: number;
  stwMissionsCompleted: number;
  creativeMinutes: number;
}

export interface PortalVaultState {
  accountId: string;
  displayName: string;
  buildVersion: string;
  progressionMode: 'unlock_all' | 'progression';
  vbucks: number;
  returnTickets: number;
  battlePassLevel: number;
  xp: number;
  solidGoldPeelyPercent: number;
  scratched8BallPercent: number;
  stwPowerLevel: number;
  stwTwinePeaksUnlocked: boolean;
  targetDevice: string;
  lanHostIp: string;
  playlistId: string;
  botCount: number;
  launcherPendingAction: string | null;
  sessionActive: boolean;
  lastModifiedBy: string;
  updatedAt: string;
  stats: PlayerCareerStats;
  equipped: EquippedLoadout;
  grantedItems: LockerItem[];
  shopRotationId: string;
  shopRotatedAt: string;
  shopOffers: ShopCatalogOffer[];
}

const VAULT_DIR = path.resolve(process.cwd(), 'ProjectR_Data');
const VAULT_FILE = path.join(VAULT_DIR, 'portal_vault.json');

export function resolveVaultPath(requestedName: string): string {
  if (
    !requestedName ||
    path.isAbsolute(requestedName) ||
    /^[a-zA-Z]:[\\/]/.test(requestedName) ||
    requestedName.startsWith('\\\\') ||
    requestedName.includes('\0')
  ) {
    throw new Error('Invalid vault path.');
  }
  const segments = requestedName.split(/[\\/]+/);
  if (segments.includes('..')) throw new Error('Invalid vault path.');
  const normalizedName = segments[0] === 'ProjectR_Data'
    ? segments.slice(1).join(path.sep)
    : requestedName;
  const resolved = fs.realpathSync(path.resolve(VAULT_DIR, normalizedName));
  const base = fs.realpathSync(VAULT_DIR);
  const relative = path.relative(base, resolved);
  if (!relative || relative === '..' || relative.startsWith(`..${path.sep}`) || path.isAbsolute(relative)) {
    throw new Error('Invalid vault path.');
  }
  return resolved;
}

export const STW_MISSIONS: StwMission[] = [
  { zone: 'Stonewood', missionName: 'Fight the Storm (PL 5)', powerLevel: 5, vbucksReward: 50 },
  { zone: 'Plankerton', missionName: 'Ride the Lightning (PL 34)', powerLevel: 34, vbucksReward: 75 },
  { zone: 'Canny Valley', missionName: 'Deliver the Bomb (PL 70)', powerLevel: 70, vbucksReward: 100 },
  { zone: 'Twine Peaks', missionName: 'Category 4 Storm (PL 145)', powerLevel: 145, vbucksReward: 200 },
  { zone: 'Twine Peaks', missionName: 'Mythic Storm King (PL 140)', powerLevel: 140, vbucksReward: 250 },
];

const STARTER_LOCKER_ITEMS: LockerItem[] = [
  {
    templateId: 'AthenaCharacter:CID_690_Athena_Commando_M_Midas_Gold',
    name: 'Midas (Solid Gold)',
    category: 'Outfit',
    rarity: 'Legendary',
    seasonAdded: '12.00',
    grantedAt: '2026-01-01T00:00:00.000Z',
  },
  {
    templateId: 'AthenaCharacter:CID_028_Athena_Commando_F_RenegadeRaider',
    name: 'Renegade Raider',
    category: 'Outfit',
    rarity: 'Epic',
    seasonAdded: '1.8.0',
    grantedAt: '2026-01-01T00:00:00.000Z',
  },
  {
    templateId: 'AthenaCharacter:CID_035_Athena_Commando_M_Medieval',
    name: 'Black Knight',
    category: 'Outfit',
    rarity: 'Legendary',
    seasonAdded: '2.00',
    grantedAt: '2026-01-01T00:00:00.000Z',
  },
  {
    templateId: 'AthenaCharacter:CID_694_Athena_Commando_M_BananaAgent_Gold',
    name: 'Agent Peely (Golden)',
    category: 'Outfit',
    rarity: 'Epic',
    seasonAdded: '12.61',
    grantedAt: '2026-01-01T00:00:00.000Z',
  },
  {
    templateId: 'AthenaCharacter:CID_563_Athena_Commando_M_8Ball',
    name: '8-Ball vs Scratch',
    category: 'Outfit',
    rarity: 'Epic',
    seasonAdded: '11.40',
    grantedAt: '2026-01-01T00:00:00.000Z',
  },
  {
    templateId: 'AthenaCharacter:CID_703_Athena_Commando_M_Cyclone',
    name: 'Travis Scott',
    category: 'Outfit',
    rarity: 'Icon',
    seasonAdded: '12.41',
    grantedAt: '2026-01-01T00:00:00.000Z',
  },
  {
    templateId: 'AthenaCharacter:CID_412_Athena_Commando_F_Raptor',
    name: 'Aura',
    category: 'Outfit',
    rarity: 'Uncommon',
    seasonAdded: '8.51',
    grantedAt: '2026-01-01T00:00:00.000Z',
  },
  {
    templateId: 'AthenaBackpack:BID_004_BlackKnight',
    name: 'Black Shield',
    category: 'Back Bling',
    rarity: 'Legendary',
    seasonAdded: '2.00',
    grantedAt: '2026-01-01T00:00:00.000Z',
  },
  {
    templateId: 'AthenaPickaxe:Pickaxe_Lockjaw',
    name: "Raider's Revenge",
    category: 'Pickaxe',
    rarity: 'Epic',
    seasonAdded: '1.8.0',
    grantedAt: '2026-01-01T00:00:00.000Z',
  },
  {
    templateId: 'AthenaPickaxe:HalloweenScythe',
    name: 'Reaper Scythe',
    category: 'Pickaxe',
    rarity: 'Rare',
    seasonAdded: '1.8.0',
    grantedAt: '2026-01-01T00:00:00.000Z',
  },
  {
    templateId: 'AthenaGlider:Glider_ID_001_Shark',
    name: 'Mako',
    category: 'Glider',
    rarity: 'Rare',
    seasonAdded: '1.8.0',
    grantedAt: '2026-01-01T00:00:00.000Z',
  },
  {
    templateId: 'AthenaDance:EID_TakeTheL',
    name: 'Take The L',
    category: 'Emote',
    rarity: 'Rare',
    seasonAdded: '3.50',
    grantedAt: '2026-01-01T00:00:00.000Z',
  },
  {
    templateId: 'AthenaItemWrap:Wrap_042_Gold',
    name: 'Midas Touch Wrap',
    category: 'Wrap',
    rarity: 'Rare',
    seasonAdded: '12.00',
    grantedAt: '2026-01-01T00:00:00.000Z',
  },
  {
    templateId: 'CosmeticShoes:Shoes_AirJordan1_Chicago',
    name: 'Air Jordan 1 High OG (Kicks)',
    category: 'Kicks',
    rarity: 'Epic',
    seasonAdded: '31.40',
    grantedAt: '2026-01-01T00:00:00.000Z',
  },
  {
    templateId: 'VehicleCosmetics_Body:CarBody_Octane_Classic',
    name: 'Octane Sport Body',
    category: 'Vehicle',
    rarity: 'Rare',
    seasonAdded: '28.00',
    grantedAt: '2026-01-01T00:00:00.000Z',
  },
  {
    templateId: 'SparksGuitar:Sparks_Guitar_Classic',
    name: 'Festival Classic Guitar',
    category: 'Instrument',
    rarity: 'Uncommon',
    seasonAdded: '28.00',
    grantedAt: '2026-01-01T00:00:00.000Z',
  },
];

const SHOP_POOL: Omit<ShopCatalogOffer, 'offerId'>[] = [
  {
    title: 'Renegade Raider',
    description: 'Season 1 Raider outfit preserved for offline play.',
    section: 'Featured',
    templateId: 'AthenaCharacter:CID_028_Athena_Commando_F_RenegadeRaider',
    category: 'Outfit',
    rarity: 'Epic',
    priceVbucks: 1200,
  },
  {
    title: 'Aerial Assault Trooper',
    description: 'Original Chapter 1 Season 1 aviator.',
    section: 'Featured',
    templateId: 'AthenaCharacter:CID_017_Athena_Commando_M',
    category: 'Outfit',
    rarity: 'Rare',
    priceVbucks: 1200,
  },
  {
    title: 'Skull Trooper (Purple Glow)',
    description: 'OG Fortnitemares reactive classic.',
    section: 'Featured',
    templateId: 'AthenaCharacter:CID_030_Athena_Commando_M_Halloween',
    category: 'Outfit',
    rarity: 'Epic',
    priceVbucks: 1500,
  },
  {
    title: 'Ghoul Trooper (Pink Style)',
    description: 'Classic Season 1 Fortnitemares survivor.',
    section: 'Featured',
    templateId: 'AthenaCharacter:CID_029_Athena_Commando_F_Halloween',
    category: 'Outfit',
    rarity: 'Epic',
    priceVbucks: 1500,
  },
  {
    title: 'Travis Scott',
    description: 'Astronomical live event Icon Series outfit.',
    section: 'Curated Bundles',
    templateId: 'AthenaCharacter:CID_703_Athena_Commando_M_Cyclone',
    category: 'Outfit',
    rarity: 'Icon',
    priceVbucks: 1500,
  },
  {
    title: 'Golden Midas Vault Bundle',
    description: 'Solid Gold Chapter 2 Season 2 mastermind.',
    section: 'Curated Bundles',
    templateId: 'AthenaCharacter:CID_690_Athena_Commando_M_Midas_Gold',
    category: 'Outfit',
    rarity: 'Legendary',
    priceVbucks: 2000,
  },
  {
    title: 'Spider-Man (Zero)',
    description: 'Zero Point Marvel crossover outfit.',
    section: 'Curated Bundles',
    templateId: 'AthenaCharacter:CID_A_406_Athena_Commando_M_WebHead',
    category: 'Outfit',
    rarity: 'Marvel',
    priceVbucks: 1500,
  },
  {
    title: 'Master Chief (Matte Black)',
    description: 'Gaming Legends UNSC Spartan.',
    section: 'Curated Bundles',
    templateId: 'AthenaCharacter:CID_971_Athena_Commando_M_Jupiter',
    category: 'Outfit',
    rarity: 'Gaming',
    priceVbucks: 1500,
  },
  {
    title: 'Star Wand',
    description: 'Fan-favorite competitive harvesting tool.',
    section: 'Daily',
    templateId: 'AthenaPickaxe:Pickaxe_ID_178_StarWand',
    category: 'Pickaxe',
    rarity: 'Rare',
    priceVbucks: 800,
  },
  {
    title: 'Reaper Scythe',
    description: 'Chapter 1 spooky harvesting scythe.',
    section: 'Daily',
    templateId: 'AthenaPickaxe:HalloweenScythe',
    category: 'Pickaxe',
    rarity: 'Rare',
    priceVbucks: 800,
  },
  {
    title: 'Griddy',
    description: 'Icon Series traversal emote.',
    section: 'Daily',
    templateId: 'AthenaDance:EID_Griddy',
    category: 'Emote',
    rarity: 'Icon',
    priceVbucks: 500,
  },
  {
    title: 'Air Jordan 1 High OG (Kicks)',
    description: 'Backported v31.40 Kicks compatible across seasons.',
    section: 'Daily',
    templateId: 'CosmeticShoes:Shoes_AirJordan1_Chicago',
    category: 'Kicks',
    rarity: 'Epic',
    priceVbucks: 1000,
  },
];

function buildShopRotation(seedOffset = 0): {
  shopRotationId: string;
  shopRotatedAt: string;
  shopOffers: ShopCatalogOffer[];
} {
  const dayIndex = Math.floor(Date.now() / (24 * 60 * 60 * 1000)) + seedOffset;
  const offers: ShopCatalogOffer[] = [];
  for (let i = 0; i < 8; i++) {
    const item = SHOP_POOL[(dayIndex + i * 3) % SHOP_POOL.length];
    offers.push({
      ...item,
      offerId: `offer_${dayIndex}_${i}`,
    });
  }
  return {
    shopRotationId: `rot_${dayIndex}_${Date.now().toString(36)}`,
    shopRotatedAt: new Date().toISOString(),
    shopOffers: offers,
  };
}

export function inferCategoryFromTemplateId(templateId: string): LockerItem['category'] {
  const prefix = templateId.split(':')[0] || '';
  if (prefix === 'AthenaCharacter') return 'Outfit';
  if (prefix === 'AthenaBackpack') return 'Back Bling';
  if (prefix === 'AthenaPickaxe') return 'Pickaxe';
  if (prefix === 'AthenaGlider') return 'Glider';
  if (prefix === 'AthenaDance') return 'Emote';
  if (prefix === 'AthenaItemWrap') return 'Wrap';
  if (prefix === 'CosmeticShoes') return 'Kicks';
  if (prefix.startsWith('VehicleCosmetics')) return 'Vehicle';
  if (prefix.startsWith('Sparks')) return 'Instrument';
  return 'Other';
}

export function prettifyTemplateName(templateId: string): string {
  const raw = (templateId.split(':')[1] || templateId)
    .replace(/^CID_(\d+_)?(A_\d+_)?(Athena_Commando_[MF]_)*/i, '')
    .replace(/^BID_(\d+_)?/i, '')
    .replace(/^EID_/i, '')
    .replace(/^Pickaxe_(ID_\d+_)?/i, '')
    .replace(/^Glider_(ID_\d+_)?/i, '')
    .replace(/^Shoes_/i, '')
    .replace(/^Wrap_(\d+_)?/i, '')
    .replace(/_/g, ' ')
    .trim();
  return raw || templateId;
}

export function isOtBuildVersion(version: string): boolean {
  const cleaned = version.trim();
  const match = /^OT[-_ ]?([1-9]|1[0-5])(?:\.(\d{1,2}))?$/i.exec(cleaned);
  return match !== null;
}

export function isSupportedBuildVersion(version: string): boolean {
  const trimmed = version.trim();
  if (!trimmed) return false;
  if (isOtBuildVersion(trimmed)) return true;
  const cleaned = trimmed.replace(/^v/i, '');
  const parts = cleaned.split('.');
  const major = Number.parseInt(parts[0] || '', 10);
  const minor = Number.parseInt(parts[1] || '0', 10);
  if (Number.isNaN(major) || major < 0 || Number.isNaN(minor) || minor < 0 || minor > 99) {
    return false;
  }
  return major <= 44;
}

export function isPrivateLanIpv4(ip: string): boolean {
  const clean = ip.trim();
  if (clean === '127.0.0.1') return true;
  if (!/^(\d{1,3}\.){3}\d{1,3}$/.test(clean)) return false;
  const octets = clean.split('.').map((n) => Number.parseInt(n, 10));
  if (octets.some((o) => Number.isNaN(o) || o < 0 || o > 255)) return false;
  if (octets[0] === 10) return true;
  if (octets[0] === 192 && octets[1] === 168) return true;
  if (octets[0] === 172 && octets[1] >= 16 && octets[1] <= 31) return true;
  // 100.64.0.0/10 is used by Tailscale private networks.
  if (octets[0] === 100 && octets[1] >= 64 && octets[1] <= 127) return true;
  return false;
}

const VALID_DEVICES = new Set([
  'windows_desktop',
  'gaming_laptop',
  'handheld_windows',
  'linux_desktop',
  'handheld_linux',
  'chromebook',
  'mac_apple',
  'workstation_desktop',
  'workstation_laptop',
  'xbox_dev_mode',
  'ps4_jailbroken',
  'ps5_jailbroken',
  'switch_jailbroken',
  'ios_ch1_s3',
  'android',
]);

export function normalizeDeviceId(raw: string): string | null {
  const v = raw.trim().toLowerCase();
  if (VALID_DEVICES.has(v)) return v;
  if (v === 'windows' || v === 'pc') return 'windows_desktop';
  if (v === 'laptop') return 'gaming_laptop';
  if (v === 'handheld') return 'handheld_windows';
  if (v === 'linux' || v === 'ubuntu' || v === 'fedora' || v === 'arch') return 'linux_desktop';
  if (v === 'steamos' || v === 'steamdeck' || v === 'steam_deck') return 'handheld_linux';
  if (v === 'chromebook' || v === 'chromeos' || v === 'crostini') return 'chromebook';
  if (v === 'mac' || v === 'macos') return 'mac_apple';
  if (v === 'workstation' || v === 'workstation_pc' || v === 'xeon' || v === 'threadripper') return 'workstation_desktop';
  if (v === 'mobile_workstation') return 'workstation_laptop';
  if (v === 'xbox' || v === 'xbox_dev' || v === 'xbox_one' || v === 'xbox_one_x' || v === 'xbox_one_s' || v === 'xbox_series' || v === 'xbox_series_x' || v === 'xbox_series_s') return 'xbox_dev_mode';
  if (v === 'ps4' || v === 'ps4_pro' || v === 'ps4_slim' || v === 'ps4_fat') return 'ps4_jailbroken';
  if (v === 'ps5' || v === 'ps5_slim' || v === 'ps5_pro') return 'ps5_jailbroken';
  if (v === 'switch' || v === 'nintendo_switch' || v === 'switch_1' || v === 'switch_lite' || v === 'switch_oled' || v === 'switch_2') return 'switch_jailbroken';
  if (v === 'ios' || v === 'ipa' || v === 'iphone' || v === 'ipad' || v === 'ios_ipa') return 'ios_ch1_s3';
  if (v === 'android' || v === 'apk' || v === 'android_apk') return 'android';
  return null;
}

export function applyUnlockAllMax(draft: PortalVaultState): void {
  draft.progressionMode = 'unlock_all';
  draft.vbucks = 1_000_000;
  draft.returnTickets = 3;
  draft.battlePassLevel = 1000;
  draft.xp = 80_000_000;
  draft.solidGoldPeelyPercent = 100;
  draft.scratched8BallPercent = 100;
  draft.stwPowerLevel = 145;
  draft.stwTwinePeaksUnlocked = true;
}

function createDefaultVault(): PortalVaultState {
  const shop = buildShopRotation(0);
  return {
    accountId: 'ProjectR_Offline_Account',
    displayName: 'ProjectRPlayer',
    buildVersion: '44.10',
    progressionMode: 'unlock_all',
    vbucks: 1_000_000,
    returnTickets: 3,
    battlePassLevel: 1000,
    xp: 80_000_000,
    solidGoldPeelyPercent: 100,
    scratched8BallPercent: 100,
    stwPowerLevel: 145,
    stwTwinePeaksUnlocked: true,
    targetDevice: 'windows_desktop',
    lanHostIp: '127.0.0.1',
    playlistId: 'Playlist_DefaultSolo',
    botCount: 99,
    launcherPendingAction: null,
    sessionActive: false,
    lastModifiedBy: 'System',
    updatedAt: new Date().toISOString(),
    stats: {
      wins: 42,
      eliminations: 618,
      matchesPlayed: 114,
      stwMissionsCompleted: 29,
      creativeMinutes: 240,
    },
    equipped: {
      character: 'AthenaCharacter:CID_690_Athena_Commando_M_Midas_Gold',
      backpack: 'AthenaBackpack:BID_004_BlackKnight',
      pickaxe: 'AthenaPickaxe:HalloweenScythe',
      glider: 'AthenaGlider:Glider_ID_001_Shark',
      emote: 'AthenaDance:EID_TakeTheL',
      wrap: 'AthenaItemWrap:Wrap_042_Gold',
      shoes: 'CosmeticShoes:Shoes_AirJordan1_Chicago',
      vehicle: 'VehicleCosmetics_Body:CarBody_Octane_Classic',
    },
    grantedItems: [...STARTER_LOCKER_ITEMS],
    ...shop,
  };
}

let vaultCache: PortalVaultState | null = null;
let shopRotationCounter = 1;

function persistVault(vault: PortalVaultState): PortalVaultState {
  vault.updatedAt = new Date().toISOString();
  vaultCache = vault;
  try {
    fs.mkdirSync(VAULT_DIR, { recursive: true });
    fs.writeFileSync(VAULT_FILE, JSON.stringify(vault, null, 2), 'utf8');
  } catch (err) {
    console.warn('Could not persist portal_vault.json:', err);
  }
  return vault;
}

export function getVault(): PortalVaultState {
  if (vaultCache) return vaultCache;
  try {
    if (fs.existsSync(VAULT_FILE)) {
      const parsed = JSON.parse(fs.readFileSync(VAULT_FILE, 'utf8')) as Partial<PortalVaultState>;
      const def = createDefaultVault();
      vaultCache = {
        ...def,
        ...parsed,
        stats: { ...def.stats, ...(parsed.stats || {}) },
        equipped: { ...def.equipped, ...(parsed.equipped || {}) },
        grantedItems: Array.isArray(parsed.grantedItems) && parsed.grantedItems.length > 0
          ? parsed.grantedItems
          : def.grantedItems,
        shopOffers: Array.isArray(parsed.shopOffers) && parsed.shopOffers.length > 0
          ? parsed.shopOffers
          : def.shopOffers,
      };
      return vaultCache;
    }
  } catch {
    // Fallback to clean defaults
  }
  return persistVault(createDefaultVault());
}

export function updateVault(
  mutator: (draft: PortalVaultState) => void,
  actor = 'Web Portal',
): PortalVaultState {
  const current = structuredClone(getVault());
  mutator(current);
  current.lastModifiedBy = actor;
  return persistVault(current);
}

export function grantVaultItem(
  templateId: string,
  actor = 'Web Portal',
  options?: { name?: string; category?: LockerItem['category']; rarity?: LockerItem['rarity'] },
): { vault: PortalVaultState; item: LockerItem } {
  const cleanId = templateId.trim();
  const category = options?.category || inferCategoryFromTemplateId(cleanId);
  const item: LockerItem = {
    templateId: cleanId,
    name: options?.name?.trim() || prettifyTemplateName(cleanId),
    category,
    rarity: options?.rarity || 'Epic',
    seasonAdded: getVault().buildVersion,
    grantedAt: new Date().toISOString(),
  };

  const vault = updateVault((v) => {
    if (!v.grantedItems.some((existing) => existing.templateId.toLowerCase() === cleanId.toLowerCase())) {
      v.grantedItems.unshift(item);
    }
  }, actor);

  return { vault, item };
}

export function revokeVaultItem(templateId: string, actor = 'Web Portal'): PortalVaultState {
  const lower = templateId.trim().toLowerCase();
  return updateVault((v) => {
    v.grantedItems = v.grantedItems.filter((item) => item.templateId.toLowerCase() !== lower);
  }, actor);
}

export function equipVaultItem(
  slot: keyof EquippedLoadout,
  templateId: string,
  actor = 'Web Portal',
): PortalVaultState {
  return updateVault((v) => {
    v.equipped[slot] = templateId.trim();
  }, actor);
}

export function rotateVaultShop(actor = 'Web Portal'): PortalVaultState {
  shopRotationCounter += 1;
  const nextShop = buildShopRotation(shopRotationCounter);
  return updateVault((v) => {
    v.shopRotationId = nextShop.shopRotationId;
    v.shopRotatedAt = nextShop.shopRotatedAt;
    v.shopOffers = nextShop.shopOffers;
  }, actor);
}

export function buyVaultShopOffer(
  offerId: string,
  actor = 'Web Portal',
): { ok: boolean; error?: string; vault: PortalVaultState; boughtTitle?: string } {
  const current = getVault();
  const offer = current.shopOffers.find((o) => o.offerId === offerId);
  if (!offer) {
    return { ok: false, error: 'Shop offer not found in current rotation.', vault: current };
  }
  if (current.vbucks < offer.priceVbucks) {
    return {
      ok: false,
      error: `Not enough V-Bucks (${current.vbucks} < ${offer.priceVbucks}). Add V-Bucks first.`,
      vault: current,
    };
  }
  const vault = updateVault((v) => {
    v.vbucks -= offer.priceVbucks;
    if (!v.grantedItems.some((item) => item.templateId.toLowerCase() === offer.templateId.toLowerCase())) {
      v.grantedItems.unshift({
        templateId: offer.templateId,
        name: offer.title,
        category: offer.category,
        rarity: offer.rarity,
        seasonAdded: v.buildVersion,
        grantedAt: new Date().toISOString(),
      });
    }
  }, actor);
  return { ok: true, vault, boughtTitle: offer.title };
}
