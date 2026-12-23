export type ShopSection = 'Featured' | 'Daily' | 'Curated Bundles';
export type ShopCategory = 'Outfit' | 'Back Bling' | 'Pickaxe' | 'Glider' | 'Emote' | 'Wrap' | 'Kicks' | 'Vehicle' | 'Instrument' | 'Other';
export type ShopRarity = 'Common' | 'Uncommon' | 'Rare' | 'Epic' | 'Legendary' | 'Icon' | 'Marvel' | 'Gaming';

export interface ShopPoolOffer {
  slug: string;
  title: string;
  description: string;
  section: ShopSection;
  templateId: string;
  category: ShopCategory;
  rarity: ShopRarity;
  priceVbucks: number;
}

/** Curated pool used for automatic rotations, the custom-shop builder, and PNG tiles. */
export const SHOP_POOL: ShopPoolOffer[] = [
  {
    slug: 'renegade-raider',
    title: 'Renegade Raider',
    description: 'Classic Season 1 outfit from the vault archive.',
    section: 'Featured',
    templateId: 'AthenaCharacter:CID_028_Athena_Commando_F_RenegadeRaider',
    category: 'Outfit',
    rarity: 'Epic',
    priceVbucks: 1200,
  },
  {
    slug: 'aerial-assault-trooper',
    title: 'Aerial Assault Trooper',
    description: 'Original Chapter 1 Season 1 aviator.',
    section: 'Featured',
    templateId: 'AthenaCharacter:CID_017_Athena_Commando_M',
    category: 'Outfit',
    rarity: 'Rare',
    priceVbucks: 1200,
  },
  {
    slug: 'skull-trooper',
    title: 'Skull Trooper (Purple Glow)',
    description: 'OG Fortnitemares reactive classic.',
    section: 'Featured',
    templateId: 'AthenaCharacter:CID_030_Athena_Commando_M_Halloween',
    category: 'Outfit',
    rarity: 'Epic',
    priceVbucks: 1500,
  },
  {
    slug: 'ghoul-trooper',
    title: 'Ghoul Trooper (Pink Style)',
    description: 'Classic Season 1 Fortnitemares survivor.',
    section: 'Featured',
    templateId: 'AthenaCharacter:CID_029_Athena_Commando_F_Halloween',
    category: 'Outfit',
    rarity: 'Epic',
    priceVbucks: 1500,
  },
  {
    slug: 'black-knight',
    title: 'Black Knight',
    description: 'Season 2 Battle Pass armored defender.',
    section: 'Featured',
    templateId: 'AthenaCharacter:CID_035_Athena_Commando_M_BlackKnight',
    category: 'Outfit',
    rarity: 'Legendary',
    priceVbucks: 1200,
  },
  {
    slug: 'calamity',
    title: 'Calamity',
    description: 'Chapter 1 Season 6 frontier gunslinger.',
    section: 'Featured',
    templateId: 'AthenaCharacter:CID_179_Athena_Commando_F_Western',
    category: 'Outfit',
    rarity: 'Legendary',
    priceVbucks: 1500,
  },
  {
    slug: 'dj-yonder',
    title: 'DJ Yonder',
    description: 'Chapter 1 Season 6 llama DJ outfit.',
    section: 'Featured',
    templateId: 'AthenaCharacter:CID_199_Athena_Commando_M_DJ',
    category: 'Outfit',
    rarity: 'Epic',
    priceVbucks: 1500,
  },
  {
    slug: 'dire',
    title: 'Dire',
    description: 'Chapter 1 Season 6 werewolf hunter.',
    section: 'Featured',
    templateId: 'AthenaCharacter:CID_216_Athena_Commando_M_Wolf',
    category: 'Outfit',
    rarity: 'Legendary',
    priceVbucks: 2000,
  },
  {
    slug: 'star-wand',
    title: 'Star Wand',
    description: 'Fan-favorite competitive harvesting tool.',
    section: 'Daily',
    templateId: 'AthenaPickaxe:Pickaxe_ID_178_StarWand',
    category: 'Pickaxe',
    rarity: 'Rare',
    priceVbucks: 800,
  },
  {
    slug: 'reaper-scythe',
    title: 'Reaper Scythe',
    description: 'Chapter 1 spooky harvesting scythe.',
    section: 'Daily',
    templateId: 'AthenaPickaxe:HalloweenScythe',
    category: 'Pickaxe',
    rarity: 'Rare',
    priceVbucks: 800,
  },
  {
    slug: 'griddy',
    title: 'Griddy',
    description: 'Icon Series traversal emote.',
    section: 'Daily',
    templateId: 'AthenaDance:EID_Griddy',
    category: 'Emote',
    rarity: 'Icon',
    priceVbucks: 500,
  },
  {
    slug: 'air-jordan-1',
    title: 'Air Jordan 1 High OG (Kicks)',
    description: 'Backported v31.40 Kicks compatible across seasons.',
    section: 'Daily',
    templateId: 'CosmeticShoes:Shoes_AirJordan1_Chicago',
    category: 'Kicks',
    rarity: 'Epic',
    priceVbucks: 1000,
  },
  {
    slug: 'ice-breaker',
    title: 'Ice Breaker',
    description: 'Frozen harvesting pickaxe with a cool swing.',
    section: 'Daily',
    templateId: 'AthenaPickaxe:Pickaxe_ID_095_IcePick',
    category: 'Pickaxe',
    rarity: 'Rare',
    priceVbucks: 800,
  },
  {
    slug: 'mako-glider',
    title: 'Mako Glider',
    description: 'Shark-shaped classic glider.',
    section: 'Daily',
    templateId: 'AthenaGlider:Glider_ID_001_Shark',
    category: 'Glider',
    rarity: 'Rare',
    priceVbucks: 800,
  },
  {
    slug: 'orange-justice',
    title: 'Orange Justice',
    description: 'Season 4 Battle Pass dance emote.',
    section: 'Daily',
    templateId: 'AthenaDance:EID_OrangeJustice',
    category: 'Emote',
    rarity: 'Rare',
    priceVbucks: 500,
  },
  {
    slug: 'golden-wrap',
    title: 'Golden Wrap',
    description: 'Polished gold weapon wrap.',
    section: 'Daily',
    templateId: 'AthenaItemWrap:Wrap_042_Gold',
    category: 'Wrap',
    rarity: 'Rare',
    priceVbucks: 300,
  },
  {
    slug: 'black-shield',
    title: 'Black Shield',
    description: 'Season 2 Black Knight back bling.',
    section: 'Daily',
    templateId: 'AthenaBackpack:BID_004_BlackKnight',
    category: 'Back Bling',
    rarity: 'Legendary',
    priceVbucks: 1200,
  },
  {
    slug: 'octane-classic',
    title: 'Octane Classic',
    description: 'Rocket Racing and Battle Royale vehicle body.',
    section: 'Daily',
    templateId: 'VehicleCosmetics_Body:CarBody_Octane_Classic',
    category: 'Vehicle',
    rarity: 'Epic',
    priceVbucks: 1200,
  },
  {
    slug: 'travis-scott',
    title: 'Travis Scott',
    description: 'Astronomical live event Icon Series outfit.',
    section: 'Curated Bundles',
    templateId: 'AthenaCharacter:CID_703_Athena_Commando_M_Cyclone',
    category: 'Outfit',
    rarity: 'Icon',
    priceVbucks: 1500,
  },
  {
    slug: 'golden-midas-bundle',
    title: 'Golden Midas Vault Bundle',
    description: 'Solid Gold Chapter 2 Season 2 mastermind.',
    section: 'Curated Bundles',
    templateId: 'AthenaCharacter:CID_690_Athena_Commando_M_Midas_Gold',
    category: 'Outfit',
    rarity: 'Legendary',
    priceVbucks: 2000,
  },
  {
    slug: 'spider-man-zero',
    title: 'Spider-Man (Zero)',
    description: 'Zero Point Marvel crossover outfit.',
    section: 'Curated Bundles',
    templateId: 'AthenaCharacter:CID_A_406_Athena_Commando_M_WebHead',
    category: 'Outfit',
    rarity: 'Marvel',
    priceVbucks: 1500,
  },
  {
    slug: 'master-chief',
    title: 'Master Chief (Matte Black)',
    description: 'Gaming Legends UNSC Spartan.',
    section: 'Curated Bundles',
    templateId: 'AthenaCharacter:CID_971_Athena_Commando_M_Jupiter',
    category: 'Outfit',
    rarity: 'Gaming',
    priceVbucks: 1500,
  },
  {
    slug: 'raven',
    title: 'Raven',
    description: 'Chapter 1 Season 4 legendary outfit.',
    section: 'Curated Bundles',
    templateId: 'AthenaCharacter:CID_175_Athena_Commando_M_Raven',
    category: 'Outfit',
    rarity: 'Legendary',
    priceVbucks: 1500,
  },
  {
    slug: 'peely',
    title: 'Peely',
    description: 'Chapter 1 Season 8 banana agent.',
    section: 'Curated Bundles',
    templateId: 'AthenaCharacter:CID_309_Athena_Commando_M_Banana',
    category: 'Outfit',
    rarity: 'Legendary',
    priceVbucks: 1500,
  },
];

