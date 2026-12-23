import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { dataDir } from './edition.ts';

const STATE_TTL_MS = 10 * 60 * 1000; // 10 minutes
const MAX_PENDING_STATES = 1000;
const SESSION_TTL_MS = 7 * 24 * 60 * 60 * 1000; // 7 days
const MAX_SESSIONS = 5000;
const STATE_STORE_DIR = dataDir();
const STATE_STORE_FILE = path.join(STATE_STORE_DIR, 'oauth_states.json');

export interface LinkedServerBinding {
  guildId: string;
  guildName: string;
  botClientId: string;
  permissionsMask: string;
  linkedAt: string;
}

interface PendingStateEntry {
  nonceHash: string;
  expiresAt: number;
}

export interface SessionEntry {
  accessToken: string;
  expiresAt: number;
  linkedBinding?: LinkedServerBinding;
}

const globalStore = globalThis as typeof globalThis & {
  __oauthPendingStates?: Map<string, PendingStateEntry>;
  __oauthSessions?: Map<string, SessionEntry>;
};

const pendingStates = (globalStore.__oauthPendingStates ??= new Map());
const sessions = (globalStore.__oauthSessions ??= new Map());

export const STATE_COOKIE_NAME = 'oauth_state_nonce';
export const SESSION_COOKIE_NAME = 'oauth_session';

export function getAppUrl(): string {
  const raw = process.env['APP_URL'] || 'http://127.0.0.1:3000';
  return raw.replace(/\/+$/, '');
}

export function getExpectedOrigin(): string {
  return new URL(getAppUrl()).origin;
}

export function isAllowedRequestOrigin(originHeader: string | undefined): boolean {
  if (!originHeader) return false;
  const expected = getExpectedOrigin();
  if (originHeader === expected) return true;
  // Without an explicit APP_URL, local users may open 127.0.0.1 or localhost.
  if (!process.env['APP_URL']) {
    try {
      const want = new URL(expected);
      const got = new URL(originHeader);
      const loopback = (host: string) => host === '127.0.0.1' || host === 'localhost' || host === '[::1]';
      return (
        loopback(want.hostname) &&
        loopback(got.hostname) &&
        got.protocol === want.protocol &&
        got.port === want.port
      );
    } catch {
      return false;
    }
  }
  return false;
}

export function getRedirectUri(callbackPath = '/auth/callback'): string {
  return `${getAppUrl()}${callbackPath}`;
}

function sha256Hex(value: string): string {
  return crypto.createHash('sha256').update(value, 'utf8').digest('hex');
}

function loadPersistedStates(): void {
  try {
    if (!fs.existsSync(STATE_STORE_FILE)) return;
    const raw = JSON.parse(fs.readFileSync(STATE_STORE_FILE, 'utf8')) as Record<string, PendingStateEntry>;
    const now = Date.now();
    for (const [key, entry] of Object.entries(raw)) {
      if (
        entry &&
        typeof entry.nonceHash === 'string' &&
        typeof entry.expiresAt === 'number' &&
        entry.expiresAt > now
      ) {
        pendingStates.set(key, entry);
      }
    }
  } catch {
    // Ignore unreadable cache file
  }
}

function persistPendingStates(): void {
  try {
    fs.mkdirSync(STATE_STORE_DIR, { recursive: true });
    const obj: Record<string, PendingStateEntry> = {};
    const now = Date.now();
    for (const [key, entry] of pendingStates.entries()) {
      if (entry.expiresAt > now) {
        obj[key] = entry;
      }
    }
    fs.writeFileSync(STATE_STORE_FILE, JSON.stringify(obj), 'utf8');
  } catch {
    // Non-fatal; in-memory map remains active
  }
}

loadPersistedStates();

export function createOAuthState(): { state: string; nonce: string } {
  const now = Date.now();
  for (const [key, entry] of pendingStates.entries()) {
    if (entry.expiresAt <= now) pendingStates.delete(key);
  }
  while (pendingStates.size >= MAX_PENDING_STATES) {
    const oldestKey = pendingStates.keys().next().value;
    if (!oldestKey) break;
    pendingStates.delete(oldestKey);
  }
  const state = crypto.randomBytes(32).toString('hex');
  const nonce = crypto.randomBytes(32).toString('hex');
  pendingStates.set(state, {
    nonceHash: sha256Hex(nonce),
    expiresAt: now + STATE_TTL_MS,
  });
  persistPendingStates();
  return { state, nonce };
}

