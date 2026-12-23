import fs from 'node:fs';
import path from 'node:path';
import { IS_MULTIPLAYER, dataDir, dataPath } from './edition.ts';
import {
  SHOP_POOL,
  hashSeed,
  seededRandom,
  seededShuffle,
  shopImagePath,
  shopPoolOfferByTemplate,
  shopSectionForCategory,
  type ShopCategory,
  type ShopPoolOffer,
  type ShopRarity,
  type ShopSection,
} from './shopCatalog.ts';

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
  section: ShopSection;
  templateId: string;
  category: LockerItem['category'];
  rarity: LockerItem['rarity'];
  priceVbucks: number;
  imageUrl: string;
  poolId?: string;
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

export interface ItemStyleOverride {
  active?: Record<string, string>;
  owned?: Record<string, string[]>;
  hiddenChannels?: string[];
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
  /** Per-cosmetic style (variant) edits, keyed by lowercase templateId. */
  itemStyles: Record<string, ItemStyleOverride>;
  shopRotationId: string;
  shopRotatedAt: string;
  shopMode: 'auto' | 'custom';
  shopSlotKey: string;
  shopCustomName: string | null;
  shopManualCounter: number;
  shopOffers: ShopCatalogOffer[];
}

const VAULT_DIR = dataDir();
const VAULT_FILE = dataPath('portal_vault.json');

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

export { SHOP_POOL };
export type { ShopPoolOffer };

export const SHOP_ROTATION_HOUR_DEFAULT = 20;
const MAX_CUSTOM_SHOP_OFFERS = 12;
const VALID_SHOP_SECTIONS: ShopSection[] = ['Featured', 'Daily', 'Curated Bundles'];
const VALID_RARITIES: ShopRarity[] = ['Common', 'Uncommon', 'Rare', 'Epic', 'Legendary', 'Icon', 'Marvel', 'Gaming'];
const TEMPLATE_ID_PATTERN = /^[A-Za-z0-9_]+:[A-Za-z0-9_.-]+$/;

/** Local hour (0-23) when the automatic shop rotates. Defaults to 20:00 (8 PM). */
export function getShopRotationHour(): number {
  const raw = process.env['SHOP_ROTATION_HOUR'];
  if (raw === undefined || raw.trim() === '') return SHOP_ROTATION_HOUR_DEFAULT;
  const parsed = Number(raw);
  if (!Number.isInteger(parsed) || parsed < 0 || parsed > 23) return SHOP_ROTATION_HOUR_DEFAULT;
  return parsed;
}

export interface ShopSlot {
  slotKey: string;
  rotationHourLocal: number;
  opensAt: string;
  nextRotationAt: string;
  secondsUntilRotation: number;
}

function pad2(value: number): string {
  return String(value).padStart(2, '0');
}

/** Automatic shop slot: the shop opens at `rotationHour` local time and stays until the next day. */
export function getShopSlot(now = new Date(), rotationHour = getShopRotationHour()): ShopSlot {
  const hour = Number.isInteger(rotationHour) ? Math.min(23, Math.max(0, rotationHour)) : SHOP_ROTATION_HOUR_DEFAULT;
  const year = now.getFullYear();
  const month = now.getMonth();
  const day = now.getDate();
  const todayBoundary = new Date(year, month, day, hour, 0, 0, 0);
  let opensAt: Date;
  let nextRotationAt: Date;
  if (now.getTime() >= todayBoundary.getTime()) {
    opensAt = todayBoundary;
    nextRotationAt = new Date(year, month, day + 1, hour, 0, 0, 0);
  } else {
    opensAt = new Date(year, month, day - 1, hour, 0, 0, 0);
    nextRotationAt = todayBoundary;
  }
  const slotKey = `${opensAt.getFullYear()}-${pad2(opensAt.getMonth() + 1)}-${pad2(opensAt.getDate())}`;
  return {
    slotKey,
    rotationHourLocal: hour,
    opensAt: opensAt.toISOString(),
    nextRotationAt: nextRotationAt.toISOString(),
    secondsUntilRotation: Math.max(0, Math.floor((nextRotationAt.getTime() - now.getTime()) / 1000)),
  };
}

