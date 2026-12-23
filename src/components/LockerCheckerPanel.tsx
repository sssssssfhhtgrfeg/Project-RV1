import React, { useEffect, useState } from 'react';
import { Download, Image as ImageIcon, RefreshCw, Sparkles, Upload } from 'lucide-react';

interface CacheStats {
  metadataCached: boolean;
  metadataCount: number;
  releasedCount?: number;
  unreleasedExcluded?: number;
  iconFilesCached: number;
  fetchedAt: string | null;
}

interface AccountStatsSnapshot {
  buildVersion: string;
  progressionMode: string;
  vbucks: number;
  returnTickets: number;
  battlePassLevel: number;
  xp: number;
  wins: number;
  eliminations: number;
  matchesPlayed: number;
  stwPowerLevel: number;
  solidGoldPeelyPercent: number;
  scratched8BallPercent: number;
}

interface LockerRenderSummary {
  displayName: string;
  sourceLabel: string;
  accountLevel: number;
  battleStars: number;
  totalItems: number;
  displayedItems: number;
  unreleasedExcluded?: number;
  totalValueVbucks: number;
  counts: {
    outfits: number;
    backBlings: number;
    pickaxes: number;
    gliders: number;
    emotes: number;
    wraps: number;
    kicks?: number;
    vehicles?: number;
    jamTracks?: number;
    extras?: number;
    exclusives: number;
  };
  width: number;
  height: number;
  bytes: number;
  mimeType: string;
  filename: string;
  elapsedMs: number;
  cacheHits: number;
  cacheMisses: number;
  warnings: string[];
}

