import { Fragment, useCallback, useEffect, useMemo, useState, type FormEvent } from 'react';
import Island1v1Creator from './components/Island1v1Creator.tsx';
import SpecialPacksManager from './components/SpecialPacksManager.tsx';
import {
  ArrowRight,
  Check,
  Copy,
  Download,
  ExternalLink,
  ListChecks,
  LogOut,
  RefreshCw,
  Send,
  Search,
  ShieldCheck,
  ShoppingBag,
  Terminal,
} from 'lucide-react';

type TabId = 'overview' | 'locker' | 'shop' | 'packs' | 'creative1v1' | 'console' | 'bot' | 'updates' | 'downloads';

interface LockerItem {
  templateId: string;
  name: string;
  category: string;
  rarity: string;
  seasonAdded: string;
  grantedAt: string;
}

interface EquippedLoadout {
  character: string;
  backpack: string;
  pickaxe: string;
  glider: string;
  emote: string;
  wrap: string;
  shoes: string;
  vehicle: string;
}

interface ShopOffer {
  offerId: string;
  title: string;
  description: string;
  section: string;
  templateId: string;
  category: string;
  rarity: string;
  priceVbucks: number;
  imageUrl?: string;
  poolId?: string;
}

interface ShopPoolOffer {
  slug: string;
  title: string;
  description: string;
  section: string;
  templateId: string;
  category: string;
  rarity: string;
  priceVbucks: number;
  imageUrl: string;
}

interface ShopSchedule {
  mode: 'auto' | 'custom';
  rotationId: string;
  customName: string | null;
  rotationHourLocal: number;
  slotKey: string;
  opensAt: string;
  nextRotationAt: string;
  nextRotationLabel?: string;
  secondsUntilRotation: number;
  offerCount: number;
  poolSize: number;
}

interface CustomShopDraft {
  templateId: string;
  title?: string;
  description?: string;
  section: string;
  priceVbucks: number;
}

interface StwMission {
  zone: string;
  missionName: string;
  powerLevel: number;
  vbucksReward: number;
}

interface VaultState {
  accountId: string;
  displayName: string;
  buildVersion: string;
  progressionMode: 'unlock_all' | 'progression';
  vbucks: number;
  returnTickets: number;
  battlePassLevel: number;
  xp: number;
  stwPowerLevel: number;
  targetDevice: string;
  lanHostIp: string;
  sessionActive: boolean;
  updatedAt: string;
  stats: {
    wins: number;
    eliminations: number;
    matchesPlayed: number;
    stwMissionsCompleted: number;
    creativeMinutes: number;
  };
  equipped: EquippedLoadout;
  grantedItems: LockerItem[];
  itemStyles?: Record<string, { active?: Record<string, string>; owned?: Record<string, string[]>; hiddenChannels?: string[] }>;
  shopRotationId: string;
  shopRotatedAt: string;
  shopMode?: 'auto' | 'custom';
  shopSlotKey?: string;
  shopCustomName?: string | null;
  shopManualCounter?: number;
  shopOffers: ShopOffer[];
}

interface StyleOption {
  tag: string;
  name: string;
  image: string | null;
  owned: boolean;
  active: boolean;
}

interface StyleChannel {
  channel: string;
  hidden: boolean;
  options: StyleOption[];
}

interface Cosmetic {
  id: string;
  templateId: string;
  name: string;
  kind: string;
  category: string;
  source: string;
  owned: boolean;
  path?: string;
  rarity?: string;
  iconUrl?: string | null;
  isReleased?: boolean;
  styleChannels?: StyleChannel[];
}

interface CosmeticCatalog {
  total: number;
  allTotal: number;
  counts: Record<string, number>;
  items: Cosmetic[];
}

interface AuthStatus {
  connected: boolean;
  oauthConfigured: boolean;
  hasBotToken?: boolean;
  configuredClientId: string;
  redirectUri: string;
  user: { id: string; username: string; displayName: string } | null;
  guilds: Array<{ id: string; name: string; canManage: boolean }>;
  linkedBinding: { guildId: string; guildName: string; botClientId: string } | null;
}

interface BotConfig {
  oauthConfigured: boolean;
  hasBotToken: boolean;
  configuredClientId: string;
  redirectUri: string;
  commandCount: number;
  lastCommandSync: { ok: boolean; count: number; syncedAt: string; error?: string } | null;
  gatewayStatus: { enabled: boolean; connected: boolean; botTag: string | null; lastError: string | null };
}

interface SlashCommand {
  name: string;
  description: string;
  category: string;
  example: string;
}

interface AutoAsset {
  id: string;
  name: string;
  kind: string;
  templateId?: string;
  path: string;
  source: string;
}

interface AutoManifest {
  schema: number;
  updatedAt: string;
  buildVersion: string;
  aesKeyCount: number;
  aesKeyFiles: string[];
  sourceDirs: string[];
  files: {
    pak: number;
    utoc: number;
    ucas: number;
    total: number;
    scanned: number;
    decryptedPak?: number;
    decryptedUtoc?: number;
  };
  cosmetics: AutoAsset[];
  passes: AutoAsset[];
  storefront: AutoAsset[];
  gameplay: {
    weapons: AutoAsset[];
    bots: AutoAsset[];
    bosses: AutoAsset[];
    vehicles: AutoAsset[];
    sidekicks: AutoAsset[];
    abilities: AutoAsset[];
  };
  counts: Record<string, number>;
}

interface AutoStatus {
  backendReachable: boolean;
  source: string;
  manifestPath: string | null;
  manifest: AutoManifest | null;
}

interface ConsoleRecord {
  id: string;
  seq: number;
  command: string;
  source: string;
  status: string;
  createdAt: string;
  dispatchedAt?: string;
  completedAt?: string;
  ok?: boolean;
  message?: string;
}

interface ConsoleHistory {
  ok?: boolean;
  pending?: number;
  hookConnected?: boolean;
  lastPollAt?: string | null;
  records?: ConsoleRecord[];
  allowed?: string[];
  error?: string;
}

const CONSOLE_EXAMPLES = [
  'listassets weapons',
  'spawnbot 10',
  'spawnboss Boss_Titan',
  'giveweapon WID_Assault_Auto_Athena_SR 1',
  'god',
  'infammo',
  'cheatscript god; infammo; timescale 1.5',
];

function consoleStatusClass(status: string): string {
  if (status === 'done') return 'is-good';
  if (status === 'error') return 'is-error';
  return 'is-warn';
}

const TABS: Array<{ id: TabId; label: string }> = [
  { id: 'overview', label: 'Overview' },
  { id: 'locker', label: 'Locker' },
  { id: 'shop', label: 'Shop' },
  { id: 'packs', label: 'Special Packs Manager' },
  { id: 'creative1v1', label: '1v1 Creator' },
  { id: 'console', label: 'Console' },
  { id: 'bot', label: 'Discord bot' },
  { id: 'updates', label: 'Auto-update' },
  { id: 'downloads', label: 'Downloads' },
];

const DOWNLOADS = [
  { file: 'ProjectR.toml', label: 'ProjectR.toml', note: 'Default local config.' },
  { file: 'Install-ProjectR.bat', label: 'Install-ProjectR.bat', note: 'Windows installer script.' },
  { file: 'Install-ProjectR-Cert.bat', label: 'Install-ProjectR-Cert.bat', note: 'Optional Windows Root CA installer for the LAN HTTPS bridge. No admin prompt.' },
  { file: 'install-root-ca.ps1', label: 'install-root-ca.ps1', note: 'PowerShell Root CA install script (current user by default).' },
  { file: 'ProjectR-Setup.iss', label: 'ProjectR-Setup.iss', note: 'Inno Setup installer source for Windows.' },
  { file: 'install-projectr.sh', label: 'install-projectr.sh', note: 'Linux install script.' },
  { file: 'Install-ProjectR.command', label: 'Install-ProjectR.command', note: 'macOS install script.' },
  { file: 'patch_ios_ipa.py', label: 'patch_ios_ipa.py', note: 'iOS IPA patch helper.' },
  { file: 'patch_android_apk.py', label: 'patch_android_apk.py', note: 'Android APK patch helper.' },
];

const SLOT_BY_CATEGORY: Record<string, keyof EquippedLoadout> = {
  Outfit: 'character',
  Outfits: 'character',
  'Back Bling': 'backpack',
  'Back Blings': 'backpack',
  Pickaxe: 'pickaxe',
  Pickaxes: 'pickaxe',
  Glider: 'glider',
  Gliders: 'glider',
  Emote: 'emote',
  Emotes: 'emote',
  Wrap: 'wrap',
  Wraps: 'wrap',
  Kicks: 'shoes',
  Vehicle: 'vehicle',
  Vehicles: 'vehicle',
};

function errorText(value: unknown, fallback: string): string {
  if (value && typeof value === 'object' && 'error' in value) {
    const raw = (value as { error?: unknown }).error;
    if (typeof raw === 'string' && raw.trim()) return raw;
  }
  return fallback;
}

function formatRotationHour(hour: number): string {
  const normalized = ((Math.trunc(hour) % 24) + 24) % 24;
  const suffix = normalized >= 12 ? 'PM' : 'AM';
  const hour12 = normalized % 12 === 0 ? 12 : normalized % 12;
  return `${hour12}:00 ${suffix}`;
}

function formatShopMoment(iso?: string): string {
  if (!iso) return '—';
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return '—';
  return date.toLocaleString(undefined, {
    weekday: 'short',
    month: 'short',
    day: 'numeric',
    hour: 'numeric',
    minute: '2-digit',
  });
}

function backendSyncNote(data: Record<string, unknown>): string {
  if (data['backendSynced'] !== false) return '';
  return ' Saved in the portal only. The game backend did not respond, so the in-game shop was not updated.';
}

async function copyToClipboard(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    try {
      const area = document.createElement('textarea');
      area.value = text;
      area.style.position = 'fixed';
      area.style.opacity = '0';
      document.body.appendChild(area);
      area.select();
      const ok = document.execCommand('copy');
      document.body.removeChild(area);
      return ok;
    } catch {
      return false;
    }
  }
}