function dynamicShopTileUrl(offer: {
  title: string;
  section: string;
  rarity: string;
  category: string;
  priceVbucks: number;
  templateId: string;
}): string {
  const params = new URLSearchParams({
    title: offer.title,
    section: offer.section,
    rarity: offer.rarity,
    category: offer.category,
    price: String(offer.priceVbucks),
    template: offer.templateId,
  });
  return `/api/shop/tile.png?${params.toString()}`;
}

function poolOfferToCatalog(pool: ShopPoolOffer, offerId: string): ShopCatalogOffer {
  return {
    offerId,
    poolId: pool.slug,
    title: pool.title,
    description: pool.description,
    section: pool.section,
    templateId: pool.templateId,
    category: pool.category,
    rarity: pool.rarity,
    priceVbucks: pool.priceVbucks,
    imageUrl: shopImagePath(pool.slug),
  };
}

/** Deterministic rotation: same slot + counter always gives the same 9 offers. */
export function buildAutoShopOffers(slotKey: string, counter: number): ShopCatalogOffer[] {
  const seed = hashSeed(`projectr-shop-v1|${slotKey}|${counter}`);
  const random = seededRandom(seed);
  const plan: Array<[ShopSection, number]> = [
    ['Featured', 3],
    ['Daily', 4],
    ['Curated Bundles', 2],
  ];
  const offers: ShopCatalogOffer[] = [];
  for (const [section, count] of plan) {
    const picks = seededShuffle(SHOP_POOL.filter((offer) => offer.section === section), random).slice(0, count);
    for (const pool of picks) {
      offers.push(poolOfferToCatalog(pool, `auto_${slotKey}_${counter}_${offers.length}_${pool.slug}`));
    }
  }
  return offers;
}

function applyAutoShopSlot(vault: PortalVaultState, slot: ShopSlot, counter: number): void {
  vault.shopMode = 'auto';
  vault.shopCustomName = null;
  vault.shopSlotKey = slot.slotKey;
  vault.shopManualCounter = counter;
  vault.shopOffers = buildAutoShopOffers(slot.slotKey, counter);
  vault.shopRotationId = `rot_${slot.slotKey}_${counter}`;
  vault.shopRotatedAt = new Date().toISOString();
}

function buildDefaultShopState(): Pick<PortalVaultState, 'shopRotationId' | 'shopRotatedAt' | 'shopMode' | 'shopSlotKey' | 'shopCustomName' | 'shopManualCounter' | 'shopOffers'> {
  const slot = getShopSlot();
  return {
    shopRotationId: `rot_${slot.slotKey}_0`,
    shopRotatedAt: new Date().toISOString(),
    shopMode: 'auto',
    shopSlotKey: slot.slotKey,
    shopCustomName: null,
    shopManualCounter: 0,
    shopOffers: buildAutoShopOffers(slot.slotKey, 0),
  };
}

function offerWithImage(offer: ShopCatalogOffer): ShopCatalogOffer {
  if (offer.imageUrl) return offer;
  const pool = shopPoolOfferByTemplate(offer.templateId);
  return {
    ...offer,
    imageUrl: pool ? shopImagePath(pool.slug) : dynamicShopTileUrl(offer),
  };
}

