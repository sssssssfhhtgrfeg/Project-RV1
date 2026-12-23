import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import type { ShopCategory, ShopRarity, ShopSection } from './shopCatalog.ts';

export interface ShopTileOptions {
  title: string;
  section: ShopSection | string;
  rarity: ShopRarity | string;
  category: ShopCategory | string;
  priceVbucks: number;
  templateId?: string;
}

const FONT_DIR = path.resolve(process.cwd(), 'assets', 'fonts');
const FONT_FILE = path.join(FONT_DIR, 'Hack-Regular.ttf');

function ensureShopFontConfig(): void {
  if (process.env.FONTCONFIG_FILE) return;
  if (!fs.existsSync(FONT_FILE)) return;
  try {
    const tmp = os.tmpdir();
    const cacheDir = path.join(tmp, 'projectr-shop-font-cache');
    fs.mkdirSync(cacheDir, { recursive: true });
    const confPath = path.join(tmp, 'projectr-shop-fonts.conf');
    const xml = `<?xml version="1.0"?>\n<!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd">\n<fontconfig>\n  <dir>${FONT_DIR.replace(/&/g, '&amp;').replace(/</g, '&lt;')}</dir>\n  <cachedir>${cacheDir.replace(/&/g, '&amp;').replace(/</g, '&lt;')}</cachedir>\n</fontconfig>\n`;
    fs.writeFileSync(confPath, xml, 'utf8');
    process.env.FONTCONFIG_FILE = confPath;
  } catch {
    // Fall back to system fonts when the temp folder is not writable.
  }
}

ensureShopFontConfig();

const RARITY_THEMES: Record<string, { from: string; to: string; accent: string; label: string }> = {
  Common: { from: '#2b303a', to: '#6b7280', accent: '#e5e7eb', label: '#e5e7eb' },
  Uncommon: { from: '#0d3520', to: '#1f9d55', accent: '#b7f5ce', label: '#b7f5ce' },
  Rare: { from: '#0b2a56', to: '#2489e0', accent: '#9fd8ff', label: '#9fd8ff' },
  Epic: { from: '#2a185e', to: '#7b3fd4', accent: '#d6b4ff', label: '#d6b4ff' },
  Legendary: { from: '#3a2607', to: '#d17a16', accent: '#ffd166', label: '#ffd166' },
  Icon: { from: '#35104f', to: '#d62a8c', accent: '#ffb3dd', label: '#ffb3dd' },
  Marvel: { from: '#420d0d', to: '#d32f2f', accent: '#ffb3a8', label: '#ffb3a8' },
  Gaming: { from: '#0d2f27', to: '#12a374', accent: '#a7ffd9', label: '#a7ffd9' },
};

const SECTION_LABELS: Record<string, string> = {
  Featured: 'FEATURED',
  Daily: 'DAILY',
  'Curated Bundles': 'CURATED BUNDLE',
  Weekly: 'WEEKLY',
  Seasonal: 'SEASONAL',
};

function escapeXml(value: string): string {
  return value
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&apos;');
}

function cleanText(value: unknown, maxLength: number, fallback: string): string {
  const text = String(value ?? '')
    .replace(/[\u0000-\u001f\u007f]/g, ' ')
    .replace(/\s+/g, ' ')
    .trim();
  return (text || fallback).slice(0, maxLength);
}

function wrapTitle(title: string, maxChars = 20): string[] {
  const words = title.split(' ');
  const lines: string[] = [];
  let current = '';
  for (const word of words) {
    const candidate = current ? `${current} ${word}` : word;
    if (candidate.length <= maxChars) {
      current = candidate;
      continue;
    }
    if (current) lines.push(current);
    current = word.length > maxChars ? `${word.slice(0, maxChars - 3)}...` : word;
    if (lines.length === 2) break;
  }
  if (current && lines.length < 2) lines.push(current);
  if (lines.length === 0) lines.push(title.slice(0, maxChars));
  if (lines.length === 2 && words.join(' ').length > lines.join(' ').length + 2) {
    lines[1] = `${lines[1].slice(0, Math.max(0, maxChars - 3)).trimEnd()}...`;
  }
  return lines;
}