export default function App() {
  const [tab, setTab] = useState<TabId>('overview');
  const [vault, setVault] = useState<VaultState | null>(null);
  const [isMultiplayerEdition, setIsMultiplayerEdition] = useState(false);
  const [stwMissions, setStwMissions] = useState<StwMission[]>([]);
  const [cosmetics, setCosmetics] = useState<CosmeticCatalog | null>(null);
  const [cosmeticSearch, setCosmeticSearch] = useState('');
  const [cosmeticCategory, setCosmeticCategory] = useState('All');
  const [styleEditorFor, setStyleEditorFor] = useState<string | null>(null);
  const [styleChannelInput, setStyleChannelInput] = useState('');
  const [styleOptionInput, setStyleOptionInput] = useState('');
  const [autoStatus, setAutoStatus] = useState<AutoStatus | null>(null);
  const [autoLoading, setAutoLoading] = useState(false);
  const [auth, setAuth] = useState<AuthStatus | null>(null);
  const [botConfig, setBotConfig] = useState<BotConfig | null>(null);
  const [commands, setCommands] = useState<SlashCommand[]>([]);
  const [commandFilter, setCommandFilter] = useState('');
  const [assetCategory, setAssetCategory] = useState('All');
  const [assetFilter, setAssetFilter] = useState('');
  const [notice, setNotice] = useState<{ kind: 'ok' | 'error'; text: string } | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [copiedKey, setCopiedKey] = useState<string | null>(null);

  const [vbucksInput, setVbucksInput] = useState('');
  const [seasonInput, setSeasonInput] = useState('');
  const [grantInput, setGrantInput] = useState('');
  const [winsInput, setWinsInput] = useState('');
  const [elimsInput, setElimsInput] = useState('');
  const [bpInput, setBpInput] = useState('');
  const [scanFolder, setScanFolder] = useState('');
  const [scanVersion, setScanVersion] = useState('');
  const [scanExtra, setScanExtra] = useState('');
  const [consoleHistory, setConsoleHistory] = useState<ConsoleHistory | null>(null);
  const [consoleCommand, setConsoleCommand] = useState('listassets weapons');
  const [consoleLoading, setConsoleLoading] = useState(false);
  const [consoleSending, setConsoleSending] = useState(false);
  const [shopPool, setShopPool] = useState<ShopPoolOffer[]>([]);
  const [shopSchedule, setShopSchedule] = useState<ShopSchedule | null>(null);
  const [showShopBuilder, setShowShopBuilder] = useState(false);
  const [shopPoolFilter, setShopPoolFilter] = useState('All');
  const [customShopName, setCustomShopName] = useState('');
  const [selectedPool, setSelectedPool] = useState<string[]>([]);
  const [customTemplateId, setCustomTemplateId] = useState('');
  const [customTitle, setCustomTitle] = useState('');
  const [customSection, setCustomSection] = useState('Featured');
  const [customPrice, setCustomPrice] = useState('0');
  const [customItems, setCustomItems] = useState<CustomShopDraft[]>([]);

  const report = useCallback((kind: 'ok' | 'error', text: string) => {
    setNotice({ kind, text });
  }, []);

  const syncVaultFields = useCallback((next: VaultState) => {
    setVault(next);
    setVbucksInput(String(next.vbucks));
    setSeasonInput(next.buildVersion);
    setWinsInput(String(next.stats.wins));
    setElimsInput(String(next.stats.eliminations));
    setBpInput(String(next.battlePassLevel));
  }, []);

  const loadVault = useCallback(async () => {
    try {
      const resp = await fetch('/api/vault');
      const data = (await resp.json()) as {
        vault?: VaultState;
        isMultiplayer?: boolean;
        stwMissions?: StwMission[];
        shopSchedule?: ShopSchedule;
        shopPool?: ShopPoolOffer[];
        error?: string;
      };
      if (!resp.ok || !data.vault) throw new Error(errorText(data, 'Could not load vault.'));
      syncVaultFields(data.vault);
      if (typeof data.isMultiplayer === 'boolean') setIsMultiplayerEdition(data.isMultiplayer);
      setStwMissions(data.stwMissions || []);
      if (data.shopSchedule) setShopSchedule(data.shopSchedule);
      if (Array.isArray(data.shopPool)) setShopPool(data.shopPool);
    } catch (err) {
      report('error', err instanceof Error ? err.message : 'Could not load vault.');
    }
  }, [report, syncVaultFields]);

  const loadAutoStatus = useCallback(async () => {
    setAutoLoading(true);
    try {
      const resp = await fetch('/api/projectr/auto-update/status');
      const data = (await resp.json()) as AutoStatus & { error?: string };
      if (!resp.ok) throw new Error(errorText(data, 'Could not load auto-update status.'));
      setAutoStatus(data);
      if (data.manifest?.buildVersion) {
        setScanVersion((prev) => prev || data.manifest?.buildVersion || '');
      }
    } catch (err) {
      report('error', err instanceof Error ? err.message : 'Could not load auto-update status.');
    } finally {
      setAutoLoading(false);
    }
  }, [report]);

  const loadAuth = useCallback(async () => {
    try {
      const [authResp, cfgResp, cmdResp] = await Promise.all([
        fetch('/api/auth/status'),
        fetch('/api/bot/config'),
        fetch('/api/bot/commands'),
      ]);
      if (authResp.ok) setAuth((await authResp.json()) as AuthStatus);
      if (cfgResp.ok) setBotConfig((await cfgResp.json()) as BotConfig);
      if (cmdResp.ok) {
        const data = (await cmdResp.json()) as { commands?: SlashCommand[] };
        setCommands(data.commands || []);
      }
    } catch {
      // Bot panels still work with defaults if the portal API is restarting.
    }
  }, []);

  const loadConsoleHistory = useCallback(async () => {
    setConsoleLoading(true);
    try {
      const resp = await fetch('/api/projectr/console/history?limit=30');
      const data = (await resp.json()) as ConsoleHistory;
      setConsoleHistory({
        ...data,
        records: Array.isArray(data.records) ? data.records : [],
        error: resp.ok ? undefined : data.error || 'Could not load console history.',
      });
    } catch (err) {
      setConsoleHistory({
        records: [],
        pending: 0,
        hookConnected: false,
        error: err instanceof Error ? err.message : 'Could not load console history.',
      });
    } finally {
      setConsoleLoading(false);
    }
  }, []);

  const loadCosmetics = useCallback(async (search: string, category: string) => {
    try {
      const params = new URLSearchParams({ limit: '300' });
      if (search.trim()) params.set('search', search.trim());
      if (category && category !== 'All') params.set('category', category);
      const resp = await fetch(`/api/cosmetics?${params.toString()}`);
      const data = (await resp.json()) as CosmeticCatalog & { error?: string };
      if (!resp.ok) throw new Error(errorText(data, 'Could not load cosmetics.'));
      setCosmetics(data);
    } catch (err) {
      report('error', err instanceof Error ? err.message : 'Could not load cosmetics.');
    }
  }, [report]);

  useEffect(() => {
    void loadVault();
    void loadAutoStatus();
    void loadAuth();
    void loadConsoleHistory();
  }, [loadAuth, loadAutoStatus, loadConsoleHistory, loadVault]);

  useEffect(() => {
    if (tab !== 'console') return;
    const timer = window.setInterval(() => {
      void loadConsoleHistory();
    }, 2000);
    return () => window.clearInterval(timer);
  }, [tab, loadConsoleHistory]);

  useEffect(() => {
    if (tab !== 'locker') return;
    const timer = window.setTimeout(() => {
      void loadCosmetics(cosmeticSearch, cosmeticCategory);
    }, 180);
    return () => window.clearTimeout(timer);
  }, [tab, cosmeticSearch, cosmeticCategory, loadCosmetics]);

  const postJson = useCallback(
    async (url: string, body: unknown, fallback: string): Promise<Record<string, unknown>> => {
      const resp = await fetch(url, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(body),
      });
      let data: Record<string, unknown> = {};
      try {
        data = (await resp.json()) as Record<string, unknown>;
      } catch {
        // Keep the HTTP status message below.
      }
      if (!resp.ok) throw new Error(errorText(data, fallback));
      return data;
    },
    [],
  );

  const sendConsoleCommand = useCallback(
    async (raw?: string) => {
      const command = (raw ?? consoleCommand).trim();
      if (!command) {
        report('error', 'Enter a console command.');
        return;
      }
      setConsoleSending(true);
      try {
        const data = await postJson(
          '/api/projectr/console/command',
          { command, source: 'portal' },
          'Could not queue the console command.',
        );
        const record = data['record'] as ConsoleRecord | undefined;
        const hookConnected = Boolean(data['hookConnected']);
        const queued = record?.command || command;
        report(
          'ok',
          hookConnected
            ? `Queued command: ${queued}. The game hook is polling.`
            : `Queued command: ${queued}. Start a Play session with the hook to run it.`,
        );
        setConsoleCommand('');
        await loadConsoleHistory();
      } catch (err) {
        report('error', err instanceof Error ? err.message : 'Could not queue the console command.');
      } finally {
        setConsoleSending(false);
      }
    },
    [consoleCommand, loadConsoleHistory, postJson, report],
  );

  const runAction = useCallback(
    async (key: string, action: () => Promise<string | void>) => {
      if (busy) return;
      setBusy(key);
      try {
        const message = await action();
        if (message) report('ok', message);
      } catch (err) {
        report('error', err instanceof Error ? err.message : 'Action failed.');
      } finally {
        setBusy(null);
      }
    },
    [busy, report],
  );

  const applyVaultResponse = useCallback(
    (data: Record<string, unknown>, fallback: string) => {
      const next = data['vault'] as VaultState | undefined;
      if (next) syncVaultFields(next);
      else void loadVault();
      const schedule = data['shopSchedule'] as ShopSchedule | undefined;
      if (schedule) setShopSchedule(schedule);
      return fallback;
    },
    [loadVault, syncVaultFields],
  );

  const handleCopy = useCallback(async (key: string, text: string) => {
    const ok = await copyToClipboard(text);
    if (ok) {
      setCopiedKey(key);
      window.setTimeout(() => setCopiedKey((current) => (current === key ? null : current)), 1400);
    } else {
      setNotice({ kind: 'error', text: 'Copy failed. Select the text and copy it manually.' });
    }
  }, []);

  const handleScan = (event: FormEvent) => {
    event.preventDefault();
    void runAction('scan', async () => {
      if (!scanFolder.trim() && !scanExtra.trim()) {
        throw new Error('Enter a Fortnite build folder or extra scan folder.');
      }
      const extraDirs = scanExtra
        .split(/\r?\n|;/)
        .map((value) => value.trim())
        .filter((value) => value.length > 0 && value !== scanFolder.trim());
      const data = await postJson(
        '/api/projectr/auto-update/scan',
        {
          ...(scanFolder.trim() ? { build_folder: scanFolder.trim() } : {}),
          ...(scanVersion.trim() ? { build_version: scanVersion.trim() } : {}),
          ...(extraDirs.length ? { extra_dirs: extraDirs } : {}),
        },
        'Scan failed.',
      );
      await loadAutoStatus();
      await loadVault();
      const manifest = (data['manifest'] as AutoManifest | undefined) ?? autoStatus?.manifest;
      return `Scan complete for build ${manifest?.buildVersion || scanVersion || 'current'}.`;
    });
  };

  const categories = useMemo(() => {
    const counts = cosmetics?.counts || {};
    return ['All', ...Object.keys(counts).filter((key) => key !== 'All')];
  }, [cosmetics]);

  const filteredCommands = useMemo(() => {
    const needle = commandFilter.trim().toLowerCase();
    if (!needle) return commands;
    return commands.filter((cmd) =>
      `${cmd.name} ${cmd.description} ${cmd.category}`.toLowerCase().includes(needle),
    );
  }, [commands, commandFilter]);

  const manifestAssets = useMemo(() => {
    const manifest = autoStatus?.manifest;
    if (!manifest) return [];
    const groups: Array<[string, AutoAsset[]]> = [
      ['cosmetics', manifest.cosmetics || []],
      ['passes', manifest.passes || []],
      ['storefront', manifest.storefront || []],
      ['weapons', manifest.gameplay?.weapons || []],
      ['bots', manifest.gameplay?.bots || []],
      ['bosses', manifest.gameplay?.bosses || []],
      ['vehicles', manifest.gameplay?.vehicles || []],
      ['sidekicks', manifest.gameplay?.sidekicks || []],
      ['abilities', manifest.gameplay?.abilities || []],
    ];
    const needle = assetFilter.trim().toLowerCase();
    const rows: Array<AutoAsset & { group: string }> = [];
    for (const [group, assets] of groups) {
      if (assetCategory !== 'All' && assetCategory !== group) continue;
      for (const asset of assets) {
        if (
          needle &&
          !`${asset.id} ${asset.name} ${asset.kind} ${asset.path || ''} ${asset.source || ''}`
            .toLowerCase()
            .includes(needle)
        ) {
          continue;
        }
        rows.push({ ...asset, group });
        if (rows.length >= 120) return rows;
      }
    }
    return rows;
  }, [assetCategory, assetFilter, autoStatus]);

  const manifestCategoryNames = useMemo(() => {
    const manifest = autoStatus?.manifest;
    if (!manifest) return ['All'];
    return [
      'All',
      'cosmetics',
      'passes',
      'storefront',
      'weapons',
      'bots',
      'bosses',
      'vehicles',
      'sidekicks',
      'abilities',
    ].filter((name) => name === 'All' || (manifest.counts?.[name] || 0) > 0);
  }, [autoStatus]);

  const botConnectedLabel = auth?.connected
    ? `Connected as ${auth.user?.displayName || auth.user?.username || 'Discord user'}`
    : auth?.oauthConfigured
      ? 'Not connected'
      : 'OAuth is not configured on the portal';

  const MAX_CUSTOM_SHOP_OFFERS = 12;
  const shopPoolFilterOptions = useMemo(() => {
    const sections = shopPool.map((offer) => offer.section).filter((value, index, list) => list.indexOf(value) === index);
    return ['All', ...sections];
  }, [shopPool]);
  const filteredShopPool = useMemo(
    () => shopPool.filter((offer) => shopPoolFilter === 'All' || offer.section === shopPoolFilter),
    [shopPool, shopPoolFilter],
  );
  const shopBuilderCount = selectedPool.length + customItems.length;
  const shopRotationHour = shopSchedule?.rotationHourLocal ?? 20;
  const shopInCustomMode = shopSchedule?.mode === 'custom' || vault?.shopMode === 'custom';

  const togglePoolOffer = (slug: string) => {
    if (selectedPool.includes(slug)) {
      setSelectedPool(selectedPool.filter((item) => item !== slug));
      return;
    }
    if (shopBuilderCount >= MAX_CUSTOM_SHOP_OFFERS) {
      report('error', `A custom shop can have up to ${MAX_CUSTOM_SHOP_OFFERS} offers.`);
      return;
    }
    setSelectedPool([...selectedPool, slug]);
  };

  const addCustomShopItem = () => {
    const templateId = customTemplateId.trim();
    if (!templateId) {
      report('error', 'Enter an item template ID, for example AthenaCharacter:CID_028_Athena_Commando_F_RenegadeRaider.');
      return;
    }
    if (!/^[A-Za-z0-9_]+:[A-Za-z0-9_.-]+$/.test(templateId)) {
      report('error', 'Template ID must use the format Prefix:ItemId with no spaces.');
      return;
    }
    if (shopBuilderCount >= MAX_CUSTOM_SHOP_OFFERS) {
      report('error', `A custom shop can have up to ${MAX_CUSTOM_SHOP_OFFERS} offers.`);
      return;
    }
    const duplicatePool = selectedPool.some(
      (slug) => shopPool.find((offer) => offer.slug === slug)?.templateId.toLowerCase() === templateId.toLowerCase(),
    );
    if (duplicatePool || customItems.some((item) => item.templateId.toLowerCase() === templateId.toLowerCase())) {
      report('error', 'That item is already in this custom shop.');
      return;
    }
    const parsedPrice = Number(customPrice);
    const priceVbucks = Number.isFinite(parsedPrice) ? Math.max(0, Math.min(1_000_000, Math.trunc(parsedPrice))) : 0;
    setCustomItems([
      ...customItems,
      {
        templateId,
        ...(customTitle.trim() ? { title: customTitle.trim().slice(0, 60) } : {}),
        section: customSection,
        priceVbucks,
      },
    ]);
    setCustomTemplateId('');
    setCustomTitle('');
    setCustomPrice('0');
    report('ok', 'Custom item added to the draft.');
  };

  const loadCurrentShopIntoBuilder = () => {
    const offers = vault?.shopOffers || [];
    if (offers.length === 0) {
      report('error', 'There are no current shop offers to load.');
      return;
    }
    const slugs: string[] = [];
    const drafts: CustomShopDraft[] = [];
    const seen = new Set<string>();
    for (const offer of offers.slice(0, MAX_CUSTOM_SHOP_OFFERS)) {
      const key = offer.templateId.toLowerCase();
      if (seen.has(key)) continue;
      seen.add(key);
      const pool = shopPool.find((item) => item.templateId.toLowerCase() === key);
      const exactPoolOffer = pool &&
        pool.title === offer.title &&
        pool.description === offer.description &&
        pool.section === offer.section &&
        pool.priceVbucks === offer.priceVbucks;
      if (exactPoolOffer && pool) {
        slugs.push(pool.slug);
      } else {
        drafts.push({
          templateId: offer.templateId,
          title: offer.title,
          description: offer.description,
          section: offer.section,
          priceVbucks: offer.priceVbucks,
        });
      }
    }
    setSelectedPool(slugs);
    setCustomItems(drafts);
    setCustomShopName(vault?.shopCustomName || '');
    setShowShopBuilder(true);
  };

  const clearShopBuilder = () => {
    setCustomShopName('');
    setSelectedPool([]);
    setCustomItems([]);
    setCustomTemplateId('');
    setCustomTitle('');
    setCustomPrice('0');
  };

  const saveCustomShop = () => {
    void runAction('save-custom', async () => {
      const templateIds = selectedPool
        .map((slug) => shopPool.find((offer) => offer.slug === slug)?.templateId)
        .filter((value): value is string => Boolean(value));
      const total = templateIds.length + customItems.length;
      if (total === 0) throw new Error('Pick at least one pool offer or add a custom item.');
      if (total > MAX_CUSTOM_SHOP_OFFERS) throw new Error(`A custom shop can have up to ${MAX_CUSTOM_SHOP_OFFERS} offers.`);
      const payload: Record<string, unknown> = { name: customShopName.trim() || 'Custom Shop' };
      if (templateIds.length > 0) payload['templateIds'] = templateIds;
      if (customItems.length > 0) {
        payload['customItems'] = customItems.map((item) => ({
          templateId: item.templateId,
          ...(item.title ? { title: item.title } : {}),
          ...(item.description ? { description: item.description } : {}),
          section: item.section,
          priceVbucks: item.priceVbucks,
        }));
      }
      const data = await postJson('/api/vault/shop/custom', payload, 'Could not save custom shop.');
      const message = applyVaultResponse(data, `Custom shop "${customShopName.trim() || 'Custom Shop'}" is now live.${backendSyncNote(data)}`);
      setShowShopBuilder(false);
      return message;
    });
  };

  return (
    <div className="pr-app">
      <header className="pr-header">
        <div className="pr-header-inner">
          <button className="pr-brand" type="button" onClick={() => setTab('overview')}>
            <span className="pr-brand-mark">R</span>
            <span>
              Project R
              <small>Local control panel</small>
            </span>
          </button>
          <nav className="pr-nav" aria-label="Main">
            {TABS.map((item) => (
              <button
                key={item.id}
                type="button"
                className={tab === item.id ? 'is-active' : ''}
                aria-current={tab === item.id ? 'page' : undefined}
                onClick={() => setTab(item.id)}
              >
                {item.label}
              </button>
            ))}
          </nav>
          <div className="pr-header-actions">
            <button
              type="button"
              className="pr-btn pr-btn-ghost"
              onClick={() => {
                void loadVault();
                void loadAutoStatus();
                void loadAuth();
                void loadConsoleHistory();
                if (tab === 'locker') void loadCosmetics(cosmeticSearch, cosmeticCategory);
                report('ok', 'Refreshed local data.');
              }}
            >
              <RefreshCw size={15} /> Refresh
            </button>
            <a
              className="pr-btn pr-btn-ghost pr-hide-sm"
              href="https://github.com/sssssssfhhtgrfeg/Project-RV1"
              target="_blank"
              rel="noopener noreferrer"
            >
              GitHub <ExternalLink size={14} />
            </a>
          </div>
        </div>
      </header>

      <main className="pr-main">
        {notice ? (
          <div className={`pr-notice ${notice.kind === 'ok' ? 'is-ok' : 'is-error'}`} role="status">
            <span>{notice.text}</span>
            <button type="button" onClick={() => setNotice(null)} aria-label="Dismiss message">
              Close
            </button>
          </div>
        ) : null}

        {tab === 'overview' ? (
          <section className="pr-section">
            <div className="pr-section-head">
              <div>
                <h1>Offline session overview</h1>
                <p>Local vault, auto-update index, and server state. Data stays on this machine.</p>
              </div>
              <div className="pr-inline-actions">
                <button type="button" className="pr-btn pr-btn-ghost" onClick={() => setTab('console')}>
                  <Terminal size={15} /> Console
                </button>
                <button type="button" className="pr-btn pr-btn-primary" onClick={() => setTab('updates')}>
                  Auto-update <ArrowRight size={15} />
                </button>
              </div>
            </div>

            <div className="pr-grid pr-grid-4">
              <article className="pr-card">
                <span className="pr-label">Build version</span>
                <strong className="pr-stat">{vault?.buildVersion || '—'}</strong>
                <span className="pr-muted">Saved offline profile</span>
              </article>
              <article className="pr-card">
                <span className="pr-label">V-Bucks</span>
                <strong className="pr-stat">{vault ? vault.vbucks.toLocaleString() : '—'}</strong>
                <span className="pr-muted">Offline balance</span>
              </article>
              <article className="pr-card">
                <span className="pr-label">Battle Pass level</span>
                <strong className="pr-stat">{vault?.battlePassLevel ?? '—'}</strong>
                <span className="pr-muted">{vault?.progressionMode === 'unlock_all' ? 'Unlock all mode' : 'Progression mode'}{isMultiplayerEdition ? ' · Multiplayer edition (progression only)' : ''}</span>
              </article>
              <article className="pr-card">
                <span className="pr-label">Auto-update index</span>
                <strong className="pr-stat">{autoStatus?.manifest?.counts?.['total'] ?? 0}</strong>
                <span className="pr-muted">
                  {autoStatus?.manifest?.buildVersion
                    ? `Build ${autoStatus.manifest.buildVersion}`
                    : 'No manifest yet'}
                </span>
              </article>
            </div>

            <div className="pr-grid pr-grid-2">
              <article className="pr-card">
                <div className="pr-card-head">
                  <h2>Things to do</h2>
                  <span className="pr-badge"><ListChecks size={12} /> Start here</span>
                </div>
                <p className="pr-muted">New here? Follow this list. The launcher shows the same steps on its Start Here tab.</p>
                <div className="pr-action-list" style={{ marginTop: 10 }}>
                  <button type="button" className="pr-row-btn" onClick={() => setTab('updates')}>
                    <span><strong>1. Pick a build folder and scan new files</strong><small>Builds the auto-update manifest and SQLite index.</small></span>
                    <ArrowRight size={16} />
                  </button>
                  <button type="button" className="pr-row-btn" onClick={() => setTab('locker')}>
                    <span><strong>2. Edit your locker and loadout</strong><small>Grant, equip, and search offline cosmetics.</small></span>
                    <ArrowRight size={16} />
                  </button>
                  <button type="button" className="pr-row-btn" onClick={() => setTab('shop')}>
                    <span><strong>3. Check the local item shop</strong><small>Permanent Mega-Shop, new PNG shop every day at 8 PM, manual rotates, and custom shops.</small></span>
                    <ArrowRight size={16} />
                  </button>
                  <button type="button" className="pr-row-btn" onClick={() => setTab('console')}>
                    <span><strong>4. Queue a console or sandbox command</strong><small>Send commands to the running game through the hook.</small></span>
                    <ArrowRight size={16} />
                  </button>
                  <a className="pr-row-btn" href="https://project-r-b6qqdc.freebuff.site" target="_blank" rel="noopener noreferrer">
                    <span><strong>5. Read the website guide</strong><small>Purple platform tutorials, launcher, sandbox, console bridge, friends, and setup.</small></span>
                    <ExternalLink size={16} />
                  </a>
                  <button type="button" className="pr-row-btn" onClick={() => setTab('downloads')}>
                    <span><strong>6. Get config and setup files</strong><small>Downloads, install scripts, and release links.</small></span>
                    <ArrowRight size={16} />
                  </button>
                </div>
              </article>

              <article className="pr-card">
                <div className="pr-card-head">
                  <h2>What is new</h2>
                  <span className="pr-badge is-good">Shield v1.2</span>
                </div>
                <ul className="pr-steps" style={{ marginBottom: 0 }}>
                  <li><strong>Permanent Mega-Shop:</strong> 26 sections and 260 released offers stay live through 2099, with real PNG tiles, legacy-safe display assets, and a real fallback image.</li>
                  <li><strong>Item shop:</strong> PNG tiles for every offer, a new automatic shop every day at 8 PM local time, manual rotates, and custom shops from the pool or any item template ID.</li>
                  <li><strong>Season calendar:</strong> 365-day chapter timer, Winterfest Dec 24 to Jan 7, monthly Cups from Jan 2027, quarterly FNCS/Arena splits, and <code>/season advance</code> or <code>/season extend &lt;days&gt;</code>.</li>
                  <li><strong>Locks and sprites:</strong> cosmetic locks are enforced online and bypassed offline. <code>POST /api/sprites/extract</code> is the only collection write path, with duplicate L5 Dust rewards and mastery cosmetics.</li>
                  <li><strong>Shield hardening (v1.2):</strong> live ServerShield + ProjectRShield checks guard movement and fire packets, respawns use a server-controlled spawn point, and anticheat host tests + Windows C++ CI cover the stack.</li>
                  <li><strong>C++ safety hooks:</strong> RpcGuard pointer/buffer/rate-limit checks, SEH-safe ProcessEvent, and ProjectRShield server validation are wired into the game server.</li>
                  <li><strong>New launcher:</strong> Start Here checklist, Console tab, pre-launch auto-update scan, one-click session, and the Locker, ShopAI, Backport, Shield, and Account tools.</li>
                  <li><strong>Console command bridge:</strong> queue a command here or in the launcher. The game hook polls the backend and calls the game server inside the running game.</li>
                  <li><strong>Purple website:</strong> platform tutorials for Windows, handhelds, Linux/Steam Deck, Apple Silicon, VMs, Xbox, PS4/PS5, iOS, and Android/Chromebook, plus in-game, friends, and anti-cheat guides.</li>
                  <li><strong>Anti-cheat is back:</strong> enabled by default in <code>ProjectR.toml</code> <code>[anticheat]</code> + <code>projectr_anticheat.toml</code>. It only flags cheat signals and injected cheat modules; it never blocks your OS, hardware, Linux/Wine, macOS, or a VM. Disable with <code>enabled = false</code> or <code>PROJECTR_ANTICHEAT_ENABLED=0</code>.</li>
                  <li><strong>Profile hot reload:</strong> locker and shop saves send an XMPP <code>com.epicgames.mcp.profile_updated</code> refresh to the open lobby.</li>
                  <li><strong>Friends (experimental):</strong> solo offline play works now. Two-client Fortnite sessions are not verified yet; see the website friends section for LAN setup and limits.</li>
                  <li><strong>Auto-update index:</strong> cosmetics, passes, storefront, weapons, bots, bosses, vehicles, sidekicks, and abilities.</li>
                </ul>
                <div className="pr-inline-actions" style={{ marginTop: 12 }}>
                  <a className="pr-btn pr-btn-ghost" href="https://project-r-b6qqdc.freebuff.site" target="_blank" rel="noopener noreferrer">
                    Project website <ExternalLink size={14} />
                  </a>
                  <button type="button" className="pr-btn pr-btn-ghost" onClick={() => setTab('console')}>
                    <Terminal size={15} /> Open console
                  </button>
                </div>
              </article>
            </div>

            <div className="pr-grid pr-grid-2">
              <article className="pr-card">
                <div className="pr-card-head">
                  <h2>Quick actions</h2>
                </div>
                <div className="pr-action-list">
                  <button type="button" className="pr-row-btn" onClick={() => setTab('locker')}>
                    <span><strong>Open locker</strong><small>Grant, equip, and search cosmetics.</small></span>
                    <ArrowRight size={16} />
                  </button>
                  <button type="button" className="pr-row-btn" onClick={() => setTab('shop')}>
                    <span><strong>Open item shop</strong><small>PNG offers, 8 PM rotation, and custom shops.</small></span>
                    <ArrowRight size={16} />
                  </button>
                  <button type="button" className="pr-row-btn" onClick={() => setTab('console')}>
                    <span><strong>Open console bridge</strong><small>Send sandbox or host commands to the running game.</small></span>
                    <ArrowRight size={16} />
                  </button>
                  <button type="button" className="pr-row-btn" onClick={() => setTab('updates')}>
                    <span><strong>Scan new build files</strong><small>Index new paks, AES keys, and assets.</small></span>
                    <ArrowRight size={16} />
                  </button>
                  <button type="button" className="pr-row-btn" onClick={() => setTab('downloads')}>
                    <span><strong>Downloads</strong><small>Config, install scripts, and release links.</small></span>
                    <ArrowRight size={16} />
                  </button>
                </div>
              </article>

              <article className="pr-card">
                <div className="pr-card-head">
                  <h2>Local services</h2>
                  <span className={`pr-badge ${autoStatus?.backendReachable ? 'is-good' : 'is-warn'}`}>
                    {autoStatus?.backendReachable ? 'Backend online' : 'Backend offline'}
                  </span>
                </div>
                <dl className="pr-kv">
                  <div><dt>Saved profile</dt><dd>{vault?.accountId || '—'}</dd></div>
                  <div><dt>Progression</dt><dd>{vault?.progressionMode === 'unlock_all' ? 'Unlock all' : 'Progression'}</dd></div>
                  <div><dt>Target device</dt><dd>{vault?.targetDevice || '—'}</dd></div>
                  <div><dt>Session</dt><dd>{vault?.sessionActive ? 'Active' : 'Stopped'}</dd></div>
                  <div><dt>Manifest source</dt><dd>{autoStatus?.source || '—'}</dd></div>
                  <div><dt>Discord bot</dt><dd>{botConnectedLabel}</dd></div>
                  <div><dt>Console hook</dt><dd>{consoleHistory?.hookConnected ? 'Polling' : 'Waiting'}</dd></div>
                  <div><dt>Console queue</dt><dd>{consoleHistory?.pending ? `${consoleHistory.pending} pending` : 'Empty'}</dd></div>
                </dl>
              </article>
            </div>

            <article className="pr-card">
              <div className="pr-card-head">
                <h2>When you load into Fortnite</h2>
                <span className="pr-badge">In-game tutorial</span>
              </div>
              <ol className="pr-steps">
                <li><strong>Wait for the lobby.</strong> The launcher starts the backend and injects ProjectR_Hook.dll and ProjectR_GS.dll.</li>
                <li><strong>Open Console.</strong> Use the Console tab here or in the launcher. "Hook polling" means the hook is connected. "Hook waiting" means start a Play session with both DLLs.</li>
                <li><strong>Test the bridge.</strong> Send <code>listassets weapons</code>. A done row with "Applied in ProjectR_GS" means the command reached the game server.</li>
                <li><strong>Start or join a match</strong>, then send <code>god</code>, <code>infammo</code>, <code>spawnbot 10</code>, or <code>spawnboss Boss_Titan</code>.</li>
                <li><strong>Check Recent commands.</strong> Errors usually mean a bad argument or a missing DLL in the game process.</li>
                <li><strong>Profile changes:</strong> locker and shop saves send an XMPP <code>com.epicgames.mcp.profile_updated</code> refresh, so the open lobby should update without a restart. If your build does not refresh, restart the session.</li>
              </ol>
              <div className="pr-inline-actions" style={{ marginTop: 12 }}>
                <button type="button" className="pr-btn pr-btn-primary" onClick={() => setTab('console')}>
                  <Terminal size={15} /> Open Console
                </button>
                <button type="button" className="pr-btn pr-btn-ghost" onClick={() => setTab('locker')}>
                  Open locker
                </button>
                <button type="button" className="pr-btn pr-btn-ghost" onClick={() => setTab('shop')}>
                  Open shop
                </button>
              </div>
              <p className="pr-hint">The live in-game call path needs a real Fortnite client with both DLLs. It was not tested in this build environment.</p>
            </article>
          </section>
        ) : null}

        {tab === 'locker' ? (
          <section className="pr-section">
            <div className="pr-section-head">
              <div>
                <h1>Locker and profile</h1>
                <p>Search indexed cosmetics, grant items, equip slots, and edit offline stats.</p>
              </div>
              <a className="pr-btn pr-btn-ghost" href="/api/vault/athena?download=1" download>
                <Download size={15} /> Export athena.json
              </a>
            </div>

            <div className="pr-grid pr-grid-2">
              <article className="pr-card">
                <div className="pr-card-head">
                  <h2>Profile controls</h2>
                  <div className="pr-segmented" role="group" aria-label="Progression mode">
                    {!isMultiplayerEdition ? (
                    <button
                      type="button"
                      className={vault?.progressionMode === 'unlock_all' ? 'is-active' : ''}
                      disabled={Boolean(busy)}
                      onClick={() =>
                        void runAction('mode-all', async () => {
                          const data = await postJson('/api/vault/mode', { progressionMode: 'unlock_all' }, 'Could not change mode.');
                          return applyVaultResponse(data, 'Unlock all mode enabled.');
                        })
                      }
                    >
                      Unlock all
                    </button>
                    ) : null}
                    <button
                      type="button"
                      className={vault?.progressionMode === 'progression' ? 'is-active' : ''}
                      disabled={Boolean(busy)}
                      onClick={() =>
                        void runAction('mode-prog', async () => {
                          const data = await postJson('/api/vault/mode', { progressionMode: 'progression' }, 'Could not change mode.');
                          return applyVaultResponse(data, 'Progression mode enabled.');
                        })
                      }
                    >
                      Progression
                    </button>
                  </div>
                </div>

                <form
                  className="pr-form-row"
                  onSubmit={(event) => {
                    event.preventDefault();
                    void runAction('vbucks', async () => {
                      const amount = Number(vbucksInput);
                      if (!Number.isFinite(amount)) throw new Error('Enter a numeric V-Bucks amount.');
                      const data = await postJson('/api/vault/vbucks', { amount }, 'Could not set V-Bucks.');
                      return applyVaultResponse(data, `V-Bucks set to ${Math.max(0, Math.min(1_000_000, Math.trunc(amount))).toLocaleString()}.`);
                    });
                  }}
                >
                  <label>
                    V-Bucks
                    <input inputMode="numeric" value={vbucksInput} onChange={(e) => setVbucksInput(e.target.value)} />
                  </label>
                  <button type="submit" className="pr-btn pr-btn-primary" disabled={busy === 'vbucks'}>Save V-Bucks</button>
                </form>

                <form
                  className="pr-form-row"
                  onSubmit={(event) => {
                    event.preventDefault();
                    void runAction('season', async () => {
                      if (!seasonInput.trim()) throw new Error('Enter a build version.');
                      const data = await postJson('/api/vault/season', { buildVersion: seasonInput.trim() }, 'Could not set build version.');
                      return applyVaultResponse(data, `Build version set to ${seasonInput.trim()}.`);
                    });
                  }}
                >
                  <label>
                    Build version
                    <input value={seasonInput} onChange={(e) => setSeasonInput(e.target.value)} placeholder="44.10" />
                  </label>
                  <button type="submit" className="pr-btn pr-btn-primary" disabled={busy === 'season'}>Set version</button>
                </form>

                <form
                  className="pr-form-row pr-form-row-3"
                  onSubmit={(event) => {
                    event.preventDefault();
                    void runAction('stats', async () => {
                      const body: Record<string, number> = {};
                      const wins = Number(winsInput);
                      const eliminations = Number(elimsInput);
                      const battlePassLevel = Number(bpInput);
                      if (Number.isFinite(wins)) body.wins = wins;
                      if (Number.isFinite(eliminations)) body.eliminations = eliminations;
                      if (Number.isFinite(battlePassLevel)) body.battlePassLevel = battlePassLevel;
                      if (Object.keys(body).length === 0) throw new Error('Enter at least one number.');
                      const data = await postJson('/api/vault/stats', body, 'Could not save stats.');
                      return applyVaultResponse(data, 'Stats saved to the Rust vault.');
                    });
                  }}
                >
                  <label>
                    Wins
                    <input inputMode="numeric" value={winsInput} onChange={(e) => setWinsInput(e.target.value)} />
                  </label>
                  <label>
                    Eliminations
                    <input inputMode="numeric" value={elimsInput} onChange={(e) => setElimsInput(e.target.value)} />
                  </label>
                  <label>
                    Pass level
                    <input inputMode="numeric" value={bpInput} onChange={(e) => setBpInput(e.target.value)} />
                  </label>
                  <button type="submit" className="pr-btn pr-btn-primary" disabled={busy === 'stats'}>Save stats</button>
                </form>

                <form
                  className="pr-form-row"
                  onSubmit={(event) => {
                    event.preventDefault();
                    void runAction('grant', async () => {
                      const templateId = grantInput.trim();
                      if (!templateId) throw new Error('Enter a template ID.');
                      const data = await postJson('/api/vault/grant', { templateId }, 'Could not grant item.');
                      await loadCosmetics(cosmeticSearch, cosmeticCategory);
                      return applyVaultResponse(data, `Granted ${templateId}.`);
                    });
                  }}
                >
                  <label>
                    Grant by template ID
                    <input
                      value={grantInput}
                      onChange={(e) => setGrantInput(e.target.value)}
                      placeholder="AthenaCharacter:CID_..."
                    />
                  </label>
                  <button type="submit" className="pr-btn pr-btn-primary" disabled={busy === 'grant'}>Grant item</button>
                </form>
              </article>

              <article className="pr-card">
                <div className="pr-card-head">
                  <h2>Equipped loadout</h2>
                  <span className="pr-muted">{vault?.grantedItems.length ?? 0} granted items</span>
                </div>
                <dl className="pr-kv">
                  {(Object.entries(vault?.equipped || {}) as Array<[string, string]>).map(([slot, value]) => (
                    <div key={slot}>
                      <dt>{slot}</dt>
                      <dd title={value}>{value || 'Empty'}</dd>
                    </div>
                  ))}
                </dl>
                {vault?.grantedItems.length ? (
                  <>
                    <h3 className="pr-subhead">Granted items</h3>
                    <div className="pr-list pr-list-scroll">
                      {vault.grantedItems.map((item) => (
                        <div className="pr-list-row" key={item.templateId}>
                          <span>
                            <strong>{item.name}</strong>
                            <small>{item.templateId}</small>
                          </span>
                          <button
                            type="button"
                            className="pr-btn pr-btn-ghost pr-btn-sm"
                            disabled={busy === `revoke-${item.templateId}`}
                            onClick={() =>
                              void runAction(`revoke-${item.templateId}`, async () => {
                                const data = await postJson('/api/vault/revoke', { templateId: item.templateId }, 'Could not revoke item.');
                                await loadCosmetics(cosmeticSearch, cosmeticCategory);
                                return applyVaultResponse(data, `Revoked ${item.name}.`);
                              })
                            }
                          >
                            Revoke
                          </button>
                        </div>
                      ))}
                    </div>
                  </>
                ) : null}
              </article>
            </div>

            <article className="pr-card">
              <div className="pr-card-head pr-card-head-wrap">
                <div>
                  <h2>Cosmetics catalog</h2>
                  <span className="pr-muted">
                    {cosmetics ? `${cosmetics.total} shown of ${cosmetics.allTotal} indexed items` : 'Loading catalog...'}
                  </span>
                </div>
                <div className="pr-search">
                  <Search size={15} />
                  <input
                    value={cosmeticSearch}
                    onChange={(e) => setCosmeticSearch(e.target.value)}
                    placeholder="Search name, ID, template, or source"
                    aria-label="Search cosmetics"
                  />
                </div>
              </div>
              <div className="pr-chips">
                {categories.map((category) => (
                  <button
                    key={category}
                    type="button"
                    className={cosmeticCategory === category ? 'is-active' : ''}
                    onClick={() => setCosmeticCategory(category)}
                  >
                    {category} {cosmetics?.counts?.[category] !== undefined ? `(${cosmetics.counts[category]})` : ''}
                  </button>
                ))}
              </div>
              <div className="pr-table-wrap">
                <table className="pr-table">
                  <thead>
                    <tr>
                      <th>Name</th>
                      <th>Template</th>
                      <th>Type</th>
                      <th>Source</th>
                      <th>Status</th>
                      <th>Actions</th>
                    </tr>
                  </thead>
                  <tbody>
                    {(cosmetics?.items || []).map((item) => {
                      const slot = SLOT_BY_CATEGORY[item.category];
                      const granted = Boolean(vault?.grantedItems.some((g) => g.templateId === item.templateId));
                      return (
                        <Fragment key={item.templateId}>
                        <tr>
                          <td>
                            <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                              {item.iconUrl ? (
                                <img
                                  src={item.iconUrl}
                                  alt=""
                                  width={28}
                                  height={28}
                                  loading="lazy"
                                  style={{ borderRadius: 6, background: '#18181b', flexShrink: 0 }}
                                />
                              ) : null}
                              <div>
                                <strong>{item.name}</strong>
                                {item.path ? <small className="pr-path">{item.path}</small> : null}
                              </div>
                            </div>
                          </td>
                          <td><code>{item.templateId}</code></td>
                          <td>{item.category}</td>
                          <td>{item.source}</td>
                          <td>{item.owned ? 'Owned' : 'Not owned'}</td>
                          <td>
                            <div className="pr-row-actions">
                              {slot ? (
                                <button
                                  type="button"
                                  className="pr-btn pr-btn-sm pr-btn-primary"
                                  disabled={busy === `equip-${item.templateId}`}
                                  onClick={() =>
                                    void runAction(`equip-${item.templateId}`, async () => {
                                      const data = await postJson(
                                        '/api/vault/equip',
                                        { slot, templateId: item.templateId },
                                        'Could not equip item.',
                                      );
                                      return applyVaultResponse(data, `Equipped ${item.name} in ${slot}.`);
                                    })
                                  }
                                >
                                  Equip
                                </button>
                              ) : null}
                              {!granted ? (
                                <button
                                  type="button"
                                  className="pr-btn pr-btn-sm pr-btn-ghost"
                                  disabled={busy === `grant-${item.templateId}`}
                                  onClick={() =>
                                    void runAction(`grant-${item.templateId}`, async () => {
                                      const data = await postJson(
                                        '/api/vault/grant',
                                        { templateId: item.templateId, name: item.name },
                                        'Could not grant item.',
                                      );
                                      await loadCosmetics(cosmeticSearch, cosmeticCategory);
                                      return applyVaultResponse(data, `Granted ${item.name}.`);
                                    })
                                  }
                                >
                                  Grant
                                </button>
                              ) : null}
                              <button
                                type="button"
                                className="pr-btn pr-btn-sm pr-btn-ghost"
                                aria-expanded={styleEditorFor === item.templateId}
                                onClick={() => {
                                  setStyleEditorFor((current) => (current === item.templateId ? null : item.templateId));
                                  setStyleChannelInput('');
                                  setStyleOptionInput('');
                                }}
                              >
                                Styles{(item.styleChannels || []).length ? ` (${(item.styleChannels || []).reduce((n, ch) => n + ch.options.length, 0)})` : ''}
                              </button>
                              <button
                                type="button"
                                className="pr-btn pr-btn-sm pr-btn-ghost"
                                onClick={() => void handleCopy(`cos-${item.templateId}`, item.templateId)}
                              >
                                {copiedKey === `cos-${item.templateId}` ? <Check size={13} /> : <Copy size={13} />}
                              </button>
                            </div>
                          </td>
                        </tr>
                        {styleEditorFor === item.templateId ? (
                          <tr>
                            <td colSpan={6}>
                              <div className="pr-card" style={{ padding: 12, margin: '4px 0' }}>
                                <div className="pr-card-head-wrap" style={{ display: 'flex', flexWrap: 'wrap', justifyContent: 'space-between', gap: 8, marginBottom: 8 }}>
                                  <strong>Styles for {item.name}</strong>
                                  <button
                                    type="button"
                                    className="pr-btn pr-btn-sm pr-btn-ghost"
                                    disabled={Boolean(busy)}
                                    onClick={() =>
                                      void runAction(`style-reset-${item.templateId}`, async () => {
                                        const data = await postJson(
                                          '/api/vault/style',
                                          { templateId: item.templateId, action: 'reset' },
                                          'Could not reset styles.',
                                        );
                                        await loadCosmetics(cosmeticSearch, cosmeticCategory);
                                        return applyVaultResponse(data, `Reset styles for ${item.name}.`);
                                      })
                                    }
                                  >
                                    Reset to default
                                  </button>
                                </div>
                                <p className="pr-muted" style={{ fontSize: 12, margin: '0 0 8px' }}>
                                  Use makes a style active. Add unlocks it. Remove takes it out. Changes save to the Rust vault (SQLite WAL) and sync to the active Athena profile.
                                </p>
                                {(item.styleChannels || []).map((ch) => (
                                  <div key={ch.channel} style={{ marginBottom: 10 }}>
                                    <div className="pr-muted" style={{ fontSize: 12, marginBottom: 4 }}>
                                      <strong>{ch.channel}</strong> · {ch.options.filter((o) => o.owned).length}/{ch.options.length} owned{ch.hidden ? ' — hidden (no styles owned)' : ''}
                                    </div>
                                    <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6 }}>
                                      {ch.options.map((opt) => {
                                        const keyBase = `style-${item.templateId}-${ch.channel}-${opt.tag}`;
                                        const styleAction = (action: 'set' | 'add' | 'remove') =>
                                          void runAction(`${keyBase}-${action}`, async () => {
                                            const data = await postJson(
                                              '/api/vault/style',
                                              { templateId: item.templateId, action, channel: ch.channel, option: opt.tag },
                                              `Could not ${action} style.`,
                                            );
                                            await loadCosmetics(cosmeticSearch, cosmeticCategory);
                                            return applyVaultResponse(data, `${action === 'set' ? 'Active' : action === 'add' ? 'Added' : 'Removed'} style ${opt.name}.`);
                                          });
                                        return (
                                          <span key={opt.tag} className="pr-chip" style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}>
                                            {opt.image ? (
                                              <img src={opt.image} alt="" width={22} height={22} loading="lazy" style={{ borderRadius: 4, background: '#18181b' }} />
                                            ) : null}
                                            <span title={opt.tag} style={{ fontWeight: opt.active ? 700 : 400 }}>
                                              {opt.name}{opt.active ? ' · active' : opt.owned ? ' · owned' : ' · not owned'}
                                            </span>
                                            <button type="button" className="pr-btn pr-btn-sm pr-btn-ghost" disabled={Boolean(busy) || opt.active} onClick={() => styleAction('set')}>Use</button>
                                            <button type="button" className="pr-btn pr-btn-sm pr-btn-ghost" disabled={Boolean(busy) || opt.owned} onClick={() => styleAction('add')}>Add</button>
                                            <button type="button" className="pr-btn pr-btn-sm pr-btn-ghost" disabled={Boolean(busy) || !opt.owned} onClick={() => styleAction('remove')}>Remove</button>
                                          </span>
                                        );
                                      })}
                                    </div>
                                  </div>
                                ))}
                                {!(item.styleChannels || []).length ? (
                                  <p className="pr-muted" style={{ fontSize: 12, margin: '0 0 8px' }}>No public style channels for this item. Add a custom channel and tag below.</p>
                                ) : null}
                                <form
                                  className="pr-form-row"
                                  onSubmit={(event) => {
                                    event.preventDefault();
                                    void runAction(`style-add-${item.templateId}`, async () => {
                                      if (!styleChannelInput.trim() || !styleOptionInput.trim()) {
                                        throw new Error('Enter a style channel and style tag.');
                                      }
                                      const data = await postJson(
                                        '/api/vault/style',
                                        { templateId: item.templateId, action: 'add', channel: styleChannelInput.trim(), option: styleOptionInput.trim() },
                                        'Could not add style.',
                                      );
                                      await loadCosmetics(cosmeticSearch, cosmeticCategory);
                                      return applyVaultResponse(data, `Added ${styleChannelInput.trim()} style ${styleOptionInput.trim()}.`);
                                    });
                                  }}
                                >
                                  <label>
                                    Channel
                                    <input value={styleChannelInput} onChange={(e) => setStyleChannelInput(e.target.value)} placeholder="e.g. Material" />
                                  </label>
                                  <label>
                                    Style tag
                                    <input value={styleOptionInput} onChange={(e) => setStyleOptionInput(e.target.value)} placeholder="e.g. Mat3" />
                                  </label>
                                  <button type="submit" className="pr-btn pr-btn-primary" disabled={Boolean(busy)}>Add custom style</button>
                                </form>
                              </div>
                            </td>
                          </tr>
                        ) : null}
                        </Fragment>
                      );
                    })}
                    {cosmetics && cosmetics.items.length === 0 ? (
                      <tr>
                        <td colSpan={6} className="pr-empty">No cosmetics match this filter.</td>
                      </tr>
                    ) : null}
                  </tbody>
                </table>
              </div>
            </article>
          </section>
        ) : null}

        {tab === 'shop' ? (
          <section className="pr-section">
            <div className="pr-section-head">
              <div>
                <h1>Offline item shop</h1>
                <p>
                  The automatic shop is different every day and changes at {formatRotationHour(shopRotationHour)} local time.
                  The same time slot always gives the same shop. Manual rotates and custom shops override it.
                </p>
              </div>
              <div className="pr-inline-actions">
                <span className="pr-muted">Balance: {vault?.vbucks.toLocaleString() ?? '—'} V-Bucks</span>
                <button
                  type="button"
                  className="pr-btn"
                  onClick={() => setShowShopBuilder((open) => !open)}
                >
                  {showShopBuilder ? 'Close builder' : 'Custom shop'}
                </button>
                <button
                  type="button"
                  className="pr-btn pr-btn-primary"
                  disabled={busy === 'rotate'}
                  onClick={() =>
                    void runAction('rotate', async () => {
                      const data = await postJson('/api/vault/shop/rotate', {}, 'Could not rotate shop.');
                      return applyVaultResponse(data, `Shop rotated. New automatic shop generated.${backendSyncNote(data)}`);
                    })
                  }
                >
                  <RefreshCw size={15} /> Rotate now
                </button>
              </div>
            </div>

            <article className="pr-card pr-shop-status">
              <div className="pr-shop-status-main">
                <span className={`pr-badge ${shopInCustomMode ? 'is-warn' : 'is-good'}`}>
                  {shopInCustomMode ? 'Custom shop' : 'Automatic rotation'}
                </span>
                <div>
                  <h2>
                    {shopInCustomMode
                      ? `Custom shop: ${shopSchedule?.customName || vault?.shopCustomName || 'Custom Shop'}`
                      : `Changes every day at ${formatRotationHour(shopRotationHour)}`}
                  </h2>
                  <p className="pr-muted">
                    {shopInCustomMode
                      ? 'Automatic rotation is paused while your custom shop is active. It stays live until you return to automatic.'
                      : `Shop slot ${shopSchedule?.slotKey || vault?.shopSlotKey || 'today'} · same slot = same shop · ${shopSchedule?.poolSize || shopPool.length} pool offers.`}
                  </p>
                </div>
              </div>
              <div className="pr-shop-status-meta">
                <div className="pr-mini-stat">
                  <span>Next automatic rotation</span>
                  <strong>{shopSchedule?.nextRotationLabel || formatShopMoment(shopSchedule?.nextRotationAt)}</strong>
                </div>
                <div className="pr-mini-stat">
                  <span>Rotation ID</span>
                  <strong>{shopSchedule?.rotationId || vault?.shopRotationId || '—'}</strong>
                </div>
                <div className="pr-mini-stat">
                  <span>Shop time</span>
                  <strong>{formatRotationHour(shopRotationHour)} local</strong>
                </div>
              </div>
            </article>

            {showShopBuilder ? (
              <article className="pr-card pr-shop-builder">
                <div className="pr-card-head pr-card-head-wrap">
                  <div>
                    <h2>Custom shop builder</h2>
                    <p className="pr-muted">Pick offers from the PNG pool or add any item template. Up to {MAX_CUSTOM_SHOP_OFFERS} offers.</p>
                  </div>
                  <span className="pr-badge">{shopBuilderCount} / {MAX_CUSTOM_SHOP_OFFERS} selected</span>
                </div>

                <div className="pr-form-row">
                  <label>
                    Shop name
                    <input
                      value={customShopName}
                      onChange={(event) => setCustomShopName(event.target.value)}
                      placeholder="My custom shop"
                      maxLength={60}
                    />
                  </label>
                  <button type="button" className="pr-btn" onClick={loadCurrentShopIntoBuilder}>
                    Use current shop
                  </button>
                  <button type="button" className="pr-btn pr-btn-ghost" onClick={clearShopBuilder}>
                    Clear
                  </button>
                </div>

                <div className="pr-shop-builder-block">
                  <div className="pr-card-head pr-card-head-wrap">
                    <h3 className="pr-subhead">Pool offers (PNG tiles)</h3>
                    <div className="pr-segmented">
                      {shopPoolFilterOptions.map((section) => (
                        <button
                          type="button"
                          key={section}
                          className={shopPoolFilter === section ? 'is-active' : ''}
                          onClick={() => setShopPoolFilter(section)}
                        >
                          {section}
                        </button>
                      ))}
                    </div>
                  </div>
                  <div className="pr-shop-pool">
                    {filteredShopPool.map((offer) => {
                      const active = selectedPool.includes(offer.slug);
                      return (
                        <button
                          type="button"
                          key={offer.slug}
                          className={`pr-shop-pool-item${active ? ' is-selected' : ''}`}
                          aria-pressed={active}
                          title={offer.title}
                          onClick={() => togglePoolOffer(offer.slug)}
                        >
                          <img src={offer.imageUrl} alt="" width={640} height={360} loading="lazy" />
                          <span className="pr-shop-pool-check">{active ? <Check size={13} /> : null}</span>
                          <span className="pr-shop-pool-meta">
                            <strong>{offer.title}</strong>
                            <small>{offer.section} · {offer.priceVbucks.toLocaleString()} V-Bucks</small>
                          </span>
                        </button>
                      );
                    })}
                  </div>
                </div>

                <div className="pr-shop-builder-block">
                  <h3 className="pr-subhead">Add any item template</h3>
                  <div className="pr-form-row pr-shop-custom-row">
                    <label>
                      Template ID
                      <input
                        value={customTemplateId}
                        onChange={(event) => setCustomTemplateId(event.target.value)}
                        placeholder="AthenaCharacter:CID_028_Athena_Commando_F_RenegadeRaider"
                        maxLength={180}
                      />
                    </label>
                    <label>
                      Title (optional)
                      <input
                        value={customTitle}
                        onChange={(event) => setCustomTitle(event.target.value)}
                        placeholder="Auto from template ID"
                        maxLength={60}
                      />
                    </label>
                    <label>
                      Section
                      <select value={customSection} onChange={(event) => setCustomSection(event.target.value)}>
                        <option value="Featured">Featured</option>
                        <option value="Daily">Daily</option>
                        <option value="Curated Bundles">Curated Bundles</option>
                      </select>
                    </label>
                    <label>
                      Price (V-Bucks)
                      <input
                        type="number"
                        min={0}
                        max={1000000}
                        value={customPrice}
                        onChange={(event) => setCustomPrice(event.target.value)}
                      />
                    </label>
                    <button type="button" className="pr-btn" onClick={addCustomShopItem}>
                      Add item
                    </button>
                  </div>
                  <p className="pr-hint">Custom items get a generated PNG tile with the title, section, rarity, category and price.</p>
                  {customItems.length > 0 ? (
                    <div className="pr-shop-custom-list">
                      {customItems.map((item, index) => (
                        <span className="pr-shop-chip" key={`${item.templateId}-${index}`}>
                          <span>
                            <strong>{item.title || item.templateId}</strong>
                            <small>{item.section} · {item.priceVbucks.toLocaleString()} V-Bucks</small>
                          </span>
                          <button
                            type="button"
                            aria-label={`Remove ${item.title || item.templateId}`}
                            onClick={() => setCustomItems(customItems.filter((_, itemIndex) => itemIndex !== index))}
                          >
                            ×
                          </button>
                        </span>
                      ))}
                    </div>
                  ) : null}
                </div>

                <div className="pr-shop-builder-foot">
                  <span className="pr-muted">
                    {shopInCustomMode
                      ? 'Saving replaces the current custom shop.'
                      : 'Saving pauses the automatic rotation until you return to automatic.'}
                  </span>
                  <div className="pr-inline-actions">
                    <button
                      type="button"
                      className="pr-btn"
                      disabled={busy === 'auto'}
                      onClick={() =>
                        void runAction('auto', async () => {
                          const data = await postJson('/api/vault/shop/auto', {}, 'Could not restore the automatic shop.');
                          setShowShopBuilder(false);
                          return applyVaultResponse(data, `Back to automatic rotation.${backendSyncNote(data)}`);
                        })
                      }
                    >
                      Return to automatic
                    </button>
                    <button
                      type="button"
                      className="pr-btn pr-btn-primary"
                      disabled={busy === 'save-custom' || shopBuilderCount === 0}
                      onClick={saveCustomShop}
                    >
                      Save custom shop
                    </button>
                  </div>
                </div>
              </article>
            ) : null}

            <div className="pr-grid pr-grid-3">
              {(vault?.shopOffers || []).map((offer) => (
                <article className="pr-card pr-shop-card" key={offer.offerId}>
                  <img
                    className="pr-shop-image"
                    src={offer.imageUrl || `/api/shop/tile.png?title=${encodeURIComponent(offer.title)}&section=${encodeURIComponent(offer.section)}&rarity=${encodeURIComponent(offer.rarity)}&category=${encodeURIComponent(offer.category)}&price=${offer.priceVbucks}`}
                    alt={offer.title}
                    width={640}
                    height={360}
                    loading="lazy"
                  />
                  <div className="pr-card-head">
                    <span className="pr-badge">{offer.section}</span>
                    <span className="pr-price">{offer.priceVbucks.toLocaleString()} V-Bucks</span>
                  </div>
                  <h2>{offer.title}</h2>
                  <p className="pr-muted">{offer.description}</p>
                  <code className="pr-code-line">{offer.templateId}</code>
                  <div className="pr-card-foot">
                    <span className="pr-muted">{offer.category} · {offer.rarity}</span>
                    <button
                      type="button"
                      className="pr-btn pr-btn-primary pr-btn-sm"
                      disabled={busy === `buy-${offer.offerId}` || !vault || vault.vbucks < offer.priceVbucks}
                      onClick={() =>
                        void runAction(`buy-${offer.offerId}`, async () => {
                          const data = await postJson('/api/vault/shop/buy', { offerId: offer.offerId }, 'Purchase failed.');
                          return applyVaultResponse(data, `Bought ${offer.title}.`);
                        })
                      }
                    >
                      <ShoppingBag size={14} /> Buy
                    </button>
                  </div>
                </article>
              ))}
              {vault && vault.shopOffers.length === 0 ? (
                <p className="pr-empty">No shop offers. Press Rotate now or save a custom shop.</p>
              ) : null}
            </div>

            <article className="pr-card">
              <div className="pr-card-head">
                <h2>Save the World missions</h2>
                <span className="pr-muted">{stwMissions.length} missions</span>
              </div>
              {stwMissions.length ? (
                <div className="pr-table-wrap">
                  <table className="pr-table">
                    <thead>
                      <tr><th>Zone</th><th>Mission</th><th>Power level</th><th>V-Bucks</th></tr>
                    </thead>
                    <tbody>
                      {stwMissions.slice(0, 30).map((mission, index) => (
                        <tr key={`${mission.zone}-${mission.missionName}-${index}`}>
                          <td>{mission.zone}</td>
                          <td>{mission.missionName}</td>
                          <td>{mission.powerLevel}</td>
                          <td>{mission.vbucksReward}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              ) : (
                <p className="pr-empty">No Save the World missions reported by the portal API.</p>
              )}
            </article>
          </section>
        ) : null}

        {tab === 'bot' ? (
          <section className="pr-section">
            <div className="pr-section-head">
              <div>
                <h1>Discord bot</h1>
                <p>Connect a Discord account, register slash commands, and browse the command list.</p>
              </div>
              <div className="pr-inline-actions">
                {auth?.connected ? (
                  <>
                    <button
                      type="button"
                      className="pr-btn pr-btn-primary"
                      disabled={busy === 'register-cmds'}
                      onClick={() =>
                        void runAction('register-cmds', async () => {
                          const data = await postJson('/api/bot/register-commands', { syncAll: true }, 'Could not register commands.');
                          await loadAuth();
                          return `Registered ${String(data['count'] ?? commands.length)} slash commands.`;
                        })
                      }
                    >
                      Register commands
                    </button>
                    <button
                      type="button"
                      className="pr-btn pr-btn-ghost"
                      disabled={busy === 'logout'}
                      onClick={() =>
                        void runAction('logout', async () => {
                          await fetch('/api/auth/logout', { method: 'POST', credentials: 'include' });
                          await loadAuth();
                          return 'Disconnected Discord account.';
                        })
                      }
                    >
                      <LogOut size={15} /> Disconnect
                    </button>
                  </>
                ) : (
                  <button
                    type="button"
                    className="pr-btn pr-btn-primary"
                    disabled={busy === 'connect-discord'}
                    onClick={() =>
                      void runAction('connect-discord', async () => {
                        const resp = await fetch('/api/auth/url');
                        const data = (await resp.json()) as { url?: string; error?: string };
                        if (!resp.ok || !data.url) throw new Error(data.error || 'Discord OAuth is not configured.');
                        window.location.assign(data.url);
                      })
                    }
                  >
                    Connect Discord <ExternalLink size={14} />
                  </button>
                )}
              </div>
            </div>

            <div className="pr-grid pr-grid-2">
              <article className="pr-card">
                <div className="pr-card-head">
                  <h2>Account</h2>
                  <span className={`pr-badge ${auth?.connected ? 'is-good' : ''}`}>{botConnectedLabel}</span>
                </div>
                <dl className="pr-kv">
                  <div><dt>OAuth configured</dt><dd>{auth?.oauthConfigured ? 'Yes' : 'No'}</dd></div>
                  <div><dt>Bot token set</dt><dd>{auth?.hasBotToken ? 'Yes' : 'No'}</dd></div>
                  <div><dt>Client ID</dt><dd>{auth?.configuredClientId || '—'}</dd></div>
                  <div><dt>Redirect URI</dt><dd className="pr-break">{auth?.redirectUri || '—'}</dd></div>
                  <div><dt>Linked server</dt><dd>{auth?.linkedBinding?.guildName || 'None'}</dd></div>
                  <div><dt>Gateway</dt><dd>{botConfig?.gatewayStatus?.connected ? `Online (${botConfig.gatewayStatus.botTag || 'bot'})` : botConfig?.gatewayStatus?.enabled ? 'Starting or offline' : 'Disabled'}</dd></div>
                  <div><dt>Last command sync</dt><dd>{botConfig?.lastCommandSync ? (botConfig.lastCommandSync.ok ? `${botConfig.lastCommandSync.count} commands` : botConfig.lastCommandSync.error || 'Failed') : 'Not run'}</dd></div>
                </dl>
                {auth?.guilds?.length ? (
                  <>
                    <h3 className="pr-subhead">Servers</h3>
                    <div className="pr-chips">
                      {auth.guilds.slice(0, 12).map((guild) => (
                        <span className="pr-chip-static" key={guild.id}>{guild.name}</span>
                      ))}
                    </div>
                  </>
                ) : null}
              </article>

              <article className="pr-card">
                <div className="pr-card-head pr-card-head-wrap">
                  <div>
                    <h2>Slash commands</h2>
                    <span className="pr-muted">{filteredCommands.length} of {commands.length} commands</span>
                  </div>
                  <div className="pr-search">
                    <Search size={15} />
                    <input
                      value={commandFilter}
                      onChange={(e) => setCommandFilter(e.target.value)}
                      placeholder="Filter commands"
                      aria-label="Filter commands"
                    />
                  </div>
                </div>
                <div className="pr-list pr-list-scroll pr-list-tall">
                  {filteredCommands.map((cmd) => (
                    <div className="pr-list-row" key={cmd.name}>
                      <span>
                        <strong>/{cmd.name} <small className="pr-tag">{cmd.category}</small></strong>
                        <small>{cmd.description}</small>
                        <code>{cmd.example}</code>
                      </span>
                      <button
                        type="button"
                        className="pr-btn pr-btn-ghost pr-btn-sm"
                        onClick={() => void handleCopy(`cmd-${cmd.name}`, cmd.example)}
                      >
                        {copiedKey === `cmd-${cmd.name}` ? <Check size={13} /> : <Copy size={13} />}
                      </button>
                    </div>
                  ))}
                  {filteredCommands.length === 0 ? <p className="pr-empty">No commands match that filter.</p> : null}
                </div>
              </article>
            </div>
          </section>
        ) : null}

        {tab === 'updates' ? (
          <section className="pr-section">
            <div className="pr-section-head">
              <div>
                <h1>Auto-update index</h1>
                <p>Scan new Fortnite builds, pak files, and AES key files. Results feed the backend, launcher, and game server.</p>
              </div>
              <button
                type="button"
                className="pr-btn pr-btn-ghost"
                onClick={() => void loadAutoStatus()}
                disabled={autoLoading}
              >
                <RefreshCw size={15} /> {autoLoading ? 'Checking...' : 'Refresh'}
              </button>
            </div>

            <div className="pr-grid pr-grid-2">
              <article className="pr-card">
                <div className="pr-card-head">
                  <h2>Indexed build</h2>
                  <span className={`pr-badge ${autoStatus?.backendReachable ? 'is-good' : 'is-warn'}`}>
                    {autoStatus?.backendReachable ? 'Backend online' : 'Backend offline'}
                  </span>
                </div>
                <dl className="pr-kv">
                  <div><dt>Build version</dt><dd>{autoStatus?.manifest?.buildVersion || '—'}</dd></div>
                  <div><dt>Updated</dt><dd>{autoStatus?.manifest?.updatedAt || '—'}</dd></div>
                  <div><dt>Source</dt><dd>{autoStatus?.source || '—'}</dd></div>
                  <div><dt>Manifest file</dt><dd className="pr-break">{autoStatus?.manifestPath || 'Not written yet'}</dd></div>
                  <div><dt>Files seen</dt><dd>{autoStatus?.manifest ? `${autoStatus.manifest.files.total} (${autoStatus.manifest.files.scanned} scanned)` : '—'}</dd></div>
                  <div><dt>PAK / UTOC / UCAS</dt><dd>{autoStatus?.manifest ? `${autoStatus.manifest.files.pak} / ${autoStatus.manifest.files.utoc} / ${autoStatus.manifest.files.ucas}` : '—'}</dd></div>
                  <div><dt>AES key files</dt><dd>{autoStatus?.manifest?.aesKeyCount ?? 0}</dd></div>
                  <div><dt>Encrypted indexes opened</dt><dd>{autoStatus?.manifest ? `${autoStatus.manifest.files.decryptedPak ?? 0} PAK / ${autoStatus.manifest.files.decryptedUtoc ?? 0} UTOC` : '—'}</dd></div>
                </dl>
                {autoStatus?.manifest?.sourceDirs?.length ? (
                  <>
                    <h3 className="pr-subhead">Scanned folders</h3>
                    <div className="pr-path-list">
                      {autoStatus.manifest.sourceDirs.map((dir) => (
                        <code key={dir}>{dir}</code>
                      ))}
                    </div>
                  </>
                ) : null}
              </article>

              <article className="pr-card">
                <div className="pr-card-head">
                  <h2>Scan build files</h2>
                </div>
                <form className="pr-form-stack" onSubmit={handleScan}>
                  <label>
                    Fortnite build folder
                    <input
                      value={scanFolder}
                      onChange={(e) => setScanFolder(e.target.value)}
                      placeholder="C:\Fortnite\Builds\45.00 or /games/Fortnite"
                    />
                  </label>
                  <label>
                    Build version (optional)
                    <input
                      value={scanVersion}
                      onChange={(e) => setScanVersion(e.target.value)}
                      placeholder="44.10"
                    />
                  </label>
                  <label>
                    Extra folders (one per line)
                    <textarea
                      rows={3}
                      value={scanExtra}
                      onChange={(e) => setScanExtra(e.target.value)}
                      placeholder="Extra pak or AES key folders"
                    />
                  </label>
                  <button type="submit" className="pr-btn pr-btn-primary" disabled={busy === 'scan'}>
                    <RefreshCw size={15} /> {busy === 'scan' ? 'Scanning...' : 'Scan and index'}
                  </button>
                </form>
                {!autoStatus?.backendReachable ? (
                  <p className="pr-hint">The scan button needs the local backend on port 3551. Start ProjectR-Backend or launch an offline session.</p>
                ) : null}
                <p className="pr-hint">The scanner opens encrypted PAK indexes with keys from <code>aes_keys.json</code> or <code>*.aes</code>. Encrypted UTOC indexes need the optional <code>retoc</code> tool on PATH or <code>PROJECTR_RETOC</code>. Keys stay in memory and are never saved to the manifest.</p>
              </article>
            </div>

            <article className="pr-card">
              <div className="pr-card-head pr-card-head-wrap">
                <div>
                  <h2>Asset index</h2>
                  <span className="pr-muted">
                    {autoStatus?.manifest ? `${autoStatus.manifest.counts?.['total'] ?? 0} assets across all categories` : 'No manifest loaded'}
                  </span>
                </div>
                <div className="pr-search">
                  <Search size={15} />
                  <input
                    value={assetFilter}
                    onChange={(e) => setAssetFilter(e.target.value)}
                    placeholder="Filter assets"
                    aria-label="Filter assets"
                  />
                </div>
              </div>
              <div className="pr-grid pr-grid-5">
                {['cosmetics', 'passes', 'storefront', 'weapons', 'bots', 'bosses', 'vehicles', 'sidekicks', 'abilities'].map((name) => (
                  <div className="pr-mini-stat" key={name}>
                    <span>{name}</span>
                    <strong>{autoStatus?.manifest?.counts?.[name] ?? 0}</strong>
                  </div>
                ))}
              </div>
              <div className="pr-chips">
                {manifestCategoryNames.map((name) => (
                  <button
                    key={name}
                    type="button"
                    className={assetCategory === name ? 'is-active' : ''}
                    onClick={() => setAssetCategory(name)}
                  >
                    {name}
                  </button>
                ))}
              </div>
              <div className="pr-table-wrap">
                <table className="pr-table">
                  <thead>
                    <tr><th>Category</th><th>Name</th><th>ID</th><th>Kind</th><th>Source</th></tr>
                  </thead>
                  <tbody>
                    {manifestAssets.map((asset, index) => (
                      <tr key={`${asset.group}-${asset.id}-${index}`}>
                        <td>{asset.group}</td>
                        <td><strong>{asset.name || asset.id}</strong></td>
                        <td><code>{asset.id}</code></td>
                        <td>{asset.kind || '—'}</td>
                        <td>{asset.source || '—'}</td>
                      </tr>
                    ))}
                    {autoStatus?.manifest && manifestAssets.length === 0 ? (
                      <tr><td colSpan={5} className="pr-empty">No indexed assets match this filter.</td></tr>
                    ) : null}
                    {!autoStatus?.manifest ? (
                      <tr><td colSpan={5} className="pr-empty">Run a scan to index Fortnite build files.</td></tr>
                    ) : null}
                  </tbody>
                </table>
              </div>
            </article>
          </section>
        ) : null}

        {tab === 'console' ? (
          <section className="pr-section">
            <div className="pr-section-head">
              <div>
                <h1>Console command bridge</h1>
                <p>
                  Queue a sandbox or host command. ProjectR_Hook.dll collects it and calls
                  ProjectR_GS_ApplyHostCommand inside the running game.
                </p>
              </div>
              <div className="pr-inline-actions">
                <span className={`pr-badge ${consoleHistory?.hookConnected ? 'is-good' : 'is-warn'}`}>
                  {consoleHistory?.hookConnected ? 'Hook polling' : 'Hook waiting'}
                </span>
                <button
                  type="button"
                  className="pr-btn pr-btn-ghost"
                  onClick={() => void loadConsoleHistory()}
                  disabled={consoleLoading}
                >
                  <RefreshCw size={15} /> Refresh
                </button>
              </div>
            </div>

            <article className="pr-card">
              <div className="pr-card-head">
                <h2>Send a command</h2>
                <span className="pr-muted">{consoleHistory?.pending ?? 0} pending</span>
              </div>
              <form
                onSubmit={(event) => {
                  event.preventDefault();
                  void sendConsoleCommand();
                }}
              >
                <div className="pr-form-row">
                  <label>
                    Console command
                    <input
                      value={consoleCommand}
                      onChange={(event) => setConsoleCommand(event.target.value)}
                      placeholder="spawnboss Boss_Titan"
                      maxLength={512}
                    />
                  </label>
                  <button
                    type="submit"
                    className="pr-btn pr-btn-primary"
                    disabled={consoleSending || !consoleCommand.trim()}
                  >
                    <Send size={15} /> {consoleSending ? 'Queuing…' : 'Queue command'}
                  </button>
                </div>
              </form>
              <p className="pr-hint">
                Wait for the Fortnite lobby, then send <code>listassets weapons</code> to test the bridge. The hook polls every 250 ms
                and needs ProjectR_Hook.dll and ProjectR_GS.dll in the game process. Allowed commands:{' '}
                <code>
                  {consoleHistory?.allowed?.length
                    ? consoleHistory.allowed.join(', ')
                    : 'giveweapon, listassets, spawnboss, spawnbot, god, cheatscript, …'}
                </code>
              </p>
              <div className="pr-subhead">Quick commands</div>
              <div className="pr-chips">
                {CONSOLE_EXAMPLES.map((example) => (
                  <button
                    key={example}
                    type="button"
                    onClick={() => setConsoleCommand(example)}
                    disabled={consoleSending}
                  >
                    {example}
                  </button>
                ))}
              </div>
            </article>

            <article className="pr-card">
              <div className="pr-card-head">
                <h2>Recent commands</h2>
                <span className="pr-muted">
                  {consoleHistory?.lastPollAt
                    ? `Last hook poll: ${new Date(consoleHistory.lastPollAt).toLocaleTimeString()}`
                    : 'No hook poll yet'}
                </span>
              </div>
              {consoleHistory?.error ? (
                <p className="pr-hint" style={{ marginTop: 0 }}>{consoleHistory.error}</p>
              ) : null}
              <div className="pr-table-wrap">
                <table className="pr-table">
                  <thead>
                    <tr><th>#</th><th>Status</th><th>Source</th><th>Command</th><th>Result</th></tr>
                  </thead>
                  <tbody>
                    {(consoleHistory?.records || []).map((record) => (
                      <tr key={record.id}>
                        <td>{record.seq}</td>
                        <td>
                          <span className={`pr-badge ${consoleStatusClass(record.status)}`}>
                            {record.status}
                          </span>
                        </td>
                        <td>{record.source}</td>
                        <td><code className="pr-console-command">{record.command}</code></td>
                        <td>{record.message || '—'}</td>
                      </tr>
                    ))}
                    {!(consoleHistory?.records || []).length ? (
                      <tr><td colSpan={5} className="pr-empty">No commands yet. Queue one above.</td></tr>
                    ) : null}
                  </tbody>
                </table>
              </div>
              <p className="pr-hint">
                One command is sent to the game per poll. A command stays queued until the hook reports a result.
                If it fails, check that the game session is running and the command arguments are valid.
              </p>
            </article>
          </section>
        ) : null}

        {tab === 'downloads' ? (
          <section className="pr-section">
            <div className="pr-section-head">
              <div>
                <h1>Downloads and setup</h1>
                <p>One-click Windows bundle, install scripts, local config, and release files. Game files are not included.</p>
              </div>
              <div className="pr-inline-actions">
                <a
                  className="pr-btn pr-btn-primary"
                  href="https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/ProjectR-Windows-PC-Handheld.zip"
                  target="_blank"
                  rel="noopener noreferrer"
                >
                  <Download size={15} /> Download Windows bundle
                </a>
                <a
                  className="pr-btn pr-btn-ghost"
                  href="https://github.com/sssssssfhhtgrfeg/Project-RV1/releases"
                  target="_blank"
                  rel="noopener noreferrer"
                >
                  All releases
                </a>
              </div>
            </div>

            <div className="pr-grid pr-grid-3">
              {DOWNLOADS.map((item) => (
                <article className="pr-card" key={item.file}>
                  <h2>{item.label}</h2>
                  <p className="pr-muted">{item.note}</p>
                  <a className="pr-btn pr-btn-ghost" href={`/api/downloads/${encodeURIComponent(item.file)}`} download>
                    <Download size={15} /> Download
                  </a>
                </article>
              ))}
            </div>

            <div className="pr-grid pr-grid-2">
              <article className="pr-card">
                <div className="pr-card-head"><h2>Start here</h2></div>
                <ol className="pr-steps">
                  <li>Download the Windows bundle above and extract it, or build from source. See <code>README.md</code> and <code>BUILD-WINDOWS.md</code>.</li>
                  <li>Double-click <code>Install-ProjectR.bat</code> in the extracted bundle, or run <code>Launch-ProjectR.bat</code> in place.</li>
                  <li>Set your Fortnite build folder in <code>ProjectR.toml</code> or the launcher, then start a session.</li>
                  <li>Add or update build files. The launcher scans them before it starts the game.</li>
                  <li>Use this portal to edit the offline profile, browse cosmetics, or rotate the local shop.</li>
                </ol>
                <div className="pr-inline-actions">
                  <a className="pr-btn pr-btn-ghost" href="/api/downloads/ProjectR.toml" download>
                    <Terminal size={15} /> Get ProjectR.toml
                  </a>
                  <a className="pr-btn pr-btn-ghost" href="/api/ios/status" target="_blank" rel="noopener noreferrer">
                    <ShieldCheck size={15} /> iOS status
                  </a>
                </div>
              </article>

              <article className="pr-card">
                <div className="pr-card-head"><h2>Local-only reminder</h2></div>
                <p>
                  The portal and backend bind to <code>127.0.0.1</code>. Do not expose these ports to the internet.
                  Use a private LAN address only when you enable the console bridge for a local device.
                </p>
                <p className="pr-muted">
                  Project R is an independent, non-commercial preservation project. It is not affiliated with Epic Games
                  or any console vendor. Supply your own legally obtained build files.
                </p>
                <p className="pr-muted">
                  Anti-cheat only flags cheat signals and injected cheat modules. It never blocks Windows, handhelds,
                  Linux/Wine, macOS, virtual machines, consoles, or mobile. Rules live in <code>projectr_anticheat.toml</code>;
                  set <code>PROJECTR_ANTICHEAT_ENABLED=0</code> or <code>enabled = false</code> to turn it off.
                </p>
                <p className="pr-muted">
                  Solo offline play is ready now. Friend multiplayer is experimental and not verified with two live clients.
                  The purple website has platform tutorials, friend LAN steps, and honest limits.
                </p>
              </article>
            </div>
          </section>
        ) : null}

        {tab === 'packs' ? <SpecialPacksManager /> : null}
        {tab === 'creative1v1' ? <Island1v1Creator /> : null}
      </main>

      <footer className="pr-footer">
        <span>Project R local control panel</span>
        <span>Loopback only · 127.0.0.1</span>
      </footer>
    </div>
  );
}