/** Rotate at the 8 PM boundary, and repair legacy vaults that lack shop metadata. */
function normalizeShopState(vault: PortalVaultState): boolean {
  let changed = false;
  if (vault.shopMode !== 'custom' && vault.shopMode !== 'auto') {
    vault.shopMode = 'auto';
    changed = true;
  }
  if (!Array.isArray(vault.shopOffers)) {
    vault.shopOffers = [];
    changed = true;
  }
  if (typeof vault.shopCustomName === 'undefined') {
    vault.shopCustomName = null;
    changed = true;
  }
  if (vault.shopMode === 'custom' && vault.shopOffers.length > 0) {
    // Custom shops stay active until the server clears them or the user returns to automatic rotation.
  } else {
    const slot = getShopSlot();
    const counter = Number.isInteger(vault.shopManualCounter) && vault.shopManualCounter >= 0 ? vault.shopManualCounter : 0;
    if (vault.shopSlotKey !== slot.slotKey || vault.shopOffers.length === 0) {
      applyAutoShopSlot(vault, slot, 0);
      changed = true;
    } else if (vault.shopManualCounter !== counter) {
      vault.shopManualCounter = counter;
      changed = true;
    }
  }
  vault.shopOffers = vault.shopOffers.map((offer) => {
    const next = offerWithImage(offer);
    if (next !== offer) changed = true;
    return next;
  });
  if (!vault.shopRotationId) {
    vault.shopRotationId = vault.shopMode === 'custom' ? `custom_${Date.now().toString(36)}` : `rot_${vault.shopSlotKey}_${vault.shopManualCounter}`;
    changed = true;
  }
  if (!vault.shopRotatedAt) {
    vault.shopRotatedAt = new Date().toISOString();
    changed = true;
  }
  return changed;
}

export interface ShopSchedule {
  mode: 'auto' | 'custom';
  rotationId: string;
  customName: string | null;
  rotationHourLocal: number;
  slotKey: string;
  opensAt: string;
  nextRotationAt: string;
  nextRotationLabel: string;
  secondsUntilRotation: number;
  offerCount: number;
  poolSize: number;
}

export function getShopSchedule(vault: PortalVaultState = getVault()): ShopSchedule {
  const slot = getShopSlot();
  return {
    mode: vault.shopMode,
    rotationId: vault.shopRotationId,
    customName: vault.shopCustomName,
    rotationHourLocal: slot.rotationHourLocal,
    slotKey: slot.slotKey,
    opensAt: slot.opensAt,
    nextRotationAt: slot.nextRotationAt,
    nextRotationLabel: new Date(slot.nextRotationAt).toLocaleString('en-US', {
      weekday: 'short',
      month: 'short',
      day: 'numeric',
      hour: 'numeric',
      minute: '2-digit',
    }),
    secondsUntilRotation: slot.secondsUntilRotation,
    offerCount: vault.shopOffers.length,
    poolSize: SHOP_POOL.length,
  };
}

export function getShopPoolOffers(): Array<ShopPoolOffer & { imageUrl: string }> {
  return SHOP_POOL.map((offer) => ({ ...offer, imageUrl: shopImagePath(offer.slug) }));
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
  const match = /^v?(\d{1,2})(?:\.(\d{1,2}))?$/i.exec(trimmed);
  if (!match) return false;
  const major = Number.parseInt(match[1], 10);
  const minor = match[2] === undefined ? 0 : Number.parseInt(match[2], 10);
  return major <= 44 && minor <= 99;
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
  'virtual_machine',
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
  if (v === 'vm' || v === 'virtual_machine' || v === 'virtualmachine' || v === 'virtual' || v === 'vmware' || v === 'virtualbox' || v === 'hyper_v' || v === 'hyperv' || v === 'hyper-v' || v === 'qemu' || v === 'kvm' || v === 'proxmox' || v === 'parallels' || v === 'cloud_vm' || v === 'guest_vm' || v === 'cloud_pc' || v === 'cloud_gaming' || v === 'shadow' || v === 'shadow_pc' || v === 'stim' || v === 'stim_io' || v === 'airgpu' || v === 'paperspace') return 'virtual_machine';
  if (v === 'xbox' || v === 'xbox_dev' || v === 'xbox_one' || v === 'xbox_one_x' || v === 'xbox_one_s' || v === 'xbox_series' || v === 'xbox_series_x' || v === 'xbox_series_s') return 'xbox_dev_mode';
  if (v === 'ps4' || v === 'ps4_pro' || v === 'ps4_slim' || v === 'ps4_fat') return 'ps4_jailbroken';
  if (v === 'ps5' || v === 'ps5_slim' || v === 'ps5_pro') return 'ps5_jailbroken';
  if (v === 'switch' || v === 'nintendo_switch' || v === 'switch_1' || v === 'switch_lite' || v === 'switch_oled' || v === 'switch_2') return 'switch_jailbroken';
  if (v === 'ios' || v === 'ipa' || v === 'iphone' || v === 'ipad' || v === 'ios_ipa') return 'ios_ch1_s3';
  if (v === 'android' || v === 'apk' || v === 'android_apk') return 'android';
  return null;
}

