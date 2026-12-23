import { useCallback, useEffect, useState } from 'react';

const RUST_API_BASE =
  (import.meta as unknown as { env?: Record<string, string> }).env?.['VITE_RUST_API_BASE'] ||
  'http://127.0.0.1:3551';

const TOKEN_KEY = 'projectr_admin_token';

interface PackGrant {
  templateId: string;
  quantity: number;
}

interface SpecialPack {
  id: string;
  packId: string;
  offerId: string;
  title: string;
  description: string;
  price: number;
  isFree: boolean;
  active: boolean;
  activeWindow?: { label?: string };
  item_count: number;
  itemCount: number;
  grants: PackGrant[];
  vbucks_grant: number;
  giftBoxTemplate: string;
  total_claims: number;
  totalClaims: number;
}

interface PackClaim {
  accountId: string;
  displayName?: string;
  discordTag?: string | null;
  discordId?: string | null;
  packId: string;
  packTitle?: string;
  claimedAt: string;
  mode: string;
}

async function apiFetch<T>(path: string, token: string, init?: RequestInit): Promise<T> {
  const resp = await fetch(`${RUST_API_BASE}${path}`, {
    ...init,
    headers: {
      'Content-Type': 'application/json',
      ...(token.trim() ? { Authorization: `Bearer ${token.trim()}` } : {}),
      ...(init?.headers || {}),
    },
  });
  const text = await resp.text();
  let data: unknown = {};
  try {
    data = text ? JSON.parse(text) : {};
  } catch {
    data = { error: text };
  }
  if (!resp.ok) {
    const err = (data as { error?: string }).error || `Request failed with HTTP ${resp.status}.`;
    throw new Error(`${resp.status}: ${err}`);
  }
  return data as T;
}

