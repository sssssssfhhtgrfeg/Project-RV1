// Fetches real Fortnite cosmetic artwork for the curated shop pool and
// composes 640x360 PNG shop tiles (no AI-generated art). Run with:
//   node scripts/fetch-shop-pngs.mjs
import { readFile, mkdir, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import sharp from 'sharp';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const source = await readFile(path.join(root, 'server/shopCatalog.ts'), 'utf8');

const pool = [...source.matchAll(/slug:\s*'([^']+)',\s*title:\s*'([^']+)',[\s\S]*?templateId:\s*'([^']+)',[\s\S]*?rarity:\s*'([^']+)'/g)]
  .map((m) => ({ slug: m[1], title: m[2], templateId: m[3], rarity: m[4] }));

// Slugs where the public Fortnite-API lookup needs an exact item id or another
// official Fortnite image source.
const OVERRIDES = {
  'skull-trooper': { apiId: 'CID_030_Athena_Commando_M_Halloween' },
  'reaper-scythe': { apiName: 'Reaper' },
  'mako-glider': { apiName: 'Mako' },
  'golden-midas-bundle': { apiName: 'Midas' },
  'griddy': { url: 'https://image.fnbr.co/emote/6087ca583eb5564b5d49b29e/icon.png' },
  'air-jordan-1': {
    url: 'https://fortnite.gg/img/items/15510/featured.png?1',
  },
  'golden-wrap': { url: 'https://fortnite.gg/img/items/3123/icon.png?4' }, // real Melty Gold wrap art
  'octane-classic': { url: 'https://fortnite-api.com/images/cosmetics/cars/id_body_octane/large.png' },
};

const RARITY_COLORS = {
  Common: ['#3d4b57', '#1c242c'],
  Uncommon: ['#2f7d4f', '#13271d'],
  Rare: ['#1f6fd1', '#101d3c'],
  Epic: ['#8a2be2', '#24113e'],
  Legendary: ['#e08a1e', '#3a2108'],
  Icon: ['#10a6c4', '#0c2435'],
  Marvel: ['#c62828', '#3a0d0d'],
  Gaming: ['#7b3ff2', '#1d1038'],
};

const UA = { 'User-Agent': 'ProjectR-ShopArt/1.0 (local curated shop tiles)' };

async function fetchBuffer(url, tries = 3) {
  let lastErr;
  for (let i = 0; i < tries; i++) {
    try {
      const res = await fetch(url, { headers: UA, signal: AbortSignal.timeout(25000) });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const buf = Buffer.from(await res.arrayBuffer());
      if (buf.length < 800) throw new Error(`tiny image (${buf.length} bytes)`);
      return buf;
    } catch (err) {
      lastErr = err;
      await new Promise((r) => setTimeout(r, 600 * (i + 1)));
    }
  }
  throw lastErr;
}

async function resolveArt(item) {
  const ov = OVERRIDES[item.slug] || {};
  if (ov.url) return { url: ov.url, buffer: await fetchBuffer(ov.url) };
  const params = new URLSearchParams({ language: 'en' });
  if (ov.apiId) params.set('id', ov.apiId);
  else params.set('name', ov.apiName || item.title.replace(/\s*\([^)]*\)/g, '').replace(' Vault Bundle', '').trim());
  const res = await fetch(`https://fortnite-api.com/v2/cosmetics/br/search?${params}`, { headers: UA, signal: AbortSignal.timeout(25000) });
  if (!res.ok) throw new Error(`Fortnite-API HTTP ${res.status} for ${params}`);
  const json = await res.json();
  const data = json?.data;
  const url = data?.images?.featured || data?.images?.icon || data?.images?.small;
  if (!url) throw new Error(`no art URL for ${item.slug}`);
  return { url, buffer: await fetchBuffer(url), matchedId: data.id, matchedName: data.name };
}

async function compose(item, artBuffer) {
  const [c1, c2] = RARITY_COLORS[item.rarity] || RARITY_COLORS.Common;
  const W = 640;
  const H = 360;
  const bg = Buffer.from(
    `<svg xmlns="http://www.w3.org/2000/svg" width="${W}" height="${H}">
      <defs>
        <radialGradient id="g" cx="50%" cy="38%" r="75%">
          <stop offset="0%" stop-color="${c1}"/>
          <stop offset="100%" stop-color="${c2}"/>
        </radialGradient>
      </defs>
      <rect width="${W}" height="${H}" fill="url(#g)"/>
      <circle cx="320" cy="174" r="150" fill="rgba(255,255,255,0.07)"/>
    </svg>`,
  );
  const art = await sharp(artBuffer)
    .rotate()
    .resize({ width: 440, height: 320, fit: 'contain', background: { r: 0, g: 0, b: 0, alpha: 0 } })
    .png()
    .toBuffer();
  const meta = await sharp(art).metadata();
  const left = Math.round((W - (meta.width || 440)) / 2);
  const top = Math.round((H - (meta.height || 320)) / 2);
  return sharp(bg).composite([{ input: art, left, top }]).png().toBuffer();
}

await mkdir(path.join(root, 'public/shop'), { recursive: true });
await mkdir(path.join(root, 'website/public/shop'), { recursive: true });
const manifest = [];
let failures = 0;
for (const item of pool) {
  try {
    const art = await resolveArt(item);
    const png = await compose(item, art.buffer);
    await writeFile(path.join(root, 'public/shop', `${item.slug}.png`), png);
    await writeFile(path.join(root, 'website/public/shop', `${item.slug}.png`), png);
    manifest.push({ slug: item.slug, title: item.title, source: art.url, matchedId: art.matchedId || null, bytes: png.length });
    console.log(`OK ${item.slug} <- ${art.url}`);
  } catch (err) {
    failures++;
    console.error(`FAIL ${item.slug}: ${err.message}`);
  }
}
await writeFile(path.join(root, 'public/shop/sources.json'), JSON.stringify({ generatedAt: new Date().toISOString(), tiles: manifest }, null, 2) + '\n');
console.log(`\n${manifest.length}/${pool.length} real-art shop tiles generated, ${failures} failed.`);
if (failures > 0) process.exitCode = 1;
