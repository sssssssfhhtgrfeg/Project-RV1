import React, { useEffect, useState } from 'react';
import { Download, Image as ImageIcon, RefreshCw, Sparkles, Upload } from 'lucide-react';

interface CacheStats {
  metadataCached: boolean;
  metadataCount: number;
  iconFilesCached: number;
  fetchedAt: string | null;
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
      const resp = await fetch('/api/locker/cache-warm', { method: 'POST' });
      const json = (await resp.json()) as { ok?: boolean; cache?: CacheStats; error?: string };
      if (!resp.ok || !json.ok) {
        setError(json.error || 'Failed to refresh fortnite-api.com cache.');
      } else if (json.cache) {
        setCacheStats(json.cache);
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
      const json = (await resp.json()) as {
        ok?: boolean;
        error?: string;
        summary?: LockerRenderSummary;
        imageDataUrl?: string;
      };
      if (!resp.ok || !json.ok || !json.imageDataUrl || !json.summary) {
        setError(json.error || 'Failed to generate locker image.');
        return;
      }
      setSummary(json.summary);
      setImageDataUrl(json.imageDataUrl);
      void fetchCacheStatus();
    } catch {
      setError('Could not reach /api/locker/render.');
    } finally {
      setRendering(false);
    }
  };

  return (
    <div className="border border-slate-800 bg-[#0f172a] rounded-lg overflow-hidden">
      <div className="px-5 py-4 border-b border-slate-800 flex flex-col md:flex-row md:items-center justify-between gap-3">
        <div>
          <h3 className="text-base font-semibold text-white flex items-center gap-2">
            <ImageIcon className="w-4 h-4 text-amber-400" />
            AK47 × Fortnite.gg Locker Image Generator
          </h3>
          <p className="text-xs text-slate-400 mt-0.5">
            Generates a high-resolution locker collage PNG/WebP from your Account Vault, Fortnite.gg ID/URL, or Epic MCP{' '}
            <span className="font-mono text-slate-300">athena.json</span>. Also available in Discord via{' '}
            <span className="font-mono text-amber-300">/locker</span>.
          </p>
        </div>
        <div className="flex items-center gap-2 text-xs shrink-0">
          {cacheStats ? (
            <span className="font-mono text-slate-400">
              {cacheStats.metadataCount.toLocaleString()} items • {cacheStats.iconFilesCached} icons cached
            </span>
          ) : null}
          <button
            type="button"
            disabled={warming}
            onClick={() => void handleWarmCache()}
            className="inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-md border border-slate-700 bg-slate-900 hover:bg-slate-800 text-slate-200 font-medium"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${warming ? 'animate-spin' : ''}`} />
            Sync Cache
          </button>
        </div>
      </div>

      <div className="p-5 space-y-4">
        <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-5 gap-3 text-xs">
          <label className="space-y-1">
            <span className="text-slate-400 block">Source</span>
            <select
              value={source}
              onChange={(e) => setSource(e.target.value as 'account' | 'fortnite_gg' | 'athena_json')}
              className="w-full px-2.5 py-1.5 rounded-md border border-slate-700 bg-slate-950 text-white"
            >
              <option value="account">Account Vault</option>
              <option value="fortnite_gg">Fortnite.gg ID / URL</option>
              <option value="athena_json">Epic MCP / athena.json</option>
            </select>
          </label>

          <label className="space-y-1">
            <span className="text-slate-400 block">Theme</span>
            <select
              value={theme}
              onChange={(e) => setTheme(e.target.value as 'ak47' | 'fortnite_gg')}
              className="w-full px-2.5 py-1.5 rounded-md border border-slate-700 bg-slate-950 text-white"
            >
              <option value="ak47">AK47 (1:1)</option>
              <option value="fortnite_gg">Fortnite.gg Grid</option>
            </select>
          </label>

          <label className="space-y-1">
            <span className="text-slate-400 block">Category</span>
            <select
              value={category}
              onChange={(e) => setCategory(e.target.value)}
              className="w-full px-2.5 py-1.5 rounded-md border border-slate-700 bg-slate-950 text-white"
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
            </select>
          </label>

          <label className="space-y-1">
            <span className="text-slate-400 block">Sort Order</span>
            <select
              value={sort}
              onChange={(e) => setSort(e.target.value)}
              className="w-full px-2.5 py-1.5 rounded-md border border-slate-700 bg-slate-950 text-white"
            >
              <option value="rarity">Rarity / Series</option>
              <option value="price">Price (V-Bucks)</option>
              <option value="season">Season</option>
              <option value="alphabetical">Alphabetical</option>
            </select>
          </label>

          <label className="space-y-1">
            <span className="text-slate-400 block">Display Name (optional)</span>
            <input
              type="text"
              value={displayName}
              onChange={(e) => setDisplayName(e.target.value)}
              placeholder="Auto-detect"
              className="w-full px-2.5 py-1.5 rounded-md border border-slate-700 bg-slate-950 text-white placeholder:text-slate-500"
            />
          </label>
        </div>

        {source === 'fortnite_gg' ? (
          <label className="block space-y-1 text-xs">
            <span className="text-slate-400 block">
              Fortnite.gg Locker URL / ID (or paste page HTML / cosmetic ID list)
            </span>
            <input
              type="text"
              value={target}
              onChange={(e) => setTarget(e.target.value)}
              placeholder="https://fortnite.gg/locker?id=4477724  or  4477724  or  CID_028_..."
              className="w-full px-3 py-2 rounded-md border border-slate-700 bg-slate-950 font-mono text-white placeholder:text-slate-500"
            />
          </label>
        ) : null}

        {source === 'athena_json' ? (
          <div className="space-y-2 text-xs">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="text-slate-400">
                Leave blank to check your live Project R <span className="font-mono text-slate-200">athena.json</span>{' '}
                (synced with Account), or upload/paste a custom QueryProfile JSON.
              </span>
              <div className="flex items-center gap-2">
                <a
                  href="/api/vault/athena?download=1"
                  download="athena.json"
                  className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded border border-slate-700 bg-slate-900 hover:bg-slate-800 text-slate-200"
                >
                  <Download className="w-3.5 h-3.5" />
                  Download athena.json
                </a>
                <label className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded border border-slate-700 bg-slate-900 hover:bg-slate-800 text-slate-200 cursor-pointer">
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
              className="w-full px-3 py-2 rounded-md border border-slate-700 bg-slate-950 font-mono text-white placeholder:text-slate-500"
            />
          </div>
        ) : null}

        <div className="flex flex-wrap items-center justify-between gap-3">
          <label className="inline-flex items-center gap-2 text-xs text-slate-300 cursor-pointer">
            <input
              type="checkbox"
              checked={exclusivesOnly}
              onChange={(e) => setExclusivesOnly(e.target.checked)}
              className="accent-amber-400"
            />
            Exclusives &amp; OG highlights only
          </label>

          <div className="flex items-center gap-2">
            {imageDataUrl && summary ? (
              <a
                href={imageDataUrl}
                download={summary.filename}
                className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md border border-slate-700 bg-slate-900 hover:bg-slate-800 text-xs font-semibold text-slate-200"
              >
                <Download className="w-3.5 h-3.5" />
                Download {summary.mimeType === 'image/webp' ? 'WebP' : 'PNG'}
              </a>
            ) : null}
            <button
              type="button"
              disabled={rendering}
              onClick={() => void handleGenerate()}
              className="inline-flex items-center gap-1.5 px-4 py-1.5 rounded-md bg-amber-500 hover:bg-amber-400 disabled:opacity-60 text-xs font-semibold text-slate-950"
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
            <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-slate-400 font-mono">
              <span>
                {summary.totalValueVbucks.toLocaleString()} V-Bucks • {summary.displayedItems} shown /{' '}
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
            <div className="border border-slate-800 rounded-md bg-[#090d16] p-2 overflow-auto max-h-[640px]">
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
