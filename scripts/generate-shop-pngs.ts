import fs from 'node:fs';
import path from 'node:path';
import { SHOP_POOL } from '../server/shopCatalog.ts';
import { renderShopTilePng } from '../server/shopImage.ts';

const targets = [
  path.resolve(process.cwd(), 'public', 'shop'),
  path.resolve(process.cwd(), 'website', 'public', 'shop'),
];

for (const dir of targets) {
  fs.mkdirSync(dir, { recursive: true });
}

let written = 0;
for (const offer of SHOP_POOL) {
  const png = await renderShopTilePng({
    title: offer.title,
    section: offer.section,
    rarity: offer.rarity,
    category: offer.category,
    priceVbucks: offer.priceVbucks,
    templateId: offer.templateId,
  });
  for (const dir of targets) {
    fs.writeFileSync(path.join(dir, `${offer.slug}.png`), png);
  }
  written += 1;
  console.log(`wrote ${offer.slug}.png (${png.length} bytes)`);
}
console.log(`Generated ${written} shop PNGs in ${targets.length} folders.`);
