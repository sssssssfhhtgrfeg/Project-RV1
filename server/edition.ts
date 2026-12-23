import path from 'node:path';

export type ProjectEdition = 'offline' | 'multiplayer';

export const PROJECT_EDITION: ProjectEdition =
  String(process.env.PROJECTR_EDITION || '').trim().toLowerCase() === 'multiplayer' ? 'multiplayer' : 'offline';

export const IS_MULTIPLAYER = PROJECT_EDITION === 'multiplayer';

const ROOT = process.cwd();

/** Data folder. Multiplayer always uses its own folder so nothing mixes with offline saves. */
export function dataDir(): string {
  if (IS_MULTIPLAYER) {
    return path.resolve(ROOT, process.env.PROJECTR_MULTIPLAYER_DATA_DIR || 'multiplayer_data');
  }
  return path.resolve(ROOT, 'ProjectR_Data');
}

export function dataPath(...parts: string[]): string {
  return path.join(dataDir(), ...parts);
}

export function cosmeticsCacheDir(): string {
  if (IS_MULTIPLAYER) return dataPath('cosmetics_cache');
  return path.resolve(ROOT, 'cache', 'cosmetics');
}

export function cosmeticsMetaPath(): string {
  return path.join(cosmeticsCacheDir(), 'metadata_index.json');
}

export function athenaExportPath(): string {
  return dataPath('athena.json');
}