export function LockerCheckerPanel() {
  const [source, setSource] = useState<'account' | 'fortnite_gg' | 'athena_json'>('account');
  const [target, setTarget] = useState('');
  const [athenaText, setAthenaText] = useState('');
  const [theme, setTheme] = useState<'ak47' | 'fortnite_gg'>('ak47');
  const [category, setCategory] = useState('all');
  const [sort, setSort] = useState('rarity');
  const [exclusivesOnly, setExclusivesOnly] = useState(false);
  const [displayName, setDisplayName] = useState('');
  const [rendering, setRendering] = useState(false);
  const [warming, setWarming] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [summary, setSummary] = useState<LockerRenderSummary | null>(null);
  const [accountStats, setAccountStats] = useState<AccountStatsSnapshot | null>(null);
  const [imageDataUrl, setImageDataUrl] = useState<string | null>(null);
  const [cacheStats, setCacheStats] = useState<CacheStats | null>(null);

  const fetchCacheStatus = async () => {
    try {
      const resp = await fetch('/api/locker/cache-status');
      if (resp.ok) {
        const json = (await resp.json()) as { cache?: CacheStats };
        if (json.cache) setCacheStats(json.cache);
      }
    } catch {
      // Ignore transient errors
    }
  };

  useEffect(() => {
    void fetchCacheStatus();
  }, []);

  const handleFileUpload = (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    const reader = new FileReader();
    reader.onload = () => {
      if (typeof reader.result === 'string') {
        setAthenaText(reader.result);
        setSource('athena_json');
      }
    };
    reader.readAsText(file);
  };

  const handleWarmCache = async () => {
    setWarming(true);
    setError(null);
    try {
      let guard = 0;
      let lastWarm: { attempted?: number; cached?: number; failed?: number; remaining?: number; totalReleased?: number; iconFilesCached?: number; stalled?: boolean } | null = null;
      do {
        const resp = await fetch('/api/locker/cache-warm', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ sprites: 250 }),
        });
        const json = (await resp.json()) as {
          ok?: boolean;
          cache?: CacheStats;
          warm?: { attempted?: number; cached?: number; failed?: number; remaining?: number; totalReleased?: number; iconFilesCached?: number; stalled?: boolean };
          error?: string;
        };
        if (!resp.ok || !json.ok) {
          setError(json.error || 'Failed to refresh cosmetic cache.');
          break;
        }
        if (json.cache) setCacheStats(json.cache);
        lastWarm = json.warm || null;
        guard += 1;
      } while (lastWarm && (lastWarm.remaining || 0) > 0 && !lastWarm.stalled && guard < 120);
      if (lastWarm && (lastWarm.remaining || 0) > 0) {
        setError(`Sprite cache is partial: ${lastWarm.iconFilesCached || 0} cached, ${lastWarm.remaining || 0} remaining. Click Sync again to resume.`);
      }
    } catch {
      setError('Could not reach backend cache endpoint.');
    } finally {
      setWarming(false);
    }
  };

  const handleGenerate = async () => {
    setRendering(true);
    setError(null);
    try {
      const resp = await fetch('/api/locker/render', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          source,
          target: source === 'fortnite_gg' ? target : undefined,
          athenaJson: source === 'athena_json' ? athenaText : undefined,
          theme,
          category,
          sort,
          exclusivesOnly,
          displayName: displayName.trim() || undefined,
        }),
      });
      const json = (await resp.json().catch(() => ({}))) as {
        ok?: boolean;
        error?: string;
        summary?: LockerRenderSummary;
        accountStats?: AccountStatsSnapshot;
        imageDataUrl?: string;
      };
      if (!resp.ok || !json.ok || !json.imageDataUrl || !json.summary) {
        setError(json.error || `Failed to generate locker image (HTTP ${resp.status}).`);
        return;
      }
      setSummary(json.summary);
      setAccountStats(json.accountStats || null);
      setImageDataUrl(json.imageDataUrl);
      void fetchCacheStatus();
    } catch {
      setError('Could not reach /api/locker/render.');
    } finally {
      setRendering(false);
    }
  };

  return (
    <div className="pr-card overflow-hidden">
      <div className="px-5 py-4 border-b border-white/[0.06] flex flex-col md:flex-row md:items-center justify-between gap-3">
        <div>
          <h3 className="text-base font-semibold text-white flex items-center gap-2">
            <ImageIcon className="w-4 h-4 text-white" />
            AK47 × Fortnite.gg Locker Image Generator
          </h3>
          <p className="text-xs text-zinc-400 mt-0.5">
            Generates a high-resolution locker collage PNG/WebP from your Account Vault, Fortnite.gg ID/URL, or Epic MCP{' '}
            <span className="font-mono text-zinc-300">athena.json</span>. Also available in Discord via{' '}
            <span className="font-mono text-zinc-200">/locker</span>.
          </p>
        </div>
        <div className="flex items-center gap-2 text-xs shrink-0">
          {cacheStats ? (
            <span className="font-mono text-zinc-400">
              {(cacheStats.releasedCount ?? cacheStats.metadataCount).toLocaleString()} released • {cacheStats.unreleasedExcluded ?? 0} unreleased excluded • {cacheStats.iconFilesCached.toLocaleString()} sprites cached
            </span>
          ) : null}
          <button
            type="button"
            disabled={warming}
            onClick={() => void handleWarmCache()}
            className="pr-btn pr-btn-ghost"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${warming ? 'animate-spin' : ''}`} />
            {warming ? 'Syncing Sprites…' : 'Sync Metadata + Sprites'}
          </button>
        </div>
      </div>

      <div className="p-5 space-y-4">
        <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-5 gap-3 text-xs">
          <label className="space-y-1">
            <span className="text-zinc-400 block">Source</span>
            <select
              value={source}
              onChange={(e) => setSource(e.target.value as 'account' | 'fortnite_gg' | 'athena_json')}
              className="pr-input w-full text-white"
            >
              <option value="account">Account Vault</option>
              <option value="fortnite_gg">Fortnite.gg ID / URL</option>
              <option value="athena_json">Epic MCP / athena.json</option>
            </select>
          </label>

          <label className="space-y-1">
            <span className="text-zinc-400 block">Theme</span>
            <select
              value={theme}
              onChange={(e) => setTheme(e.target.value as 'ak47' | 'fortnite_gg')}
              className="pr-input w-full text-white"
            >
              <option value="ak47">AK47 (1:1)</option>
              <option value="fortnite_gg">Fortnite.gg Grid</option>
            </select>
          </label>

          <label className="space-y-1">
            <span className="text-zinc-400 block">Category</span>
            <select
              value={category}
              onChange={(e) => setCategory(e.target.value)}
              className="pr-input w-full text-white"
            >
              <option value="all">All (AK47 Order)</option>
              <option value="exclusives">Exclusives</option>
              <option value="outfits">Outfits</option>
              <option value="back_blings">Back Blings</option>
              <option value="pickaxes">Pickaxes</option>
              <option value="gliders">Gliders</option>
              <option value="emotes">Emotes</option>
              <option value="wraps">Wraps</option>
              <option value="kicks">Kicks</option>
              <option value="vehicles">Vehicles</option>
              <option value="jam_tracks">Jam Tracks</option>
              <option value="instruments">Instruments</option>
              <option value="extras">Extras (Sprays / Kits / Contrails)</option>
            </select>
          </label>

          <label className="space-y-1">
            <span className="text-zinc-400 block">Sort Order</span>
            <select
              value={sort}
              onChange={(e) => setSort(e.target.value)}
              className="pr-input w-full text-white"
            >
              <option value="rarity">Rarity / Series</option>
              <option value="price">Price (V-Bucks)</option>
              <option value="season">Season</option>
              <option value="alphabetical">Alphabetical</option>
            </select>
          </label>

          <label className="space-y-1">
            <span className="text-zinc-400 block">Display Name (optional)</span>
            <input
              type="text"
              value={displayName}
              onChange={(e) => setDisplayName(e.target.value)}
              placeholder="Auto-detect"
              className="pr-input w-full text-white"
            />
          </label>
        </div>

        {source === 'fortnite_gg' ? (
          <label className="block space-y-1 text-xs">
            <span className="text-zinc-400 block">
              Fortnite.gg Locker URL / ID (or paste page HTML / cosmetic ID list)
            </span>
            <input
              type="text"
              value={target}
              onChange={(e) => setTarget(e.target.value)}
              placeholder="https://fortnite.gg/locker?id=4477724  or  4477724  or  CID_028_..."
              className="pr-input w-full font-mono text-white"
            />
          </label>
        ) : null}

        {source === 'athena_json' ? (
          <div className="space-y-2 text-xs">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="text-zinc-400">
                Leave blank to check your live Project R <span className="font-mono text-zinc-200">athena.json</span>{' '}
                (synced with Account), or upload/paste a custom QueryProfile JSON.
              </span>
              <div className="flex items-center gap-2">
                <a
                  href="/api/vault/athena?download=1"
                  download="athena.json"
                  className="pr-chip"
                >
                  <Download className="w-3.5 h-3.5" />
                  Download athena.json
                </a>
                <label className="pr-chip cursor-pointer">
                  <Upload className="w-3.5 h-3.5" />
                  Upload JSON
                  <input type="file" accept=".json,application/json" onChange={handleFileUpload} className="hidden" />
                </label>
              </div>
            </div>
            <textarea
              rows={3}
              value={athenaText}
              onChange={(e) => setAthenaText(e.target.value)}
              placeholder='Optional — leave blank for live synced Project R athena.json, or paste {"profileChanges":[{"profile":{"items":{...}}}]}'
              className="pr-input w-full font-mono text-white"
            />
          </div>
        ) : null}

        <div className="flex flex-wrap items-center justify-between gap-3">
          <label className="inline-flex items-center gap-2 text-xs text-zinc-300 cursor-pointer">
            <input
              type="checkbox"
              checked={exclusivesOnly}
              onChange={(e) => setExclusivesOnly(e.target.checked)}
              className="accent-white"
            />
            Exclusives &amp; OG highlights only
          </label>

          <div className="flex items-center gap-2">
            {imageDataUrl && summary ? (
              <a
                href={imageDataUrl}
                download={summary.filename}
                className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md border border-zinc-800 bg-zinc-900 hover:bg-zinc-800 text-xs font-semibold text-zinc-200"
              >
                <Download className="w-3.5 h-3.5" />
                Download {summary.mimeType === 'image/webp' ? 'WebP' : 'PNG'}
              </a>
            ) : null}
            <button
              type="button"
              disabled={rendering}
              onClick={() => void handleGenerate()}
              className="inline-flex items-center gap-1.5 px-4 py-1.5 rounded-md bg-white hover:bg-zinc-200 disabled:opacity-50 text-xs font-semibold text-black"
            >
              <Sparkles className="w-3.5 h-3.5" />
              {rendering ? 'Rendering Collage…' : 'Generate Locker Image'}
            </button>
          </div>
        </div>

        {error ? (
          <div className="rounded-md border border-red-500/40 bg-red-950/30 px-3 py-2 text-xs text-red-200">
            {error}
          </div>
        ) : null}

        {summary && imageDataUrl ? (
          <div className="space-y-3 pt-1">
            <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-zinc-400 font-mono">
              <span>
                {summary.totalValueVbucks.toLocaleString()} V-Bucks value • {summary.displayedItems} shown /{' '}
                {summary.totalItems.toLocaleString()} owned
                {summary.unreleasedExcluded
                  ? ` (${summary.unreleasedExcluded.toLocaleString()} unreleased excluded)`
                  : ''}{' '}
                • {summary.width}×{summary.height}px ({Math.round(summary.bytes / 1024)} KB)
              </span>
              <span>
                {summary.elapsedMs}ms • {summary.cacheHits} cached / {summary.cacheMisses} fetched
              </span>
            </div>
            <div className="flex flex-wrap gap-x-4 gap-y-1 text-[11px] font-mono text-zinc-300 bg-zinc-900/50 border border-zinc-800 rounded-md px-3 py-2">
              <span>Outfits: <strong className="text-white">{summary.counts.outfits.toLocaleString()}</strong></span>
              <span>Back Blings: <strong className="text-zinc-300">{summary.counts.backBlings.toLocaleString()}</strong></span>
              <span>Pickaxes: <strong className="text-white">{summary.counts.pickaxes.toLocaleString()}</strong></span>
              <span>Gliders: <strong className="text-white">{summary.counts.gliders.toLocaleString()}</strong></span>
              <span>Emotes: <strong className="text-zinc-300">{summary.counts.emotes.toLocaleString()}</strong></span>
              <span>Wraps: <strong className="text-zinc-300">{summary.counts.wraps.toLocaleString()}</strong></span>
              <span>Kicks: <strong className="text-zinc-300">{(summary.counts.kicks ?? 0).toLocaleString()}</strong></span>
              <span>Extras: <strong className="text-zinc-200">{(summary.counts.extras ?? 0).toLocaleString()}</strong></span>
              <span>Exclusives: <strong className="text-zinc-200">{summary.counts.exclusives.toLocaleString()}</strong></span>
            </div>
            {accountStats ? (
              <div className="flex flex-wrap gap-x-4 gap-y-1 text-[11px] font-mono text-zinc-400 bg-zinc-900/30 border border-zinc-800/80 rounded-md px-3 py-2">
                <span>Season: <strong className="text-zinc-200">{accountStats.buildVersion}</strong></span>
                <span>V-Bucks Bal: <strong className="text-zinc-200">{accountStats.vbucks.toLocaleString()}</strong></span>
                <span>BP LVL: <strong className="text-zinc-200">{accountStats.battlePassLevel.toLocaleString()}</strong> ({accountStats.xp.toLocaleString()} XP)</span>
                <span>Wins: <strong className="text-white">{accountStats.wins.toLocaleString()}</strong></span>
                <span>Elims: <strong className="text-zinc-200">{accountStats.eliminations.toLocaleString()}</strong></span>
                <span>Matches: <strong className="text-zinc-200">{accountStats.matchesPlayed.toLocaleString()}</strong></span>
                <span>Refunds: <strong className="text-zinc-200">{accountStats.returnTickets}/3</strong></span>
                <span>Peely: <strong className="text-zinc-200">{accountStats.solidGoldPeelyPercent}%</strong></span>
                <span>8-Ball: <strong className="text-zinc-200">{accountStats.scratched8BallPercent}%</strong></span>
                <span>STW: <strong className="text-zinc-200">PL {accountStats.stwPowerLevel}</strong></span>
              </div>
            ) : null}
            <div className="border border-zinc-800 rounded-md bg-black p-2 overflow-auto max-h-[640px]">
              <img
                src={imageDataUrl}
                alt={`${summary.displayName} Fortnite locker collage`}
                className="w-full h-auto rounded"
              />
            </div>
          </div>
        ) : null}
      </div>
    </div>
  );
}