function glyphSvg(category: string): string {
  switch (category) {
    case 'Outfit':
      return '<circle cx="0" cy="-42" r="26"/><path d="M-62 66 L-42 -8 Q-24 -30 0 -30 Q24 -30 42 -8 L62 66 Z"/>';
    case 'Pickaxe':
      return '<g transform="rotate(-32)"><rect x="-9" y="-6" width="18" height="116" rx="7"/><path d="M-76 -26 Q-4 -92 76 -26 Q22 -50 0 -48 Q-22 -50 -76 -26 Z"/></g>';
    case 'Emote':
    case 'Instrument':
      return '<rect x="-8" y="-58" width="16" height="104" rx="6"/><path d="M8 -58 L50 -72 L50 -42 L8 -28 Z"/><ellipse cx="-30" cy="58" rx="34" ry="24"/>';
    case 'Kicks':
      return '<path d="M-76 22 Q-52 10 -30 22 L-12 -22 Q8 -44 26 -34 L36 -8 Q62 0 78 24 L78 46 L-76 46 Z"/>';
    case 'Glider':
      return '<path d="M-86 16 L86 -58 L44 6 L78 22 L4 36 L14 78 Z"/>';
    case 'Back Bling':
      return '<path d="M0 -76 L68 -46 L60 22 Q46 60 0 84 Q-46 60 -60 22 L-68 -46 Z"/><path d="M0 -44 L38 -28 L34 12 Q26 36 0 50 Q-26 36 -34 12 L-38 -28 Z" fill="rgba(0,0,0,0.22)"/>';
    case 'Wrap':
      return '<path fill="none" stroke="#ffffff" stroke-width="22" stroke-linecap="round" d="M-62 8 A62 62 0 1 1 30 58 A44 44 0 1 1 14 -28 A26 26 0 1 1 -4 24"/>';
    case 'Vehicle':
      return '<path d="M-84 26 L-68 -2 Q-56 -16 -38 -20 L-18 -54 L26 -54 L50 -20 Q74 -12 84 10 L84 36 L-84 36 Z"/><circle cx="-44" cy="38" r="22"/><circle cx="48" cy="38" r="22"/>';
    default:
      return '<path d="M0 -78 L22 -24 L80 -22 L34 12 L50 68 L0 36 L-50 68 L-34 12 L-80 -22 L-22 -24 Z"/>';
  }
}