export function applyUnlockAllMax(draft: PortalVaultState): void {
  if (IS_MULTIPLAYER) {
    throw new Error('Unlock All is disabled in the multiplayer edition. Only progression mode is allowed.');
  }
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
  return {
    accountId: 'ProjectR_Offline_Account',
    displayName: 'ProjectRPlayer',
    buildVersion: '44.10',
    progressionMode: IS_MULTIPLAYER ? 'progression' : 'unlock_all',
    vbucks: IS_MULTIPLAYER ? 0 : 1_000_000,
    returnTickets: 3,
    battlePassLevel: IS_MULTIPLAYER ? 1 : 1000,
    xp: IS_MULTIPLAYER ? 0 : 80_000_000,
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
    itemStyles: {},
    ...buildDefaultShopState(),
  };
}

let vaultCache: PortalVaultState | null = null;
let vaultCacheMtimeMs = 0;

function persistVault(vault: PortalVaultState): PortalVaultState {
  vault.updatedAt = new Date().toISOString();
  vaultCache = vault;
  try {
    fs.mkdirSync(VAULT_DIR, { recursive: true });
    // Write a sibling temp file and rename it so readers never see a truncated vault.
    const tmpFile = `${VAULT_FILE}.tmp-${process.pid}-${Date.now()}`;
    fs.writeFileSync(tmpFile, JSON.stringify(vault), 'utf8');
    try {
      fs.renameSync(tmpFile, VAULT_FILE);
    } catch {
      // Some Windows setups cannot replace an open file with rename; copy instead.
      fs.copyFileSync(tmpFile, VAULT_FILE);
      fs.rmSync(tmpFile, { force: true });
    }
    vaultCacheMtimeMs = fs.statSync(VAULT_FILE).mtimeMs;
  } catch (err) {
    console.warn('Could not persist portal_vault.json:', err);
  }
  return vault;
}

function ensureShopLoaded(vault: PortalVaultState): PortalVaultState {
  if (normalizeShopState(vault)) persistVault(vault);
  return vault;
}

export function getVault(): PortalVaultState {
  let stat: ReturnType<typeof fs.statSync>;
  try {
    stat = fs.statSync(VAULT_FILE);
  } catch (err) {
    const code = (err as NodeJS.ErrnoException | undefined)?.code;
    if (code === 'ENOENT') {
      // Only create and persist defaults when the vault file does not exist.
      vaultCache = null;
      vaultCacheMtimeMs = 0;
      return persistVault(createDefaultVault());
    }
    console.warn('Could not stat portal_vault.json; keeping cached vault:', err);
    if (vaultCache) return ensureShopLoaded(vaultCache);
    return createDefaultVault();
  }

  // Reuse the cache only when the file on disk has not changed. The Rust
  // Discord bot writes this same file, so a stale cache would hide its edits.
  if (vaultCache && stat.mtimeMs === vaultCacheMtimeMs) return ensureShopLoaded(vaultCache);

  let parsed: Partial<PortalVaultState>;
  try {
    const value: unknown = JSON.parse(fs.readFileSync(VAULT_FILE, 'utf8'));
    if (!value || typeof value !== 'object' || Array.isArray(value)) {
      throw new Error('vault root must be a JSON object');
    }
    parsed = value as Partial<PortalVaultState>;
  } catch (err) {
    // A truncated write or transient read error must never overwrite the real
    // vault with defaults; serve the last good cache or an in-memory default.
    console.warn('Could not read or parse portal_vault.json; keeping cached vault:', err);
    if (vaultCache) return ensureShopLoaded(vaultCache);
    return createDefaultVault();
  }

  const def = createDefaultVault();
  const legacyShopState = !parsed.shopMode || !parsed.shopSlotKey;
  const merged: PortalVaultState = {
    ...def,
    ...parsed,
    progressionMode: IS_MULTIPLAYER ? 'progression' : (parsed.progressionMode === 'progression' ? 'progression' : def.progressionMode),
    stats: { ...def.stats, ...(parsed.stats || {}) },
    equipped: { ...def.equipped, ...(parsed.equipped || {}) },
    grantedItems: Array.isArray(parsed.grantedItems) && parsed.grantedItems.length > 0
      ? parsed.grantedItems
      : def.grantedItems,
    itemStyles: parsed.itemStyles && typeof parsed.itemStyles === 'object' && !Array.isArray(parsed.itemStyles)
      ? parsed.itemStyles
      : {},
    shopOffers: Array.isArray(parsed.shopOffers) ? parsed.shopOffers : def.shopOffers,
  };
  if (IS_MULTIPLAYER) merged.progressionMode = 'progression';
  vaultCache = merged;
  vaultCacheMtimeMs = stat.mtimeMs;
  if (legacyShopState) {
    // Old vaults used a 24-hour in-memory counter. Move them to the 8 PM slot shop.
    applyAutoShopSlot(merged, getShopSlot(), 0);
    return persistVault(merged);
  }
  return ensureShopLoaded(merged);
}