export type ConsumeStateReason =
  | 'ok'
  | 'missing_state'
  | 'missing_cookie'
  | 'unknown_or_expired'
  | 'nonce_mismatch';

export function consumeOAuthStateDetailed(
  incomingState: string | undefined,
  cookieNonce: string | undefined,
): ConsumeStateReason {
  if (!incomingState) return 'missing_state';
  if (!cookieNonce) {
    // Keep checking state existence only for diagnostics without revealing secrets
    return 'missing_cookie';
  }
  if (!pendingStates.has(incomingState)) {
    loadPersistedStates();
  }
  const entry = pendingStates.get(incomingState);
  if (!entry) return 'unknown_or_expired';
  pendingStates.delete(incomingState);
  persistPendingStates();
  if (entry.expiresAt <= Date.now()) return 'unknown_or_expired';

  const expectedBuf = Buffer.from(entry.nonceHash, 'utf8');
  const actualBuf = Buffer.from(sha256Hex(cookieNonce), 'utf8');
  if (expectedBuf.length !== actualBuf.length || !crypto.timingSafeEqual(expectedBuf, actualBuf)) {
    return 'nonce_mismatch';
  }
  return 'ok';
}

export function consumeOAuthState(
  incomingState: string | undefined,
  cookieNonce: string | undefined,
): boolean {
  return consumeOAuthStateDetailed(incomingState, cookieNonce) === 'ok';
}

export function saveSessionToken(sessionId: string, accessToken: string): void {
  const now = Date.now();
  for (const [key, entry] of sessions.entries()) {
    if (entry.expiresAt <= now) sessions.delete(key);
  }
  while (sessions.size >= MAX_SESSIONS) {
    const oldestKey = sessions.keys().next().value;
    if (!oldestKey) break;
    sessions.delete(oldestKey);
  }
  sessions.set(sessionId, { accessToken, expiresAt: now + SESSION_TTL_MS });
}

export function getSessionEntry(sessionId: string | undefined): SessionEntry | null {
  if (!sessionId) return null;
  const entry = sessions.get(sessionId);
  if (!entry) return null;
  if (entry.expiresAt <= Date.now()) {
    sessions.delete(sessionId);
    return null;
  }
  return entry;
}

export function getSessionToken(sessionId: string | undefined): string | null {
  return getSessionEntry(sessionId)?.accessToken ?? null;
}

export function setSessionBinding(
  sessionId: string | undefined,
  binding: LinkedServerBinding,
): boolean {
  const entry = getSessionEntry(sessionId);
  if (!entry) return false;
  entry.linkedBinding = binding;
  return true;
}

export function deleteSessionToken(sessionId: string | undefined): void {
  if (sessionId) sessions.delete(sessionId);
}

export function renderOAuthCallbackHtml(
  success: boolean,
  errorMessage?: string,
): string {
  const payload = success
    ? { type: 'OAUTH_AUTH_SUCCESS' }
    : { type: 'OAUTH_AUTH_ERROR', error: errorMessage || 'Authentication failed' };
  const safeJson = JSON.stringify(payload).replace(/</g, '\\u003c');
  const statusText = success
    ? 'Discord account connected. This window will close automatically.'
    : 'Discord authorization could not be completed. You can close this window and try again.';

  return `<!doctype html>
<html>
  <head><meta charset="utf-8" /><title>Discord OAuth Callback</title></head>
  <body style="font-family: system-ui, sans-serif; background: #0f172a; color: #f8fafc; padding: 24px;">
    <script>
      (function () {
        var msg = ${safeJson};
        if (window.opener) {
          window.opener.postMessage(msg, window.location.origin);
          window.close();
        } else {
          window.location.href = '/';
        }
      })();
    </script>
    <p>${statusText}</p>
  </body>
</html>`;
}