export function renderShopTileSvg(options: ShopTileOptions): string {
  const title = cleanText(options.title, 64, 'Shop Offer');
  const sectionRaw = String(options.section ?? '').trim();
  const section = SECTION_LABELS[sectionRaw] ? sectionRaw : 'Featured';
  const rarityRaw = String(options.rarity ?? '').trim();
  const rarity = RARITY_THEMES[rarityRaw] ? rarityRaw : 'Epic';
  const category = cleanText(options.category, 24, 'Other');
  const price = Math.max(0, Math.min(1_000_000, Math.trunc(Number(options.priceVbucks) || 0)));
  const theme = RARITY_THEMES[rarity]!;
  const lines = wrapTitle(title, 20).map(escapeXml);
  const titleSize = lines.length > 1 ? 40 : 46;
  const titleStartY = lines.length > 1 ? 212 : 246;
  const sectionLabel = (SECTION_LABELS[section] || 'FEATURED').toUpperCase();
  const badgeWidth = Math.max(86, sectionLabel.length * 8.6 + 26);
  const priceText = `${price.toLocaleString('en-US')} V-BUCKS`;
  const accent = theme.accent;

  return `<svg xmlns="http://www.w3.org/2000/svg" width="640" height="360" viewBox="0 0 640 360">
  <defs>
    <linearGradient id="bg" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="${theme.from}"/>
      <stop offset="1" stop-color="${theme.to}"/>
    </linearGradient>
    <linearGradient id="fade" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#05070c" stop-opacity="0"/>
      <stop offset="1" stop-color="#05070c" stop-opacity="0.72"/>
    </linearGradient>
    <radialGradient id="glow" cx="0.5" cy="0.5" r="0.5">
      <stop offset="0" stop-color="${accent}" stop-opacity="0.3"/>
      <stop offset="1" stop-color="${accent}" stop-opacity="0"/>
    </radialGradient>
  </defs>
  <rect width="640" height="360" fill="url(#bg)"/>
  <circle cx="548" cy="92" r="190" fill="#ffffff" opacity="0.06"/>
  <circle cx="548" cy="92" r="128" fill="url(#glow)"/>
  <g opacity="0.07">
    <path d="M-40 360 L260 0 L360 0 L60 360 Z" fill="#ffffff"/>
    <path d="M120 360 L420 0 L464 0 L164 360 Z" fill="#ffffff"/>
  </g>
  <rect y="210" width="640" height="150" fill="url(#fade)"/>
  <rect x="0" y="0" width="640" height="5" fill="${accent}"/>
  <text x="34" y="48" font-family="Hack" font-size="15" fill="#ffffff" fill-opacity="0.82" letter-spacing="2">PROJECT R // ITEM SHOP</text>
  <rect x="488" y="26" width="122" height="30" rx="15" fill="#05070c" fill-opacity="0.45"/>
  <text x="549" y="46" text-anchor="middle" font-family="Hack" font-size="13" fill="${theme.label}">${escapeXml(rarity.toUpperCase())}</text>
  <g transform="translate(472 176) scale(1.18)" fill="#ffffff" fill-opacity="0.16" stroke="#ffffff" stroke-opacity="0.16">
    ${glyphSvg(category)}
  </g>
  <rect x="34" y="64" width="${badgeWidth}" height="28" rx="14" fill="#05070c" fill-opacity="0.5" stroke="${accent}" stroke-opacity="0.55"/>
  <text x="47" y="83" font-family="Hack" font-size="13" fill="${accent}" letter-spacing="1">${escapeXml(sectionLabel)}</text>
  <text x="${48 + badgeWidth}" y="83" font-family="Hack" font-size="13" fill="#ffffff" fill-opacity="0.72">${escapeXml(category.toUpperCase())}</text>
  <text x="34" y="${titleStartY}" font-family="Hack" font-size="${titleSize}" fill="#ffffff">${lines[0]}</text>
  ${lines[1] ? `<text x="34" y="${titleStartY + 50}" font-family="Hack" font-size="${titleSize}" fill="#ffffff">${lines[1]}</text>` : ''}
  <text x="34" y="328" font-family="Hack" font-size="22" fill="${accent}" letter-spacing="1">${escapeXml(priceText)}</text>
</svg>`;
}

let sharpModule: Promise<typeof import('sharp')> | null = null;

async function loadSharp(): Promise<typeof import('sharp')> {
  if (!sharpModule) sharpModule = import('sharp');
  return sharpModule;
}

const TILE_PNG_CACHE_LIMIT = 128;
const tilePngCache = new Map<string, Buffer>();

/** Render a shop tile PNG. Results are cached in a bounded LRU keyed by all inputs. */
export async function renderShopTilePng(options: ShopTileOptions): Promise<Buffer> {
  const key = JSON.stringify([
    options.title,
    options.section,
    options.rarity,
    options.category,
    options.priceVbucks,
    options.templateId ?? '',
  ]);
  const cached = tilePngCache.get(key);
  if (cached) {
    tilePngCache.delete(key);
    tilePngCache.set(key, cached);
    return cached;
  }
  const svg = renderShopTileSvg(options);
  const { default: sharp } = await loadSharp();
  const png = await sharp(Buffer.from(svg, 'utf8')).png({ compressionLevel: 6 }).toBuffer();
  tilePngCache.set(key, png);
  while (tilePngCache.size > TILE_PNG_CACHE_LIMIT) {
    const oldest = tilePngCache.keys().next().value as string | undefined;
    if (oldest === undefined) break;
    tilePngCache.delete(oldest);
  }
  return png;
}
