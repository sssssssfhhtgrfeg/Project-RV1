import { useEffect, useState, type FormEvent } from 'react';
import { Check, Copy, Plus, Search } from 'lucide-react';

interface Island1v1Result {
  code: string;
  islandCode: string;
  title: string;
  description?: string;
  creator?: string;
  maxPlayers?: number;
  mode?: string;
  updatedAt?: string;
  metadata?: Record<string, unknown>;
  results?: unknown[];
  count?: number;
}

interface RecentIsland {
  code: string;
  title: string;
  createdAt: string;
}

const STORAGE_KEY = 'projectr_1v1_recent';

function normalizeCodeInput(raw: string): string {
  const digits = raw.replace(/\D/g, '');
  if (digits.length === 12) return `${digits.slice(0, 4)}-${digits.slice(4, 8)}-${digits.slice(8, 12)}`;
  return raw.trim().toUpperCase();
}

function loadRecent(): RecentIsland[] {
  try {
    const parsed = JSON.parse(localStorage.getItem(STORAGE_KEY) || '[]') as RecentIsland[];
    return Array.isArray(parsed) ? parsed.filter((entry) => entry && entry.code).slice(0, 8) : [];
  } catch {
    return [];
  }
}

async function readError(resp: Response, fallback: string): Promise<string> {
  try {
    const data = (await resp.json()) as { error?: unknown };
    if (typeof data.error === 'string' && data.error.trim()) return data.error;
  } catch {
    // ignore non-JSON errors
  }
  return fallback;
}