export function updateVault(
  mutator: (draft: PortalVaultState) => void,
  actor = 'Web Portal',
): PortalVaultState {
  const current = structuredClone(getVault());
  mutator(current);
  if (IS_MULTIPLAYER) current.progressionMode = 'progression';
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

export type StyleAction = 'set' | 'add' | 'remove' | 'reset';

const STYLE_TOKEN_RE = /^[A-Za-z0-9_.-]{1,64}$/;

export function applyItemStyleAction(
  templateId: string,
  action: StyleAction,
  channelRaw?: string,
  optionRaw?: string,
  optionNameRaw?: string,
  actor = 'Web Portal',
): { vault: PortalVaultState; templateId: string; action: StyleAction; channel?: string; option?: string } {
  const cleanTemplate = templateId.trim();
  if (!/^[A-Za-z0-9_]+:[A-Za-z0-9_.-]{1,160}$/.test(cleanTemplate)) {
    throw new Error('Invalid cosmetic template ID.');
  }
  const key = cleanTemplate.toLowerCase();
  if (action === 'reset') {
    const vault = updateVault((v) => {
      delete v.itemStyles[key];
    }, actor);
    return { vault, templateId: cleanTemplate, action };
  }
  const channel = String(channelRaw || '').trim();
  const option = String(optionRaw || '').trim();
  if (!STYLE_TOKEN_RE.test(channel)) {
    throw new Error('Style channel must be 1-64 letters, numbers, dot, dash or underscore.');
  }
  if (!STYLE_TOKEN_RE.test(option)) {
    throw new Error('Style option tag must be 1-64 letters, numbers, dot, dash or underscore.');
  }
  const optionName = String(optionNameRaw || '').trim().slice(0, 80) || undefined;
  const vault = updateVault((v) => {
    if (!v.itemStyles || typeof v.itemStyles !== 'object') v.itemStyles = {};
    const entry = v.itemStyles[key] || {};
    entry.active = { ...(entry.active || {}) };
    entry.owned = { ...(entry.owned || {}) };
    const hidden = new Set((entry.hiddenChannels || []).map((c) => c.toLowerCase()));
    const existing = Array.isArray(entry.owned[channel]) ? [...entry.owned[channel]] : [];
    const has = (tag: string) => existing.some((t) => t.toLowerCase() === tag.toLowerCase());
    if (action === 'set' || action === 'add') {
      if (!has(option)) existing.push(option);
      entry.owned[channel] = existing.slice(0, 64);
      entry.active[channel] = option;
      hidden.delete(channel.toLowerCase());
      if (optionName && optionName.toLowerCase() !== option.toLowerCase() && !existing.some((t) => t.toLowerCase() === optionName.toLowerCase())) {
        // Keep only the tag in owned; display names come from the public catalog.
      }
    } else if (action === 'remove') {
      const remaining = existing.filter((t) => t.toLowerCase() !== option.toLowerCase());
      if (remaining.length > 0) {
        entry.owned[channel] = remaining;
        if ((entry.active[channel] || '').toLowerCase() === option.toLowerCase()) {
          entry.active[channel] = remaining[remaining.length - 1];
        }
      } else {
        delete entry.owned[channel];
        delete entry.active[channel];
        hidden.add(channel.toLowerCase());
      }
    }
    entry.hiddenChannels = [...hidden];
    if (Object.keys(entry.owned).length === 0) {
      delete v.itemStyles[key];
    } else {
      v.itemStyles[key] = entry;
    }
  }, actor);
  return { vault, templateId: cleanTemplate, action, channel, option };
}

export function rotateVaultShop(actor = 'Web Portal'): PortalVaultState {
  const current = getVault();
  const slot = getShopSlot();
  let counter = current.shopMode === 'auto' && Number.isInteger(current.shopManualCounter) && current.shopManualCounter >= 0
    ? current.shopManualCounter
    : 0;
  let offers = buildAutoShopOffers(slot.slotKey, counter);
  if (current.shopMode === 'auto') {
    const previousSignature = current.shopOffers.map((offer) => offer.templateId).join('|');
    let guard = 0;
    while (offers.map((offer) => offer.templateId).join('|') === previousSignature && guard < 32) {
      counter += 1;
      offers = buildAutoShopOffers(slot.slotKey, counter);
      guard += 1;
    }
    if (guard === 32) {
      // Pool exhausted (should not happen): consume the next counter anyway.
      counter += 1;
      offers = buildAutoShopOffers(slot.slotKey, counter);
    }
  }
  return updateVault((v) => {
    v.shopMode = 'auto';
    v.shopCustomName = null;
    v.shopSlotKey = slot.slotKey;
    v.shopManualCounter = counter;
    v.shopRotationId = `rot_${slot.slotKey}_${counter}`;
    v.shopRotatedAt = new Date().toISOString();
    v.shopOffers = offers;
  }, actor);
}

export interface CustomShopItemInput {
  templateId: string;
  title?: string;
  section?: string;
  priceVbucks?: number;
  description?: string;
  category?: string;
  rarity?: string;
}

export interface SaveCustomShopInput {
  name?: string;
  templateIds?: string[];
  customItems?: CustomShopItemInput[];
}

function offerSlug(value: string): string {
  const slug = value
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 40);
  return slug || 'offer';
}

