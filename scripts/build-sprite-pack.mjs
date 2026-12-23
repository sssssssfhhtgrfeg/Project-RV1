#!/usr/bin/env node
// Build ProjectR-Released-Sprites.zip from config/released-sprites.json.
// Standalone: uses only Node built-ins and the system `zip` command.
// Usage:
//   node scripts/build-sprite-pack.mjs --out dist/ProjectR-Released-Sprites.zip
//   node scripts/build-sprite-pack.mjs --from-cache cache/cosmetics/icons --limit 20 --out /tmp/small.zip
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const args = process.argv.slice(2);
function arg(name, fallback) {
  const i = args.indexOf(name);
  return i >= 0 && args[i + 1] ? args[i + 1] : fallback;
}
const manifestPath = path.resolve(arg('--manifest', path.join(ROOT, 'config', 'released-sprites.json')));
const outZip = path.resolve(arg('--out', path.join(ROOT, 'dist', 'ProjectR-Released-Sprites.zip')));
const fromCache = arg('--from-cache', '');
const limit = Number(arg('--limit', '0')) || 0;
const concurrency = Math.max(1, Math.min(32, Number(arg('--concurrency', '16')) || 16));

function safeFile(id) {
  return id.toLowerCase().replace(/[^a-z0-9_-]/g, '_').slice(0, 90) + '.png';
}

const manifest = JSON.parse(fs.readFileSync(manifestPath, 'utf8'));
let items = Array.isArray(manifest.items) ? manifest.items : [];
if (limit > 0) items = items.slice(0, limit);
if (items.length === 0) {
  console.error('No released sprite items in manifest.');
  process.exit(1);
}

const stage = fs.mkdtempSync(path.join(os.tmpdir(), 'projectr-sprites-'));
const iconsDir = path.join(stage, 'icons');
fs.mkdirSync(iconsDir, { recursive: true });
fs.copyFileSync(manifestPath, path.join(stage, 'released-sprites.json'));

let fromCacheCount = 0;
let downloaded = 0;
let failed = 0;
const failures = [];

async function fetchOne(item) {
  const file = safeFile(item.id);
  const dest = path.join(iconsDir, file);
  if (fs.existsSync(dest) && fs.statSync(dest).size > 100) return;
  if (fromCache) {
    const cached = path.join(fromCache, file);
    if (fs.existsSync(cached) && fs.statSync(cached).size > 100) {
      fs.copyFileSync(cached, dest);
      fromCacheCount += 1;
      return;
    }
  }
  for (let attempt = 1; attempt <= 3; attempt += 1) {
    try {
      const res = await fetch(item.iconUrl, { headers: { 'User-Agent': 'Project-R-Sprite-Pack/1.0' } });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const buf = Buffer.from(await res.arrayBuffer());
      if (buf.length < 100) throw new Error('empty image');
      fs.writeFileSync(dest, buf);
      downloaded += 1;
      return;
    } catch (err) {
      if (attempt === 3) {
        failed += 1;
        failures.push(`${item.id}: ${err instanceof Error ? err.message : String(err)}`);
      } else {
        await new Promise((r) => setTimeout(r, 250 * attempt));
      }
    }
  }
}

let next = 0;
async function worker() {
  while (next < items.length) {
    const item = items[next];
    next += 1;
    await fetchOne(item);
    const done = fromCacheCount + downloaded + failed;
    if (done % 1000 === 0 || done === items.length) {
      console.log(`sprites ${done}/${items.length} (cache ${fromCacheCount}, download ${downloaded}, failed ${failed})`);
    }
  }
}
await Promise.all(Array.from({ length: concurrency }, () => worker()));

if (failures.length > 0) {
  console.error(`WARN: ${failures.length} sprites failed; pack will contain ${items.length - failures.length}/${items.length}.`);
  console.error(failures.slice(0, 10).join('\n'));
  if (failed === items.length) {
    fs.rmSync(stage, { recursive: true, force: true });
    process.exit(1);
  }
}

fs.mkdirSync(path.dirname(outZip), { recursive: true });
fs.rmSync(outZip, { force: true });
const zip = spawnSync('zip', ['-q', '-r', outZip, 'icons', 'released-sprites.json'], { cwd: stage, stdio: 'inherit' });
if (zip.status !== 0) {
  console.error('zip command failed. Install zip and try again.');
  fs.rmSync(stage, { recursive: true, force: true });
  process.exit(zip.status || 1);
}
const sizeMb = (fs.statSync(outZip).size / (1024 * 1024)).toFixed(1);
console.log(`Built ${outZip} (${sizeMb} MB, ${items.length - failed}/${items.length} released sprites).`);
if (failed > 0) {
  console.error(`Partial sprite pack: ${failed} failed downloads.`);
  process.exitCode = 2;
}
fs.rmSync(stage, { recursive: true, force: true });