export const SHOP_POOL_BY_TEMPLATE = new Map<string, ShopPoolOffer>(
  SHOP_POOL.map((offer) => [offer.templateId.toLowerCase(), offer]),
);

export function shopPoolOfferByTemplate(templateId: string): ShopPoolOffer | undefined {
  return SHOP_POOL_BY_TEMPLATE.get(templateId.trim().toLowerCase());
}

export function shopImagePath(slug: string): string {
  return `/shop/${slug}.png`;
}

/** Stable FNV-1a hash so the same shop slot always gets the same shop. */
export function hashSeed(value: string): number {
  let hash = 0x811c9dc5;
  for (let i = 0; i < value.length; i++) {
    hash ^= value.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193);
  }
  return hash >>> 0;
}

/** Small deterministic PRNG (mulberry32). */
export function seededRandom(seed: number): () => number {
  let state = seed >>> 0;
  return () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let t = state;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

export function seededShuffle<T>(items: T[], random: () => number): T[] {
  const copy = [...items];
  for (let i = copy.length - 1; i > 0; i--) {
    const j = Math.floor(random() * (i + 1));
    [copy[i], copy[j]] = [copy[j], copy[i]];
  }
  return copy;
}

export function shopSectionForCategory(category: ShopCategory): ShopSection {
  if (category === 'Pickaxe' || category === 'Emote' || category === 'Kicks' || category === 'Glider' || category === 'Back Bling' || category === 'Wrap' || category === 'Vehicle') {
    return 'Daily';
  }
  return 'Featured';
}