export default function Island1v1Creator() {
  const [title, setTitle] = useState('Winterfest 1v1 Arena');
  const [description, setDescription] = useState('First to 3 rounds wins. Build limit 150. Project R 1v1 creative island.');
  const [creator, setCreator] = useState('ProjectR_OfflineUser');
  const [roundsToWin, setRoundsToWin] = useState('3');
  const [buildLimit, setBuildLimit] = useState('150');
  const [creating, setCreating] = useState(false);
  const [created, setCreated] = useState<Island1v1Result | null>(null);
  const [lookupInput, setLookupInput] = useState('');
  const [lookup, setLookup] = useState<Island1v1Result | null>(null);
  const [lookingUp, setLookingUp] = useState(false);
  const [recent, setRecent] = useState<RecentIsland[]>([]);
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    setRecent(loadRecent());
  }, []);

  const remember = (code: string, islandTitle: string) => {
    const next: RecentIsland[] = [
      { code, title: islandTitle, createdAt: new Date().toISOString() },
      ...loadRecent().filter((entry) => entry.code !== code),
    ].slice(0, 8);
    setRecent(next);
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(next));
    } catch {
      // localStorage is optional
    }
  };

  const createIsland = async (event: FormEvent) => {
    event.preventDefault();
    setError(null);
    setCreating(true);
    try {
      const resp = await fetch('/api/projectr/creative/1v1/create', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          title: title.trim() || undefined,
          description: description.trim() || undefined,
          creator: creator.trim() || undefined,
          roundsToWin: Number(roundsToWin) || 3,
          buildLimit: Number(buildLimit) || 0,
        }),
      });
      if (!resp.ok) throw new Error(await readError(resp, 'Could not create the 1v1 island. Start ProjectR-Backend first.'));
      const data = (await resp.json()) as Island1v1Result & { mnemonic?: string; title?: string };
      const code = String(data.code || data.islandCode || data.mnemonic || '');
      const result: Island1v1Result = { ...data, code, islandCode: code };
      setCreated(result);
      setLookup(result);
      setLookupInput(code);
      setCopied(false);
      if (code) remember(code, String(data.title || '1v1 Island'));
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Could not create the 1v1 island.');
    } finally {
      setCreating(false);
    }
  };

  const lookupIsland = async (raw?: string) => {
    const query = normalizeCodeInput(raw ?? lookupInput);
    if (!query) {
      setError('Enter a 12-digit code in XXXX-XXXX-XXXX format.');
      return;
    }
    setError(null);
    setLookingUp(true);
    try {
      const resp = await fetch(`/api/projectr/creative/1v1/${encodeURIComponent(query)}`);
      if (!resp.ok) throw new Error(await readError(resp, `Island ${query} was not found.`));
      const data = (await resp.json()) as Island1v1Result & { mnemonic?: string };
      const code = String(data.code || data.islandCode || query);
      const result = { ...data, code, islandCode: code };
      setLookup(result);
      setLookupInput(code);
      remember(code, String(data.title || '1v1 Island'));
    } catch (err) {
      setLookup(null);
      setError(err instanceof Error ? err.message : 'Lookup failed.');
    } finally {
      setLookingUp(false);
    }
  };

  const lookupRelated = async (code: string) => {
    setError(null);
    try {
      const resp = await fetch(`/links/api/fn/mnemonic/${encodeURIComponent(code)}/related`);
      if (!resp.ok) throw new Error('Could not load related islands.');
      const data = (await resp.json()) as { results?: unknown[]; count?: number };
      setLookup((current) => (current ? { ...current, results: data.results || [], count: data.count ?? 0 } : current));
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Could not load related islands.');
    }
  };

  const copyCode = async (code: string) => {
    try {
      await navigator.clipboard.writeText(code);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1800);
    } catch {
      setError('Clipboard is unavailable. Select the code and copy it manually.');
    }
  };

  return (
    <section className="pr-section">
      <div className="pr-section-head">
        <div>
          <h1>Creative 1v1 Island Creator</h1>
          <p>Generate a 12-digit <code>XXXX-XXXX-XXXX</code> island code, save it through the Rust backend, and look up related islands by mnemonic.</p>
        </div>
      </div>

      {error ? (
        <div className="pr-notice is-error" role="alert">
          <span>{error}</span>
          <button type="button" onClick={() => setError(null)}>Close</button>
        </div>
      ) : null}

      <div className="pr-grid-2">
        <article className="pr-card">
          <div className="pr-card-head">
            <h2>Create 1v1 island</h2>
          </div>
          <form className="pr-form-col" onSubmit={(event) => void createIsland(event)}>
            <label>
              Island title
              <input value={title} onChange={(e) => setTitle(e.target.value)} maxLength={64} placeholder="Winterfest 1v1 Arena" />
            </label>
            <label>
              Description
              <input value={description} onChange={(e) => setDescription(e.target.value)} maxLength={280} placeholder="Rules, loadout, and win condition" />
            </label>
            <div className="pr-form-row pr-form-row-3">
              <label>
                Creator
                <input value={creator} onChange={(e) => setCreator(e.target.value)} maxLength={64} />
              </label>
              <label>
                Rounds to win
                <input inputMode="numeric" value={roundsToWin} onChange={(e) => setRoundsToWin(e.target.value)} />
              </label>
              <label>
                Build limit
                <input inputMode="numeric" value={buildLimit} onChange={(e) => setBuildLimit(e.target.value)} />
              </label>
            </div>
            <div className="pr-inline-actions">
              <button type="submit" className="pr-btn pr-btn-primary" disabled={creating}>
                <Plus size={15} /> {creating ? 'Creating...' : 'Generate island code'}
              </button>
            </div>
          </form>

          {created ? (
            <div className="pr-card-foot" style={{ display: 'block' }}>
              <div className="pr-muted">New 1v1 island code</div>
              <div className="pr-code-line" style={{ fontSize: '1.4rem', letterSpacing: '0.12em', fontWeight: 800 }}>{created.code}</div>
              <div className="pr-inline-actions">
                <button type="button" className="pr-btn pr-btn-primary" onClick={() => void copyCode(created.code)}>
                  {copied ? <Check size={15} /> : <Copy size={15} />} {copied ? 'Copied' : 'Copy code'}
                </button>
                <button type="button" className="pr-btn pr-btn-ghost" onClick={() => void lookupRelated(created.code)}>
                  Related islands
                </button>
              </div>
              <p className="pr-muted">{created.title} • {created.mode || '1v1'} • {created.maxPlayers || 2} players • saved to redb + JSON</p>
            </div>
          ) : null}
        </article>

        <article className="pr-card">
          <div className="pr-card-head">
            <h2>Lookup by mnemonic</h2>
          </div>
          <form
            className="pr-form-row"
            onSubmit={(event) => {
              event.preventDefault();
              void lookupIsland();
            }}
          >
            <label>
              12-digit island code
              <input value={lookupInput} onChange={(e) => setLookupInput(e.target.value)} placeholder="1234-5678-9012" aria-label="12-digit island code" />
            </label>
            <button type="submit" className="pr-btn pr-btn-primary" disabled={lookingUp}>
              <Search size={15} /> {lookingUp ? 'Looking up...' : 'Lookup'}
            </button>
          </form>

          {lookup ? (
            <div style={{ marginTop: 14 }}>
              <div className="pr-code-line">{lookup.code}</div>
              <p><strong>{lookup.title}</strong></p>
              {lookup.description ? <p className="pr-muted">{lookup.description}</p> : null}
              <p className="pr-muted">
                Creator: {lookup.creator || 'ProjectR_OfflineUser'} • Mode: {lookup.mode || '1v1'} • Max players: {lookup.maxPlayers || 2}
              </p>
              {lookup.results ? <p className="pr-muted">{lookup.count ?? lookup.results.length} related island(s) returned by /links/api/fn/mnemonic/{lookup.code}/related</p> : null}
            </div>
          ) : (
            <p className="pr-muted">Paste a code from a friend, a locker card, or a 1v1 invite.</p>
          )}

          {recent.length > 0 ? (
            <div style={{ marginTop: 16 }}>
              <div className="pr-muted">Recent 1v1 codes on this device</div>
              <div className="pr-chips">
                {recent.map((entry) => (
                  <button key={entry.code} type="button" className="pr-chip" onClick={() => void lookupIsland(entry.code)}>
                    {entry.code}
                  </button>
                ))}
              </div>
            </div>
          ) : null}
        </article>
      </div>
    </section>
  );
}