function buildCustomOffer(
  input: CustomShopItemInput,
  offerId: string,
): { offer?: ShopCatalogOffer; error?: string } {
  const templateId = typeof input.templateId === 'string' ? input.templateId.trim() : '';
  if (!templateId || templateId.length > 180 || !TEMPLATE_ID_PATTERN.test(templateId)) {
    return { error: 'Invalid template ID. Use a value like AthenaCharacter:CID_028_Athena_Commando_F_RenegadeRaider.' };
  }
  const pool = shopPoolOfferByTemplate(templateId);
  const titleOverride = typeof input.title === 'string' ? input.title.trim().slice(0, 60) : '';
  const descriptionOverride = typeof input.description === 'string' ? input.description.trim().slice(0, 180) : '';
  const sectionOverride = typeof input.section === 'string' && VALID_SHOP_SECTIONS.includes(input.section.trim() as ShopSection)
    ? (input.section.trim() as ShopSection)
    : null;
  const priceOverride = typeof input.priceVbucks === 'number' && Number.isFinite(input.priceVbucks)
    ? Math.max(0, Math.min(1_000_000, Math.trunc(input.priceVbucks)))
    : null;

  if (pool) {
    const title = titleOverride || pool.title;
    const description = descriptionOverride || pool.description;
    const section = sectionOverride || pool.section;
    const priceVbucks = priceOverride ?? pool.priceVbucks;
    const imageUrl = title === pool.title && section === pool.section && priceVbucks === pool.priceVbucks
      ? shopImagePath(pool.slug)
      : dynamicShopTileUrl({ title, section, rarity: pool.rarity, category: pool.category, priceVbucks, templateId });
    return {
      offer: {
        offerId,
        poolId: pool.slug,
        title,
        description,
        section,
        templateId: pool.templateId,
        category: pool.category,
        rarity: pool.rarity,
        priceVbucks,
        imageUrl,
      },
    };
  }

  const category = (inferCategoryFromTemplateId(templateId) || 'Other') as ShopCategory;
  const rarity = typeof input.rarity === 'string' && VALID_RARITIES.includes(input.rarity as ShopRarity)
    ? (input.rarity as ShopRarity)
    : 'Epic';
  const section = sectionOverride || shopSectionForCategory(category);
  const title = titleOverride || prettifyTemplateName(templateId).slice(0, 60) || templateId.slice(0, 60);
  const description = descriptionOverride || 'Custom shop offer.';
  const priceVbucks = priceOverride ?? 0;
  return {
    offer: {
      offerId,
      title,
      description,
      section,
      templateId,
      category,
      rarity,
      priceVbucks,
      imageUrl: dynamicShopTileUrl({ title, section, rarity, category, priceVbucks, templateId }),
    },
  };
}