export default function SpecialPacksManager() {
  const [token, setToken] = useState<string>(() => {
    try {
      return localStorage.getItem(TOKEN_KEY) || localStorage.getItem('projectr_discord_token') || '';
    } catch {
      return '';
    }
  });
  const [packs, setPacks] = useState<SpecialPack[]>([]);
  const [claims, setClaims] = useState<PackClaim[]>([]);
  const [accountFilter, setAccountFilter] = useState('');
  const [targetAccount, setTargetAccount] = useState('');
  const [targetDiscord, setTargetDiscord] = useState('');
  const [busy, setBusy] = useState<string | null>(null);
  const [notice, setNotice] = useState<{ kind: 'ok' | 'error'; text: string } | null>(null);

  const loadAll = useCallback(async (activeToken = token, accountId = accountFilter) => {
    if (!activeToken.trim()) {
      setPacks([]);
      setClaims([]);
      return;
    }
    setBusy('load');
    try {
      const query = accountId.trim() ? `?accountId=${encodeURIComponent(accountId.trim())}` : '';
      const [packsData, claimsData] = await Promise.all([
        apiFetch<{ packs?: SpecialPack[] }>('/api/admin/packs', activeToken),
        apiFetch<{ claims?: PackClaim[] }>(`/api/admin/packs/claims${query}`, activeToken),
      ]);
      setPacks(packsData.packs || []);
      setClaims(claimsData.claims || []);
      setNotice(null);
    } catch (err) {
      setNotice({ kind: 'error', text: err instanceof Error ? err.message : 'Could not load Special Packs.' });
    } finally {
      setBusy(null);
    }
  }, [token, accountFilter]);

  useEffect(() => {
    if (token.trim()) void loadAll(token, accountFilter);
    // Reload once when a stored session token is available on mount.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const saveToken = () => {
    try {
      localStorage.setItem(TOKEN_KEY, token.trim());
    } catch {
      // Storage can be disabled in hardened browser profiles.
    }
    void loadAll(token, accountFilter);
  };

  const runPackAction = async (action: 'grant' | 'revoke', packId: string) => {
    const accountId = targetAccount.trim();
    const discordId = targetDiscord.trim();
    if (!accountId && !discordId) {
      setNotice({ kind: 'error', text: 'Enter an account ID or linked Discord ID first.' });
      return;
    }
    setBusy(`${action}:${packId}`);
    try {
      const data = await apiFetch<{ accountId?: string; packId?: string }>(
        `/api/admin/packs/${action}`,
        token,
        {
          method: 'POST',
          body: JSON.stringify({
            ...(accountId ? { accountId } : {}),
            ...(discordId ? { discordId } : {}),
            packId,
          }),
        },
      );
      setNotice({
        kind: 'ok',
        text: `${action === 'grant' ? 'Granted' : 'Revoked'} ${packId} for ${data.accountId || accountId || discordId}. XMPP refresh sent.`,
      });
      await loadAll(token, accountFilter);
    } catch (err) {
      setNotice({ kind: 'error', text: err instanceof Error ? err.message : `Could not ${action} pack.` });
    } finally {
      setBusy(null);
    }
  };

  return (
    <section className="pr-section">
      <div className="pr-section-head">
        <div>
          <h1>Special Packs Manager</h1>
          <p>
            Live pack contents, claim counts and logs from the Rust SQLite backend. Grant, revoke or reset
            claim locks for any account ID or linked Discord ID.
          </p>
        </div>
        <div className="pr-inline-actions">
          <button
            type="button"
            className="pr-btn pr-btn-primary"
            disabled={busy === 'load'}
            onClick={() => void loadAll(token, accountFilter)}
          >
            {busy === 'load' ? 'Loading…' : 'Refresh packs'}
          </button>
        </div>
      </div>

      {notice ? (
        <div className={`pr-notice ${notice.kind === 'ok' ? 'is-ok' : 'is-error'}`} role="status">
          <span>{notice.text}</span>
          <button type="button" onClick={() => setNotice(null)}>Close</button>
        </div>
      ) : null}

      <div className="pr-card" style={{ marginBottom: 16 }}>
        <div className="pr-card-head">
          <h2>Admin or dev session token</h2>
          <span className="pr-muted">Rust API: {RUST_API_BASE}</span>
        </div>
        <div className="pr-inline-actions" style={{ flexWrap: 'wrap', gap: 8 }}>
          <input
            type="password"
            value={token}
            onChange={(e) => setToken(e.target.value)}
            placeholder="Paste Discord dev session JWT or admin token"
            aria-label="Admin or dev session token"
            style={{ minWidth: 320, flex: 1 }}
          />
          <button type="button" className="pr-btn pr-btn-primary" onClick={saveToken}>
            Use token
          </button>
        </div>
        <p className="pr-hint">
          Discord bot owners get a dev JWT from <code>/api/auth/discord/callback</code>; admin API keys from
          <code> PROJECTR_ADMIN_API_KEY</code> also work. Tokens stay in this browser only.
        </p>
      </div>

      <div className="pr-grid pr-grid-2" style={{ marginBottom: 16 }}>
        <article className="pr-card">
          <div className="pr-card-head"><h2>Grant / Revoke target</h2></div>
          <div style={{ display: 'grid', gap: 8 }}>
            <input
              value={targetAccount}
              onChange={(e) => setTargetAccount(e.target.value)}
              placeholder="Account ID (discord_123… or ProjectR_OfflineUser)"
              aria-label="Target account ID"
            />
            <input
              value={targetDiscord}
              onChange={(e) => setTargetDiscord(e.target.value)}
              placeholder="or linked Discord ID"
              aria-label="Target Discord ID"
            />
          </div>
        </article>
        <article className="pr-card">
          <div className="pr-card-head"><h2>Claim log filter</h2></div>
          <div className="pr-inline-actions" style={{ gap: 8 }}>
            <input
              value={accountFilter}
              onChange={(e) => setAccountFilter(e.target.value)}
              placeholder="Filter claims by account ID (optional)"
              aria-label="Claim log account filter"
              style={{ flex: 1 }}
            />
            <button
              type="button"
              className="pr-btn pr-btn-ghost"
              onClick={() => void loadAll(token, accountFilter)}
            >
              Apply
            </button>
          </div>
        </article>
      </div>

      <div className="pr-grid" style={{ gap: 16, marginBottom: 20 }}>
        {packs.length === 0 ? (
          <p className="pr-empty">
            {token.trim() ? 'No special packs returned by the backend.' : 'Enter a dev/admin token to load packs.'}
          </p>
        ) : (
          packs.map((pack) => (
            <article className="pr-card" key={pack.id}>
              <div className="pr-card-head pr-card-head-wrap">
                <div>
                  <h2>{pack.title}</h2>
                  <span className="pr-muted">
                    <code>{pack.packId}</code> · {pack.isFree ? 'Free' : `${pack.price} V-Bucks`} ·{' '}
                    {pack.active ? 'Active now' : 'Out of season'} ({pack.activeWindow?.label || 'scheduled'})
                  </span>
                </div>
                <div className="pr-inline-actions" style={{ gap: 8 }}>
                  <span className="pr-badge is-good">{pack.total_claims} claims</span>
                  <span className="pr-badge">{pack.item_count} item grants</span>
                  <button
                    type="button"
                    className="pr-btn pr-btn-primary"
                    disabled={busy === `grant:${pack.packId}`}
                    onClick={() => void runPackAction('grant', pack.packId)}
                  >
                    Grant
                  </button>
                  <button
                    type="button"
                    className="pr-btn pr-btn-ghost"
                    disabled={busy === `revoke:${pack.packId}`}
                    onClick={() => void runPackAction('revoke', pack.packId)}
                  >
                    Revoke
                  </button>
                </div>
              </div>
              <p className="pr-muted">{pack.description}</p>
              <dl className="pr-kv">
                <div><dt>V-Bucks grant</dt><dd>{pack.vbucks_grant}</dd></div>
                <div><dt>Gift box template</dt><dd><code>{pack.giftBoxTemplate}</code></dd></div>
                <div><dt>Offer ID</dt><dd><code>{pack.offerId}</code></dd></div>
              </dl>
              <div className="pr-table-wrap">
                <table className="pr-table">
                  <thead>
                    <tr><th>Template ID</th><th>Quantity</th></tr>
                  </thead>
                  <tbody>
                    {pack.grants.map((grant) => (
                      <tr key={grant.templateId}>
                        <td><code>{grant.templateId}</code></td>
                        <td>{grant.quantity}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </article>
          ))
        )}
      </div>

      <article className="pr-card">
        <div className="pr-card-head pr-card-head-wrap">
          <div>
            <h2>Special pack claims</h2>
            <span className="pr-muted">{claims.length} claim log entries</span>
          </div>
        </div>
        {claims.length === 0 ? (
          <p className="pr-empty">No claims recorded yet.</p>
        ) : (
          <div className="pr-table-wrap">
            <table className="pr-table">
              <thead>
                <tr>
                  <th>Account</th>
                  <th>Display name</th>
                  <th>Discord</th>
                  <th>Pack</th>
                  <th>Claimed at</th>
                  <th>Mode</th>
                </tr>
              </thead>
              <tbody>
                {claims.map((claim, index) => (
                  <tr key={`${claim.accountId}:${claim.packId}:${claim.claimedAt}:${index}`}>
                    <td><code>{claim.accountId}</code></td>
                    <td>{claim.displayName || '—'}</td>
                    <td>{claim.discordTag || claim.discordId || '—'}</td>
                    <td>{claim.packTitle || claim.packId}</td>
                    <td>{claim.claimedAt}</td>
                    <td>{claim.mode}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </article>
    </section>
  );
}