export function saveCustomShop(
  input: SaveCustomShopInput,
  actor = 'Web Portal',
): { ok: boolean; error?: string; vault: PortalVaultState } {
  const current = getVault();
  const name = (typeof input.name === 'string' ? input.name.trim().slice(0, 60) : '') || 'Custom Shop';
  const rawEntries: CustomShopItemInput[] = [];
  if (Array.isArray(input.templateIds)) {
    for (const templateId of input.templateIds) {
      if (typeof templateId === 'string') rawEntries.push({ templateId });
    }
  }
  if (Array.isArray(input.customItems)) {
    for (const item of input.customItems) {
      if (item && typeof item === 'object' && !Array.isArray(item)) rawEntries.push(item);
    }
  }
  if (rawEntries.length === 0) {
    return { ok: false, error: 'Add at least one item to the custom shop.', vault: current };
  }
  const seen = new Set<string>();
  const entries: CustomShopItemInput[] = [];
  for (const entry of rawEntries) {
    const key = typeof entry.templateId === 'string' ? entry.templateId.trim().toLowerCase() : '';
    if (!key || seen.has(key)) continue;
    seen.add(key);
    entries.push(entry);
  }
  if (entries.length === 0) {
    return { ok: false, error: 'Add at least one item to the custom shop.', vault: current };
  }
  if (entries.length > MAX_CUSTOM_SHOP_OFFERS) {
    return { ok: false, error: `A custom shop can have up to ${MAX_CUSTOM_SHOP_OFFERS} offers.`, vault: current };
  }
  const stamp = Date.now().toString(36);
  const offers: ShopCatalogOffer[] = [];
  for (let i = 0; i < entries.length; i++) {
    const entry = entries[i];
    const slug = shopPoolOfferByTemplate(entry.templateId.trim())?.slug || offerSlug(entry.title || entry.templateId);
    const result = buildCustomOffer(entry, `custom_${stamp}_${i}_${slug}`);
    if (result.error || !result.offer) {
      return { ok: false, error: result.error || 'Could not build custom offer.', vault: current };
    }
    offers.push(result.offer);
  }
  const vault = updateVault((v) => {
    v.shopMode = 'custom';
    v.shopCustomName = name;
    v.shopRotationId = `custom_${stamp}`;
    v.shopRotatedAt = new Date().toISOString();
    v.shopOffers = offers;
  }, actor);
  return { ok: true, vault };
}

/** Leave custom mode and restore the automatic rotation for the current slot. */
export function clearCustomShop(actor = 'Web Portal'): PortalVaultState {
  const slot = getShopSlot();
  return updateVault((v) => {
    applyAutoShopSlot(v, slot, 0);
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
