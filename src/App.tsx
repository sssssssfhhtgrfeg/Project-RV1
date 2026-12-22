import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Check,
  Copy,
  ExternalLink,
  Gamepad2,
  Link2,
  LogOut,
  RefreshCw,
  Search,
  Server,
  ShieldCheck,
  SlidersHorizontal,
  Terminal,
} from 'lucide-react';
import { isTrustedOAuthOrigin } from './lib/oauthOrigin';

interface DiscordUser {
  id: string;
  username: string;
  displayName: string;
  avatarUrl: string | null;
}

interface DiscordGuild {
  id: string;
  name: string;
  iconUrl: string | null;
  owner: boolean;
  canManage: boolean;
}

interface LinkedBinding {
  guildId: string;
  guildName: string;
  botClientId: string;
  permissionsMask: string;
  linkedAt: string;
}

interface AuthStatusResponse {
  connected: boolean;
  oauthConfigured: boolean;
  hasBotToken?: boolean;
  configuredClientId: string;
  redirectUri: string;
  user: DiscordUser | null;
  guilds: DiscordGuild[];
  linkedBinding: LinkedBinding | null;
}

interface SlashCommandOption {
  name: string;
  description: string;
  required?: boolean;
}

interface SlashCommandSpec {
  name: string;
  description: string;
  category: 'Launcher' | 'Game & Locker' | 'Shop & STW' | 'Diagnostics';
  example: string;
  options?: SlashCommandOption[];
}

interface PermissionOption {
  id: string;
  label: string;
  bit: bigint;
  defaultEnabled: boolean;
}

const BOT_PERMISSIONS: PermissionOption[] = [
  { id: 'view_channels', label: 'View Channels', bit: 1n << 10n, defaultEnabled: true },
  { id: 'send_messages', label: 'Send Messages', bit: 1n << 11n, defaultEnabled: true },
  { id: 'embed_links', label: 'Embed Links', bit: 1n << 14n, defaultEnabled: true },
  { id: 'read_history', label: 'Read Message History', bit: 1n << 16n, defaultEnabled: true },
  { id: 'use_slash', label: 'Use Application Commands', bit: 1n << 31n, defaultEnabled: true },
  { id: 'manage_threads', label: 'Manage Threads', bit: 1n << 34n, defaultEnabled: false },
];

const SUITE_MODULES = [
  {
    name: 'project-r-shared',
    output: 'Rust Crate',
    endpoint: 'Shared schemas',
    scope: 'v1.0.0 – v31.40 presets, AccountVault, MCP profiles, Locker V4, ShopAI, Shield',
  },
  {
    name: 'project-r-backend',
    output: 'ProjectR-Backend.exe',
    endpoint: '127.0.0.1:3551 / 3552 / 3553',
    scope: 'HTTP/EOS, XMPP WebSocket, Admin API, redb persistence, Unlock All & Progression',
  },
  {
    name: 'project-r-hook',
    output: 'ProjectR_Hook.dll',
    endpoint: 'In-process Win32 hook',
    scope: 'URL/SSL redirect, Saved_ProjectR_* isolation, IoStore bypass, Shield, Trainer',
  },
  {
    name: 'project-r-launcher',
    output: 'ProjectR-Launcher.exe',
    endpoint: 'GUI + CI --mock-verify',
    scope: 'Build version detection, Play/Setup, Admin Locker, ShopAI, Backport Studio',
  },
  {
    name: 'project-r-discord',
    output: 'ProjectR-Bot (.exe / macOS / Linux)',
    endpoint: '127.0.0.1:3554 + Discord Gateway',
    scope: 'Discord Gateway v10 bot, 11 Slash Commands (/launcher, /platform, /season, /locker, etc.) & Rich Presence',
  },
  {
    name: 'project-r-gameserver',
    output: 'ProjectR_GS.dll',
    endpoint: '127.0.0.1:7777 (60 Hz UDP)',
    scope: 'C++20 UE reflection server, BR/ZB/Reload/Creative/STW, AI Bots, Match Rewards',
  },
  {
    name: 'project-r-backporter',
    output: 'project-r-backporter.exe',
    endpoint: '.NET 10 CLI (~mods/)',
    scope: 'UE4/UE5 cosmetic/Kicks extraction and downgrade to target build version',
  },
];

interface DevicePlatformSpec {
  id: string;
  label: string;
  family: 'Windows & Laptops' | 'Linux & Handhelds' | 'Apple (Mac)' | 'Consoles (LAN Bridge)';
  requiresLanBridge: boolean;
  artifact: string;
  notes: string[];
  tutorialSteps: string[];
  terminalSnippet?: string;
}

const DEVICE_PLATFORMS: DevicePlatformSpec[] = [
  {
    id: 'windows_desktop',
    label: 'Windows Desktop (x64)',
    family: 'Windows & Laptops',
    requiresLanBridge: false,
    artifact: 'ProjectR-Windows-x64.zip',
    notes: [
      'Direct local DX12 / Nanite / Lumen (UE5) or DX11/DX12 (UE4) playback on 127.0.0.1.',
      'Injects ProjectR_Hook.dll + ProjectR_GS.dll side-by-side with isolated Saved_ProjectR_* saves.',
    ],
    tutorialSteps: [
      'Download ProjectR-Windows-x64.zip from GitHub Actions and extract everything into C:\\ProjectR\\.',
      'Keep any archived Fortnite build (v1.0.0–v31.40) containing FortniteClient-Win64-Shipping.exe.',
      'Right-click ProjectR-Launcher.exe -> Run as Administrator, browse to your Fortnite folder, and click Auto-Detect Version.',
      'Click Prepare & Clone Client once, pick your Playlist + AI Bots (0–99), and click Play Offline Session.',
    ],
    terminalSnippet:
      '.\\ProjectR-Launcher.exe --e2e-test --mock-verify\n# Or launch ProjectR-Bot alongside:\n$env:DISCORD_BOT_TOKEN = "YOUR_BOT_TOKEN"; .\\ProjectR-Bot.exe',
  },
  {
    id: 'gaming_laptop',
    label: 'Gaming Laptop (144Hz–240Hz DX12)',
    family: 'Windows & Laptops',
    requiresLanBridge: false,
    artifact: 'ProjectR-Windows-x64.zip',
    notes: [
      'Pre-tuned 1080p Borderless 144Hz+ DX12 profile with VSync disabled for low-latency laptop panels.',
      'Supports full Locker V4, ShopAI, STW PL 145, and 0–99 AI Bot Fill.',
    ],
    tutorialSteps: [
      'Plug in AC power, switch your laptop to Performance/Turbo mode, and enable Discrete GPU / MUX if supported.',
      'Extract ProjectR-Windows-x64.zip to C:\\ProjectR\\ and run ProjectR-Launcher.exe as Administrator.',
      'Select Gaming Laptop (144Hz–240Hz DX12) in Play & Setup and click Prepare & Clone Client.',
      'Optional: under Windows Settings -> Display -> Graphics, set ProjectRClient-Win64-Shipping.exe to High Performance GPU.',
    ],
  },
  {
    id: 'handheld_windows',
    label: 'Windows Handheld (ROG Ally / Legion Go / MSI Claw)',
    family: 'Linux & Handhelds',
    requiresLanBridge: false,
    artifact: 'ProjectR-Windows-x64.zip',
    notes: [
      'Auto-generates 720p DX11 ES3.1 Performance Mode GameUserSettings.ini tailored for Z1 Extreme / Intel Arc handheld APUs.',
      'Built-in gamepad compatibility with VRR uncapped pacing.',
    ],
    tutorialSteps: [
      'Set your handheld TDP to 15W–25W and switch Control Mode to Gamepad.',
      'Extract ProjectR-Windows-x64.zip, open ProjectR-Launcher.exe, and choose Windows Handheld.',
      'Click Prepare & Clone Client to apply the 720p DX11 ES3.1 preset + VRR uncapped sync.',
      'Click Play Offline Session and play anywhere offline on 127.0.0.1.',
    ],
  },
  {
    id: 'linux_desktop',
    label: 'Linux Desktop (Ubuntu / Fedora / Arch / Proton)',
    family: 'Linux & Handhelds',
    requiresLanBridge: false,
    artifact: 'ProjectR-Linux-x64.tar.gz',
    notes: [
      'Native Linux x64 binaries (ProjectR-Backend, ProjectR-Launcher, ProjectR-Bot) run directly on Ubuntu, Fedora, Arch, Mint, Pop!_OS, and Bazzite.',
      'Launches your Win64 Fortnite folder through Proton Experimental / GE-Proton or Lutris/Heroic on 127.0.0.1:3551.',
    ],
    tutorialSteps: [
      'Download ProjectR-Linux-x64.tar.gz from GitHub Actions, extract into ~/Applications/ProjectR/, and run chmod +x ProjectR-Launcher ProjectR-Backend ProjectR-Bot.',
      'Start ./ProjectR-Backend (or ./ProjectR-Launcher -> Play Offline Session) so HTTP :3551 and XMPP :3552 listen on 127.0.0.1.',
      'Copy the generated DefaultEngine.ini into your Fortnite build at FortniteGame/Config/DefaultEngine.ini.',
      'Add FortniteClient-Win64-Shipping.exe in Steam (Proton Experimental / GE-Proton) or Lutris with the offline launch flags below and press Play.',
    ],
    terminalSnippet:
      'chmod +x ProjectR-Launcher ProjectR-Backend ProjectR-Bot\n./ProjectR-Backend &\n# Steam / Lutris Launch Options for FortniteClient-Win64-Shipping.exe:\n-AUTH_LOGIN=ProjectRUser@projectr.local -AUTH_PASSWORD=projectr_offline -AUTH_TYPE=epic -epicapp=Fortnite -epicenv=Prod -epicportal -skippatchcheck -nossl -NOSSLPINNING',
  },
  {
    id: 'handheld_linux',
    label: 'Steam Deck / Linux Handheld (SteamOS / Bazzite)',
    family: 'Linux & Handhelds',
    requiresLanBridge: false,
    artifact: 'ProjectR-Linux-x64.tar.gz',
    notes: [
      'Native x86_64 Linux binaries (ProjectR-Backend, ProjectR-Launcher, ProjectR-Bot) on 127.0.0.1.',
      'Pre-tuned 1280x720 60 FPS DX11 ES3.1 preset + native SteamOS controller support via Proton.',
    ],
    tutorialSteps: [
      'Switch Steam Deck to Desktop Mode, extract ProjectR-Linux-x64.tar.gz to ~/ProjectR/, and run chmod +x on the binaries.',
      'Open ./ProjectR-Launcher, pick Steam Deck / Linux Handheld, and click Export Device Config (creates 720p GameUserSettings.ini + DefaultEngine.ini).',
      'Copy DefaultEngine.ini into FortniteGame/Config/DefaultEngine.ini inside your Fortnite build folder.',
      'Add FortniteClient-Win64-Shipping.exe as a Non-Steam Game with Proton Experimental + offline launch flags, start ./ProjectR-Backend, and launch from Gaming Mode.',
    ],
    terminalSnippet:
      'chmod +x ~/ProjectR/ProjectR-*\n~/ProjectR/ProjectR-Backend &\n# Non-Steam Game Launch Options:\n-AUTH_LOGIN=ProjectRUser@projectr.local -AUTH_PASSWORD=projectr_offline -AUTH_TYPE=epic -epicapp=Fortnite -epicenv=Prod -epicportal -skippatchcheck -nossl -NOSSLPINNING',
  },
  {
    id: 'mac_apple',
    label: 'Mac (Apple Silicon M1–M6+ & Intel macOS)',
    family: 'Apple (Mac)',
    requiresLanBridge: false,
    artifact: 'ProjectR-macOS-Universal.tar.gz',
    notes: [
      'Native Universal macOS binary (arm64 Apple M1–M6+ & x86_64 Intel) packaged via lipo.',
      'Launch Fortnite macOS builds natively or Win64 builds via Metal / CrossOver / Whisky / Game Porting Toolkit.',
    ],
    tutorialSteps: [
      'Extract ProjectR-macOS-Universal.tar.gz to ~/Applications/ProjectR/ and run xattr -cr ~/Applications/ProjectR to clear macOS Gatekeeper quarantine.',
      'Run ./ProjectR-Launcher, select Mac (Apple M1–M6+ & Intel macOS), click Export Device Config, and click Play Offline Session.',
      'Copy DefaultEngine.ini into your Fortnite build at FortniteGame/Config/DefaultEngine.ini.',
      'Run a macOS native Fortnite build directly, OR open FortniteClient-Win64-Shipping.exe in CrossOver / Whisky / GPTK (D3DMetal + MSync enabled) with the offline launch flags.',
    ],
    terminalSnippet:
      'xattr -cr ~/Applications/ProjectR\nchmod +x ~/Applications/ProjectR/ProjectR-*\n~/Applications/ProjectR/ProjectR-Launcher',
  },
  {
    id: 'xbox_dev_mode',
    label: 'Xbox Dev Mode (Series X|S / Xbox One UWP)',
    family: 'Consoles (LAN Bridge)',
    requiresLanBridge: true,
    artifact: 'LAN Bridge + DefaultEngine.ini',
    notes: [
      'Upload UWP/GDK build + DefaultEngine.ini through Xbox Device Portal (https://<xbox-ip>:11443).',
      'Enable lan_bridge_enabled = true in ProjectR.toml so your Xbox reaches ProjectR-Backend on your private LAN IP.',
    ],
    tutorialSteps: [
      'Switch your Xbox to Developer Mode and open its Remote Access portal in a browser (https://<XBOX_IP>:11443).',
      'On your host PC/Mac/Linux machine, enter your Host LAN IP above, select Xbox Dev Mode in ProjectR-Launcher, and click Export Device Config.',
      'Place the generated DefaultEngine.ini into your UWP/GDK build FortniteGame/Config/ and install it via Xbox Device Portal.',
      'Start Play Offline Session on your host machine so the LAN Bridge listens on :3551/:3552, then launch Fortnite on Xbox.',
    ],
  },
  {
    id: 'ps5_jailbroken',
    label: 'Jailbroken PS5 (etaHEN / kstuff + Itemzflow)',
    family: 'Consoles (LAN Bridge)',
    requiresLanBridge: true,
    artifact: 'Loose Folder + Itemzflow (No .pkg)',
    notes: [
      'Skip .pkg building on native PS5 dumps (repacked .pkg fails with CE-100028-1 / license errors).',
      'Use etaHEN + kstuff + Itemzflow with your unpacked game folder over FTP (/data/games/ProjectR/) or exFAT USB (/mnt/usb0/ProjectR/).',
    ],
    tutorialSteps: [
      'On your PS5, verify both etaHEN and kstuff are enabled in etaHEN Toolbox so decrypted eboot.bin runs cleanly.',
      'On your host PC/Mac/Linux machine, select Jailbroken PS5, enter your Host LAN IP, click Export Device Config, and start Play Offline Session.',
      'Copy the unpacked decrypted game folder (no .pkg) over FTP (:1337/:2121) to /data/games/ProjectR/ or exFAT USB /mnt/usb0/ProjectR/.',
      'Copy DefaultEngine.ini into FortniteGame/Saved/Config/PS5/ (and FortniteGame/Config/), then open Itemzflow -> Scan Path -> Change App Type (PS5 App) -> Launch.',
    ],
  },
];

type ActiveView = 'bot-linking' | 'slash-commands' | 'devices' | 'suite-map';
type CommandCategoryFilter = 'All' | SlashCommandSpec['category'];

export default function App() {
  const [activeView, setActiveView] = useState<ActiveView>('bot-linking');
  const [status, setStatus] = useState<AuthStatusResponse | null>(null);
  const [loadingStatus, setLoadingStatus] = useState(true);
  const [connecting, setConnecting] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [noticeMsg, setNoticeMsg] = useState<string | null>(null);

  const [botClientId, setBotClientId] = useState('');
  const [selectedGuildId, setSelectedGuildId] = useState('');
  const [guildSearch, setGuildSearch] = useState('');
  const [selectedPermIds, setSelectedPermIds] = useState<string[]>(() =>
    BOT_PERMISSIONS.filter((p) => p.defaultEnabled).map((p) => p.id),
  );
  const [linkingGuild, setLinkingGuild] = useState(false);
  const [copiedKey, setCopiedKey] = useState<string | null>(null);
  const [slashCommands, setSlashCommands] = useState<SlashCommandSpec[]>([]);
  const [commandCategory, setCommandCategory] = useState<CommandCategoryFilter>('All');
  const [syncingCommands, setSyncingCommands] = useState(false);
  const [selectedDeviceId, setSelectedDeviceId] = useState<string>('mac_apple');
  const [lanHostIp, setLanHostIp] = useState<string>('192.168.1.50');

  const popupRef = useRef<Window | null>(null);
  const pollTimerRef = useRef<number | null>(null);

  const stopPolling = useCallback(() => {
    if (pollTimerRef.current !== null) {
      window.clearInterval(pollTimerRef.current);
      pollTimerRef.current = null;
    }
  }, []);

  const loadStatus = useCallback(async () => {
    setLoadingStatus(true);
    try {
      const resp = await fetch('/api/auth/status', { credentials: 'include' });
      if (!resp.ok) {
        throw new Error('Could not query Discord link status');
      }
      const data = (await resp.json()) as AuthStatusResponse;
      setStatus(data);
      if (data.configuredClientId && !botClientId) {
        setBotClientId(data.configuredClientId);
      }
      if (data.linkedBinding) {
        setSelectedGuildId(data.linkedBinding.guildId);
        if (data.linkedBinding.botClientId) {
          setBotClientId(data.linkedBinding.botClientId);
        }
      } else if (data.guilds.length > 0 && !selectedGuildId) {
        const firstManageable = data.guilds.find((g) => g.canManage) || data.guilds[0];
        setSelectedGuildId(firstManageable.id);
      }
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : 'Status check failed');
    } finally {
      setLoadingStatus(false);
    }
  }, [botClientId, selectedGuildId]);

  useEffect(() => {
    void loadStatus();
    void (async () => {
      try {
        const resp = await fetch('/api/bot/commands');
        if (resp.ok) {
          const data = (await resp.json()) as { commands?: SlashCommandSpec[] };
          if (Array.isArray(data.commands)) {
            setSlashCommands(data.commands);
          }
        }
      } catch {
        // Non-blocking metadata load
      }
    })();
  }, [loadStatus]);

  useEffect(() => {
    const handleMessage = (event: MessageEvent) => {
      if (!isTrustedOAuthOrigin(event.origin)) return;
      if (!popupRef.current || event.source !== popupRef.current) return;

      if (event.data?.type === 'OAUTH_AUTH_SUCCESS') {
        stopPolling();
        popupRef.current = null;
        setConnecting(false);
        setErrorMsg(null);
        setNoticeMsg('Discord account connected. Select a server below to link and invite your bot.');
        void loadStatus();
      } else if (event.data?.type === 'OAUTH_AUTH_ERROR') {
        stopPolling();
        popupRef.current = null;
        setConnecting(false);
        setErrorMsg(event.data.error || 'Discord authentication failed.');
      }
    };

    window.addEventListener('message', handleMessage);
    return () => {
      window.removeEventListener('message', handleMessage);
      stopPolling();
    };
  }, [loadStatus, stopPolling]);

  const handleConnectDiscord = async (withBotInvite = false) => {
    setErrorMsg(null);
    setNoticeMsg(null);
    setConnecting(true);
    try {
      const endpoint = withBotInvite
        ? `/api/bot/invite-url?${new URLSearchParams({
            permissions: permissionsMask,
            ...(selectedGuildId ? { guild_id: selectedGuildId } : {}),
          }).toString()}`
        : '/api/auth/url';

      const resp = await fetch(endpoint, { credentials: 'include' });
      const data = (await resp.json()) as { url?: string; error?: string };
      if (!resp.ok || !data.url) {
        throw new Error(data.error || 'Discord OAuth is not configured yet.');
      }

      const popup = window.open(data.url, 'oauth_popup', 'width=620,height=760');
      if (!popup) {
        setConnecting(false);
        setErrorMsg('Popup was blocked by your browser. Allow popups to link your Discord account.');
        return;
      }

      popupRef.current = popup;
      stopPolling();
      pollTimerRef.current = window.setInterval(async () => {
        if (!popup.closed) return;
        stopPolling();
        popupRef.current = null;
        setConnecting(false);
        try {
          const check = await fetch('/api/auth/status', { credentials: 'include' });
          if (check.ok) {
            const payload = (await check.json()) as AuthStatusResponse;
            if (payload.connected) {
              setStatus(payload);
              void loadStatus();
            }
          }
        } catch {
          // Ignore transient polling error when popup closes manually
        }
      }, 500);
    } catch (err) {
      setConnecting(false);
      setErrorMsg(err instanceof Error ? err.message : 'Unable to start Discord OAuth');
    }
  };

  const handleDisconnect = async () => {
    setErrorMsg(null);
    setNoticeMsg(null);
    try {
      await fetch('/api/auth/logout', { method: 'POST', credentials: 'include' });
      setSelectedGuildId('');
      await loadStatus();
      setNoticeMsg('Discord session disconnected.');
    } catch {
      setErrorMsg('Failed to disconnect Discord session.');
    }
  };

  const permissionsMask = useMemo(() => {
    let mask = 0n;
    for (const perm of BOT_PERMISSIONS) {
      if (selectedPermIds.includes(perm.id)) {
        mask |= perm.bit;
      }
    }
    return mask.toString();
  }, [selectedPermIds]);

  const validClientId = /^\d{17,22}$/.test(botClientId.trim());

  const inviteUrl = useMemo(() => {
    if (!validClientId) return '';
    const params = new URLSearchParams({
      client_id: botClientId.trim(),
      permissions: permissionsMask,
      integration_type: '0',
      scope: 'bot applications.commands',
    });
    if (selectedGuildId && /^\d{17,22}$/.test(selectedGuildId)) {
      params.set('guild_id', selectedGuildId);
      params.set('disable_guild_select', 'false');
    }
    return `https://discord.com/oauth2/authorize?${params.toString()}`;
  }, [botClientId, permissionsMask, selectedGuildId, validClientId]);

  const filteredGuilds = useMemo(() => {
    if (!status?.guilds) return [];
    const q = guildSearch.trim().toLowerCase();
    if (!q) return status.guilds;
    return status.guilds.filter(
      (g) => g.name.toLowerCase().includes(q) || g.id.includes(q),
    );
  }, [guildSearch, status?.guilds]);

  const selectedGuild = useMemo(
    () => status?.guilds.find((g) => g.id === selectedGuildId) ?? null,
    [selectedGuildId, status?.guilds],
  );

  const handleBindServer = async (guild: DiscordGuild) => {
    setSelectedGuildId(guild.id);
    if (!validClientId) {
      setErrorMsg('Enter your numeric Discord Application Client ID before binding a server.');
      return;
    }
    setErrorMsg(null);
    setLinkingGuild(true);
    try {
      const resp = await fetch('/api/discord/link', {
        method: 'POST',
        credentials: 'include',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          guildId: guild.id,
          guildName: guild.name,
          botClientId: botClientId.trim(),
          permissionsMask,
        }),
      });
      const data = (await resp.json()) as { ok?: boolean; error?: string };
      if (!resp.ok || !data.ok) {
        throw new Error(data.error || 'Failed to save server link');
      }
      setNoticeMsg(`Linked "${guild.name}" to Application ID ${botClientId.trim()}.`);
      await loadStatus();
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : 'Unable to link server');
    } finally {
      setLinkingGuild(false);
    }
  };

  const togglePermission = (id: string) => {
    setSelectedPermIds((prev) =>
      prev.includes(id) ? prev.filter((item) => item !== id) : [...prev, id],
    );
  };

  const copyText = async (key: string, text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      setCopiedKey(key);
      window.setTimeout(() => setCopiedKey(null), 1800);
    } catch {
      setErrorMsg('Clipboard write was denied by the browser.');
    }
  };

  const handleRegisterCommands = async (syncAll = true) => {
    setErrorMsg(null);
    setNoticeMsg(null);
    setSyncingCommands(true);
    try {
      const resp = await fetch('/api/bot/register-commands', {
        method: 'POST',
        credentials: 'include',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(
          syncAll
            ? { syncAll: true, guildId: 'all' }
            : { guildId: /^\d{17,22}$/.test(selectedGuildId) ? selectedGuildId : '' },
        ),
      });
      const data = (await resp.json()) as {
        ok?: boolean;
        count?: number;
        scope?: string;
        syncedGuilds?: Array<{ id: string; name: string; ok: boolean }>;
        error?: string;
      };
      if (!resp.ok || !data.ok) {
        throw new Error(data.error || 'Failed registering Discord slash commands.');
      }
      const guildCount = data.syncedGuilds?.filter((g) => g.ok).length ?? 0;
      setNoticeMsg(
        data.scope === 'all'
          ? `Synced ${data.count ?? 11} slash commands to your Bot globally and ${guildCount} joined server(s).`
          : `Synced ${data.count ?? 11} slash commands to Discord (${
              data.scope === 'guild' && selectedGuild ? selectedGuild.name : 'Global Application Scope'
            }).`,
      );
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : 'Unable to register Discord commands');
    } finally {
      setSyncingCommands(false);
    }
  };

  const filteredCommands = useMemo(() => {
    if (commandCategory === 'All') return slashCommands;
    return slashCommands.filter((cmd) => cmd.category === commandCategory);
  }, [commandCategory, slashCommands]);

  const activeDevice = useMemo(
    () => DEVICE_PLATFORMS.find((d) => d.id === selectedDeviceId) ?? DEVICE_PLATFORMS[0],
    [selectedDeviceId],
  );

  const effectiveLanIp = useMemo(() => {
    const clean = lanHostIp.trim();
    return /^(10\.|192\.168\.|172\.(1[6-9]|2\d|3[01])\.|127\.0\.0\.1)/.test(clean)
      ? clean
      : '127.0.0.1';
  }, [lanHostIp]);

  const deviceEngineIni = useMemo(() => {
    const host = activeDevice.requiresLanBridge ? effectiveLanIp : '127.0.0.1';
    return `[OnlineSubsystemMcp]\nMcpUrl="http://${host}:3551"\nXmppServerUrl="ws://${host}:3552"\n\n[OnlineSubsystemMcp.OnlineIdentityMcp]\nDomain="projectr.local"\n\n[/Script/Engine.NetworkSettings]\nn.VerifyPeer=False`;
  }, [activeDevice.requiresLanBridge, effectiveLanIp]);

  const devicePlatformToml = useMemo(() => {
    const lanEnabled = activeDevice.requiresLanBridge;
    const host = lanEnabled ? effectiveLanIp : '127.0.0.1';
    return `[platform]\ntarget_device = "${activeDevice.id}"\nlan_bridge_enabled = ${lanEnabled}\nlan_host_ip = "${host}"\ndisplay_preset = "auto"`;
  }, [activeDevice, effectiveLanIp]);

  const tomlSnippet = useMemo(() => {
    const idVal = validClientId ? botClientId.trim() : 'YOUR_DISCORD_APPLICATION_CLIENT_ID';
    const guildVal = /^\d{17,22}$/.test(selectedGuildId) ? selectedGuildId : '';
    return `[discord]\nenabled = true\nclient_id = "${idVal}"\nguild_id = "${guildVal}"\nbot_token_env = "DISCORD_BOT_TOKEN"\nipc_port = 3554\npresence_update_secs = 15`;
  }, [botClientId, selectedGuildId, validClientId]);

  const powershellRunSnippet = useMemo(
    () =>
      `# Windows PowerShell:\n$env:DISCORD_BOT_TOKEN = "PASTE_BOT_TOKEN_HERE"\n.\\ProjectR-Bot.exe\n\n# macOS (M1–M6+ / Intel) & SteamOS Linux:\nexport DISCORD_BOT_TOKEN="PASTE_BOT_TOKEN_HERE"\n./ProjectR-Bot`,
    [],
  );

  return (
    <div className="min-h-screen bg-[#090d16] text-slate-100 flex flex-col md:flex-row">
      {/* Left Navigation Sidebar */}
      <aside className="w-full md:w-64 shrink-0 border-b md:border-b-0 md:border-r border-slate-800/90 bg-[#0c1220] flex flex-col justify-between">
        <div>
          <div className="px-5 py-4 border-b border-slate-800/90">
            <div className="text-sm font-semibold tracking-tight text-white">Project R</div>
            <div className="text-xs font-mono text-slate-400 mt-0.5">v1.0.0 – v31.40 Suite</div>
          </div>

          <nav className="p-3 space-y-1">
            <button
              type="button"
              onClick={() => setActiveView('bot-linking')}
              className={`w-full flex items-center gap-2.5 px-3 py-2 rounded-md text-sm font-medium transition-colors ${
                activeView === 'bot-linking'
                  ? 'bg-slate-800 text-white'
                  : 'text-slate-400 hover:text-slate-200 hover:bg-slate-800/50'
              }`}
            >
              <Link2 className="w-4 h-4 shrink-0 text-amber-400" />
              <span className="truncate">Discord Bot &amp; Servers</span>
            </button>
            <button
              type="button"
              onClick={() => setActiveView('slash-commands')}
              className={`w-full flex items-center gap-2.5 px-3 py-2 rounded-md text-sm font-medium transition-colors ${
                activeView === 'slash-commands'
                  ? 'bg-slate-800 text-white'
                  : 'text-slate-400 hover:text-slate-200 hover:bg-slate-800/50'
              }`}
            >
              <Terminal className="w-4 h-4 shrink-0 text-amber-400" />
              <span className="truncate">Slash Commands</span>
            </button>
            <button
              type="button"
              onClick={() => setActiveView('devices')}
              className={`w-full flex items-center gap-2.5 px-3 py-2 rounded-md text-sm font-medium transition-colors ${
                activeView === 'devices'
                  ? 'bg-slate-800 text-white'
                  : 'text-slate-400 hover:text-slate-200 hover:bg-slate-800/50'
              }`}
            >
              <Gamepad2 className="w-4 h-4 shrink-0 text-amber-400" />
              <span className="truncate">Hardware &amp; Tutorials</span>
            </button>
            <button
              type="button"
              onClick={() => setActiveView('suite-map')}
              className={`w-full flex items-center gap-2.5 px-3 py-2 rounded-md text-sm font-medium transition-colors ${
                activeView === 'suite-map'
                  ? 'bg-slate-800 text-white'
                  : 'text-slate-400 hover:text-slate-200 hover:bg-slate-800/50'
              }`}
            >
              <ShieldCheck className="w-4 h-4 shrink-0 text-amber-400" />
              <span className="truncate">Suite Architecture</span>
            </button>
          </nav>
        </div>

        <div className="p-4 border-t border-slate-800/90 text-xs space-y-2">
          <div className="flex items-center justify-between text-slate-400">
            <span>Account Link</span>
            <span className={status?.connected ? 'text-emerald-400 font-medium' : 'text-slate-400'}>
              {loadingStatus ? 'Checking' : status?.connected ? 'Connected' : 'Not Linked'}
            </span>
          </div>
          <div className="flex items-center justify-between text-slate-400">
            <span>Slash Commands</span>
            <span className="font-mono tabular-nums text-slate-300">{slashCommands.length || 11} Ready</span>
          </div>
          <div className="flex items-center justify-between text-slate-400">
            <span>Bot Bridge</span>
            <span className="font-mono tabular-nums text-slate-300">127.0.0.1:3554</span>
          </div>
        </div>
      </aside>

      {/* Main Content */}
      <div className="flex-1 min-w-0 flex flex-col">
        {/* Top Bar Contract */}
        <header className="h-14 px-6 border-b border-slate-800/90 bg-[#0c1220]/70 flex items-center justify-between gap-4">
          <div className="text-sm text-slate-300 truncate">
            <span className="text-slate-500">Project R /</span>{' '}
            <span className="font-medium text-white">
              {activeView === 'bot-linking'
                ? 'Discord Bot Linking & Server Invite'
                : activeView === 'slash-commands'
                  ? 'Launcher & Fortnite Slash Commands'
                  : activeView === 'devices'
                    ? 'Hardware Tutorials: Windows, Linux, Mac (M1–M6+), Handhelds, Xbox & PS5'
                    : 'Suite Binaries & Loopback Ports'}
            </span>
          </div>

          <div className="flex items-center gap-2.5 shrink-0">
            {status?.connected && status.user ? (
              <button
                type="button"
                onClick={handleDisconnect}
                className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md border border-slate-700 bg-slate-900 hover:bg-slate-800 text-xs font-medium text-slate-200 whitespace-nowrap shrink-0"
              >
                <LogOut className="w-3.5 h-3.5" />
                Disconnect {status.user.displayName}
              </button>
            ) : (
              <button
                type="button"
                onClick={() => void handleConnectDiscord(false)}
                disabled={connecting}
                className="inline-flex items-center gap-1.5 px-3.5 py-1.5 rounded-md bg-indigo-600 hover:bg-indigo-500 disabled:opacity-60 text-xs font-semibold text-white whitespace-nowrap shrink-0"
              >
                <Link2 className="w-3.5 h-3.5" />
                {connecting ? 'Connecting...' : 'Connect Discord Account'}
              </button>
            )}

            {validClientId && (
              <a
                href={inviteUrl}
                target="_blank"
                rel="noopener noreferrer"
                className="inline-flex items-center gap-1.5 px-3.5 py-1.5 rounded-md bg-amber-500 hover:bg-amber-400 text-xs font-semibold text-slate-950 whitespace-nowrap shrink-0"
              >
                <ExternalLink className="w-3.5 h-3.5" />
                Add Bot to Server
              </a>
            )}
          </div>
        </header>

        <main className="flex-1 p-6 max-w-6xl w-full mx-auto space-y-6">
          {errorMsg && (
            <div
              role="alert"
              className="border border-red-900/80 bg-red-950/40 text-red-200 px-4 py-3 rounded-md text-sm"
            >
              {errorMsg}
            </div>
          )}
          {noticeMsg && (
            <div className="border border-emerald-900/80 bg-emerald-950/40 text-emerald-200 px-4 py-3 rounded-md text-sm">
              {noticeMsg}
            </div>
          )}

          {activeView === 'bot-linking' ? (
            <>
              {/* Step 1 + Step 2 Flat Grid */}
              <section className="grid grid-cols-1 lg:grid-cols-2 gap-5">
                {/* Account & OAuth Card */}
                <div className="border border-slate-800 bg-[#0f172a] rounded-lg p-5 space-y-4">
                  <div className="flex items-start justify-between gap-3">
                    <div>
                      <h2 className="text-base font-semibold text-white">1. Link Discord Account</h2>
                      <p className="text-xs text-slate-400 mt-1">
                        Sign in with Discord OAuth to fetch servers where you have Administrator or Manage Server permission.
                      </p>
                    </div>
                  </div>

                  {status?.connected && status.user ? (
                    <div className="flex items-center justify-between gap-3 border border-slate-800 bg-slate-900/70 rounded-md p-3">
                      <div className="flex items-center gap-3 min-w-0">
                        {status.user.avatarUrl ? (
                          <img
                            src={status.user.avatarUrl}
                            alt={status.user.displayName}
                            className="w-10 h-10 rounded-md object-cover border border-slate-700 shrink-0"
                          />
                        ) : (
                          <div className="w-10 h-10 rounded-md bg-indigo-600/20 border border-indigo-500/40 flex items-center justify-center text-sm font-semibold text-indigo-300 shrink-0">
                            {status.user.displayName.slice(0, 2).toUpperCase()}
                          </div>
                        )}
                        <div className="min-w-0">
                          <div className="text-sm font-semibold text-white truncate">
                            {status.user.displayName}
                          </div>
                          <div className="text-xs font-mono text-slate-400 truncate">
                            @{status.user.username} • ID {status.user.id}
                          </div>
                        </div>
                      </div>
                      <span className="text-xs font-medium text-emerald-400 shrink-0">Verified</span>
                    </div>
                  ) : (
                    <div className="border border-slate-800 bg-slate-900/50 rounded-md p-4 space-y-3">
                      <p className="text-xs text-slate-300 leading-relaxed">
                        {status && !status.oauthConfigured
                          ? 'Set DISCORD_CLIENT_ID and DISCORD_CLIENT_SECRET in AI Studio Settings > Secrets and register the callback URL below in the Discord Developer Portal.'
                          : 'Click Connect Discord Account to authorize read access to your Discord username and server list.'}
                      </p>
                      <button
                        type="button"
                        onClick={() => void handleConnectDiscord(false)}
                        disabled={connecting}
                        className="inline-flex items-center gap-2 px-3.5 py-2 rounded-md bg-indigo-600 hover:bg-indigo-500 disabled:opacity-60 text-xs font-semibold text-white"
                      >
                        <Link2 className="w-3.5 h-3.5" />
                        {connecting ? 'Waiting for Discord...' : 'Connect Discord Account'}
                      </button>
                    </div>
                  )}

                  {status?.linkedBinding && (
                    <div className="border border-amber-500/30 bg-amber-950/20 rounded-md p-3 text-xs space-y-1">
                      <div className="font-semibold text-amber-300">Active Server Binding</div>
                      <div className="text-slate-300">
                        Server: <span className="font-medium text-white">{status.linkedBinding.guildName}</span>{' '}
                        (<span className="font-mono">{status.linkedBinding.guildId}</span>)
                      </div>
                      <div className="text-slate-400 font-mono tabular-nums">
                        App ID {status.linkedBinding.botClientId} • Permissions {status.linkedBinding.permissionsMask}
                      </div>
                    </div>
                  )}
                </div>

                {/* Bot Invite & Permissions Builder */}
                <div className="border border-slate-800 bg-[#0f172a] rounded-lg p-5 space-y-4">
                  <div>
                    <h2 className="text-base font-semibold text-white">2. Bot Application &amp; Invite URL</h2>
                    <p className="text-xs text-slate-400 mt-1">
                      Enter your Discord Application Client ID (Snowflake) and choose bot permissions to invite ProjectR-Bot to your server.
                    </p>
                  </div>

                  <div className="space-y-1.5">
                    <label htmlFor="bot-client-id" className="block text-xs font-medium text-slate-300">
                      Discord Application Client ID
                    </label>
                    <input
                      id="bot-client-id"
                      type="text"
                      inputMode="numeric"
                      value={botClientId}
                      onChange={(e) => setBotClientId(e.target.value)}
                      placeholder="1290000000000000000"
                      className="w-full px-3 py-2 rounded-md border border-slate-700 bg-slate-950 text-sm font-mono tabular-nums text-white placeholder:text-slate-600 focus:outline-none focus:border-amber-400"
                    />
                  </div>

                  <div className="space-y-2">
                    <div className="flex items-center justify-between text-xs">
                      <span className="font-medium text-slate-300 flex items-center gap-1.5">
                        <SlidersHorizontal className="w-3.5 h-3.5 text-slate-400" />
                        Server Permissions
                      </span>
                      <span className="font-mono tabular-nums text-slate-400">Mask: {permissionsMask}</span>
                    </div>
                    <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                      {BOT_PERMISSIONS.map((perm) => {
                        const checked = selectedPermIds.includes(perm.id);
                        return (
                          <label
                            key={perm.id}
                            className="flex items-center gap-2 px-2.5 py-1.5 rounded border border-slate-800 bg-slate-900/60 text-xs text-slate-200 cursor-pointer hover:border-slate-700"
                          >
                            <input
                              type="checkbox"
                              checked={checked}
                              onChange={() => togglePermission(perm.id)}
                              className="accent-amber-400"
                            />
                            <span className="truncate">{perm.label}</span>
                          </label>
                        );
                      })}
                    </div>
                  </div>

                  <div className="pt-1 space-y-2.5">
                    <div className="flex flex-wrap items-center gap-2">
                      {status?.oauthConfigured && (
                        <button
                          type="button"
                          onClick={() => void handleConnectDiscord(true)}
                          disabled={connecting}
                          className="inline-flex items-center gap-1.5 px-4 py-2 rounded-md bg-indigo-600 hover:bg-indigo-500 disabled:opacity-60 text-xs font-semibold text-white"
                        >
                          <Link2 className="w-3.5 h-3.5" />
                          {selectedGuild ? `Authorize & Add Bot to ${selectedGuild.name}` : 'Add Bot via Code Grant'}
                        </button>
                      )}
                      {validClientId && (
                        <>
                          <a
                            href={inviteUrl}
                            target="_blank"
                            rel="noopener noreferrer"
                            className="inline-flex items-center gap-1.5 px-4 py-2 rounded-md bg-amber-500 hover:bg-amber-400 text-xs font-semibold text-slate-950"
                          >
                            <ExternalLink className="w-3.5 h-3.5" />
                            {selectedGuild ? `Direct Invite (${selectedGuild.name})` : 'Direct Bot Invite'}
                          </a>
                          <button
                            type="button"
                            onClick={() => void copyText('invite', inviteUrl)}
                            className="inline-flex items-center gap-1.5 px-3 py-2 rounded-md border border-slate-700 bg-slate-900 hover:bg-slate-800 text-xs font-medium text-slate-200"
                          >
                            {copiedKey === 'invite' ? <Check className="w-3.5 h-3.5 text-emerald-400" /> : <Copy className="w-3.5 h-3.5" />}
                            {copiedKey === 'invite' ? 'Copied Invite URL' : 'Copy Invite Link'}
                          </button>
                        </>
                      )}
                    </div>
                    <p className="text-[11px] text-slate-400 leading-relaxed">
                      If Discord says <span className="text-slate-200 font-medium">&quot;Integration requires code grant&quot;</span>: either use <span className="text-slate-200 font-medium">Add Bot via Code Grant</span> above, or open the Discord Developer Portal &rarr; <span className="text-slate-200">Bot &rarr; Authorization Flow</span> and turn <span className="text-slate-200 font-medium">Requires OAuth2 Code Grant</span> OFF for Direct Invite links.
                    </p>
                  </div>
                </div>
              </section>

              {/* Server Table */}
              <section className="border border-slate-800 bg-[#0f172a] rounded-lg overflow-hidden">
                <div className="px-5 py-4 border-b border-slate-800 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
                  <div>
                    <h2 className="text-base font-semibold text-white">3. Choose a Discord Server</h2>
                    <p className="text-xs text-slate-400 mt-0.5">
                      Pick which server you want pre-selected for bot installation and saved to your session binding.
                    </p>
                  </div>
                  <div className="relative w-full sm:w-64">
                    <Search className="w-3.5 h-3.5 text-slate-500 absolute left-3 top-1/2 -translate-y-1/2" />
                    <input
                      type="text"
                      value={guildSearch}
                      onChange={(e) => setGuildSearch(e.target.value)}
                      placeholder="Filter servers..."
                      className="w-full pl-8 pr-3 py-1.5 rounded-md border border-slate-700 bg-slate-950 text-xs text-white placeholder:text-slate-500 focus:outline-none focus:border-amber-400"
                    />
                  </div>
                </div>

                {!status?.connected ? (
                  <div className="p-8 text-center space-y-2">
                    <Server className="w-6 h-6 text-slate-500 mx-auto" />
                    <div className="text-sm font-medium text-slate-200">No Discord account linked</div>
                    <p className="text-xs text-slate-400 max-w-md mx-auto">
                      Connect your Discord account above to load your servers here, or enter your Bot Client ID and click Add Bot to Discord Server to pick a server directly on Discord.
                    </p>
                  </div>
                ) : filteredGuilds.length === 0 ? (
                  <div className="p-8 text-center text-xs text-slate-400">
                    No matching servers found for this Discord account.
                  </div>
                ) : (
                  <div className="overflow-x-auto">
                    <table className="w-full text-left border-collapse">
                      <thead>
                        <tr className="border-b border-slate-800 text-[11px] uppercase tracking-wider text-slate-400 bg-slate-900/40">
                          <th className="py-2.5 px-5 font-medium">Server</th>
                          <th className="py-2.5 px-4 font-medium">Server ID</th>
                          <th className="py-2.5 px-4 font-medium">Access</th>
                          <th className="py-2.5 px-5 font-medium text-right">Action</th>
                        </tr>
                      </thead>
                      <tbody className="divide-y divide-slate-800/70 text-xs">
                        {filteredGuilds.map((guild) => {
                          const isSelected = selectedGuildId === guild.id;
                          return (
                            <tr key={guild.id} className="hover:bg-slate-800/30">
                              <td className="py-2.5 px-5">
                                <div className="flex items-center gap-2.5">
                                  {guild.iconUrl ? (
                                    <img
                                      src={guild.iconUrl}
                                      alt={guild.name}
                                      className="w-7 h-7 rounded border border-slate-700 object-cover shrink-0"
                                    />
                                  ) : (
                                    <div className="w-7 h-7 rounded border border-slate-700 bg-slate-800 flex items-center justify-center text-[11px] font-semibold text-slate-300 shrink-0">
                                      {guild.name.slice(0, 2).toUpperCase()}
                                    </div>
                                  )}
                                  <span className="font-medium text-white truncate max-w-xs">{guild.name}</span>
                                </div>
                              </td>
                              <td className="py-2.5 px-4 font-mono tabular-nums text-slate-400">{guild.id}</td>
                              <td className="py-2.5 px-4">
                                <span
                                  className={
                                    guild.owner
                                      ? 'text-amber-300 font-medium'
                                      : guild.canManage
                                        ? 'text-emerald-400 font-medium'
                                        : 'text-slate-500'
                                  }
                                >
                                  {guild.owner ? 'Owner' : guild.canManage ? 'Can Add Bot' : 'Member Only'}
                                </span>
                              </td>
                              <td className="py-2.5 px-5 text-right">
                                <button
                                  type="button"
                                  disabled={!guild.canManage || linkingGuild}
                                  onClick={() => void handleBindServer(guild)}
                                  className={`px-3 py-1 rounded text-xs font-medium whitespace-nowrap ${
                                    isSelected
                                      ? 'bg-amber-500/20 border border-amber-400/50 text-amber-300'
                                      : 'border border-slate-700 bg-slate-900 hover:bg-slate-800 text-slate-200 disabled:opacity-40'
                                  }`}
                                >
                                  {isSelected ? 'Selected & Linked' : 'Select & Link'}
                                </button>
                              </td>
                            </tr>
                          );
                        })}
                      </tbody>
                    </table>
                  </div>
                )}
              </section>

              {/* ProjectR.toml Sync, Gateway Launch & OAuth Redirect Reference */}
              <section className="grid grid-cols-1 lg:grid-cols-2 gap-5">
                <div className="border border-slate-800 bg-[#0f172a] rounded-lg p-5 space-y-3">
                  <div className="flex items-center justify-between gap-2">
                    <h3 className="text-sm font-semibold text-white">Local ProjectR.toml [discord] Block</h3>
                    <button
                      type="button"
                      onClick={() => void copyText('toml', tomlSnippet)}
                      className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded border border-slate-700 bg-slate-900 hover:bg-slate-800 text-xs text-slate-200"
                    >
                      {copiedKey === 'toml' ? <Check className="w-3.5 h-3.5 text-emerald-400" /> : <Copy className="w-3.5 h-3.5" />}
                      {copiedKey === 'toml' ? 'Copied' : 'Copy'}
                    </button>
                  </div>
                  <p className="text-xs text-slate-400">
                    Paste this into <span className="font-mono text-slate-200">ProjectR.toml</span> next to <span className="font-mono text-slate-200">ProjectR-Bot.exe</span> so Gateway Slash Commands target your linked server immediately.
                  </p>
                  <pre className="p-3 rounded-md border border-slate-800 bg-slate-950 text-xs font-mono text-slate-200 overflow-x-auto">
                    {tomlSnippet}
                  </pre>
                </div>

                <div className="border border-slate-800 bg-[#0f172a] rounded-lg p-5 space-y-3">
                  <div className="flex items-center justify-between gap-2">
                    <h3 className="text-sm font-semibold text-white">Bring Bot Online on Windows</h3>
                    <button
                      type="button"
                      onClick={() => void copyText('ps', powershellRunSnippet)}
                      className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded border border-slate-700 bg-slate-900 hover:bg-slate-800 text-xs text-slate-200"
                    >
                      {copiedKey === 'ps' ? <Check className="w-3.5 h-3.5 text-emerald-400" /> : <Copy className="w-3.5 h-3.5" />}
                      {copiedKey === 'ps' ? 'Copied' : 'Copy PowerShell'}
                    </button>
                  </div>
                  <p className="text-xs text-slate-400">
                    Discord bots appear offline until a Gateway client connects with your <span className="text-slate-200">Bot Token</span>. Set the env var in PowerShell before launching <span className="font-mono text-slate-200">ProjectR-Launcher.exe</span> or <span className="font-mono text-slate-200">ProjectR-Bot.exe</span> to go online and auto-sync all 11 commands.
                  </p>
                  <pre className="p-3 rounded-md border border-slate-800 bg-slate-950 text-xs font-mono text-emerald-300 overflow-x-auto">
                    {powershellRunSnippet}
                  </pre>
                  <div className="pt-1 flex items-center justify-between gap-2 text-[11px] text-slate-400">
                    <span className="truncate font-mono text-amber-300/90">
                      Callback: {status?.redirectUri || `${window.location.origin}/auth/callback`}
                    </span>
                    {status?.redirectUri && (
                      <button
                        type="button"
                        onClick={() => void copyText('redirect', status.redirectUri)}
                        className="shrink-0 text-slate-300 hover:text-white underline"
                      >
                        {copiedKey === 'redirect' ? 'Copied' : 'Copy Redirect'}
                      </button>
                    )}
                  </div>
                </div>
              </section>
            </>
          ) : activeView === 'slash-commands' ? (
            <section className="space-y-5">
              <div className="border border-slate-800 bg-[#0f172a] rounded-lg p-5 flex flex-col md:flex-row md:items-center justify-between gap-4">
                <div className="space-y-1">
                  <h2 className="text-base font-semibold text-white">
                    Launcher &amp; Game Slash Commands ({slashCommands.length || 11})
                  </h2>
                  <p className="text-xs text-slate-400 max-w-2xl">
                    Run these slash commands in your Discord server while <span className="font-mono text-slate-200">ProjectR-Bot</span>, <span className="font-mono text-slate-200">ProjectR-Backend</span>, and <span className="font-mono text-slate-200">ProjectR-Launcher</span> are active on Windows, macOS, or Linux.
                  </p>
                </div>
                <div className="flex flex-wrap items-center gap-2 shrink-0">
                  <button
                    type="button"
                    disabled={!status?.connected || !status?.hasBotToken || syncingCommands}
                    onClick={() => void handleRegisterCommands(true)}
                    className="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-md bg-amber-500 hover:bg-amber-400 disabled:opacity-45 text-xs font-semibold text-slate-950 whitespace-nowrap"
                  >
                    <RefreshCw className={`w-3.5 h-3.5 ${syncingCommands ? 'animate-spin' : ''}`} />
                    {syncingCommands ? 'Syncing Commands...' : 'Push Commands to Bot & All Servers'}
                  </button>
                </div>
              </div>

              {!status?.hasBotToken && (
                <div className="border border-slate-800 bg-slate-900/60 rounded-lg px-4 py-3 text-xs text-slate-300 leading-relaxed">
                  <span className="font-semibold text-white">Auto-sync on Launch:</span> Whenever you launch <span className="font-mono text-amber-300">ProjectR-Bot</span> with <span className="font-mono text-slate-200">DISCORD_BOT_TOKEN</span> set, it connects to Discord Gateway (marking the bot online) and registers all 11 commands automatically.
                </div>
              )}

              <div className="border border-slate-800 bg-[#0f172a] rounded-lg overflow-hidden">
                <div className="px-5 py-3 border-b border-slate-800 flex flex-wrap items-center gap-4 bg-slate-900/40">
                  {(['All', 'Launcher', 'Game & Locker', 'Shop & STW', 'Diagnostics'] as CommandCategoryFilter[]).map(
                    (cat) => (
                      <button
                        key={cat}
                        type="button"
                        onClick={() => setCommandCategory(cat)}
                        className={`pb-1 text-xs font-medium border-b-2 transition-colors ${
                          commandCategory === cat
                            ? 'border-amber-400 text-white'
                            : 'border-transparent text-slate-400 hover:text-slate-200'
                        }`}
                      >
                        {cat}
                      </button>
                    ),
                  )}
                </div>

                <div className="overflow-x-auto">
                  <table className="w-full text-left border-collapse">
                    <thead>
                      <tr className="border-b border-slate-800 text-[11px] uppercase tracking-wider text-slate-400 bg-slate-900/30">
                        <th className="py-2.5 px-5 font-medium">Command</th>
                        <th className="py-2.5 px-4 font-medium">Area</th>
                        <th className="py-2.5 px-4 font-medium">Action in Launcher / Fortnite</th>
                        <th className="py-2.5 px-5 font-medium">Example Usage</th>
                      </tr>
                    </thead>
                    <tbody className="divide-y divide-slate-800/70 text-xs">
                      {filteredCommands.map((cmd) => (
                        <tr key={cmd.name} className="hover:bg-slate-800/30 align-top">
                          <td className="py-3 px-5 whitespace-nowrap">
                            <span className="font-mono font-semibold text-amber-300">/{cmd.name}</span>
                            {cmd.options && cmd.options.length > 0 && (
                              <div className="text-[11px] font-mono text-slate-400 mt-1">
                                {cmd.options.map((o) => (o.required ? `<${o.name}>` : `[${o.name}]`)).join(' ')}
                              </div>
                            )}
                          </td>
                          <td className="py-3 px-4 text-slate-300 whitespace-nowrap">{cmd.category}</td>
                          <td className="py-3 px-4 text-slate-300">{cmd.description}</td>
                          <td className="py-3 px-5 font-mono text-[11px] text-slate-400">
                            <div className="flex items-center justify-between gap-2">
                              <span className="truncate max-w-xs">{cmd.example}</span>
                              <button
                                type="button"
                                onClick={() => void copyText(`cmd-${cmd.name}`, cmd.example)}
                                className="shrink-0 p-1 rounded border border-slate-800 hover:border-slate-700 text-slate-300"
                                title="Copy command example"
                              >
                                {copiedKey === `cmd-${cmd.name}` ? (
                                  <Check className="w-3 h-3 text-emerald-400" />
                                ) : (
                                  <Copy className="w-3 h-3" />
                                )}
                              </button>
                            </div>
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              </div>
            </section>
          ) : activeView === 'devices' ? (
            <section className="space-y-5">
              <div className="border border-slate-800 bg-[#0f172a] rounded-lg p-5 space-y-4">
                <div className="flex flex-col md:flex-row md:items-center justify-between gap-4">
                  <div>
                    <h2 className="text-base font-semibold text-white">Supported Hardware &amp; Setup Tutorials</h2>
                    <p className="text-xs text-slate-400 mt-1">
                      Select any device below for its complete step-by-step install tutorial, LAN Bridge settings, and generated <span className="font-mono text-slate-200">DefaultEngine.ini</span>.
                    </p>
                  </div>
                  <div className="flex items-center gap-2 shrink-0">
                    <label htmlFor="lan-host-ip" className="text-xs text-slate-400 whitespace-nowrap">
                      Host LAN IP
                    </label>
                    <input
                      id="lan-host-ip"
                      type="text"
                      value={lanHostIp}
                      onChange={(e) => setLanHostIp(e.target.value)}
                      placeholder="192.168.1.50"
                      className="w-36 px-2.5 py-1.5 rounded-md border border-slate-700 bg-slate-950 text-xs font-mono tabular-nums text-white focus:outline-none focus:border-amber-400"
                    />
                  </div>
                </div>

                <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-3">
                  {DEVICE_PLATFORMS.map((dev) => {
                    const active = dev.id === activeDevice.id;
                    return (
                      <button
                        key={dev.id}
                        type="button"
                        onClick={() => setSelectedDeviceId(dev.id)}
                        className={`text-left p-3.5 rounded-md border transition-colors ${
                          active
                            ? 'border-amber-400/70 bg-amber-950/20'
                            : 'border-slate-800 bg-slate-900/50 hover:border-slate-700'
                        }`}
                      >
                        <div className="text-[11px] font-mono uppercase tracking-wider text-slate-400">
                          {dev.family}
                        </div>
                        <div className="text-sm font-semibold text-white mt-0.5">{dev.label}</div>
                        <div className="text-[11px] text-amber-300 font-mono mt-1">{dev.artifact}</div>
                      </button>
                    );
                  })}
                </div>
              </div>

              {/* Full Step-by-Step Tutorial Card for Selected Hardware */}
              <div className="border border-slate-800 bg-[#0f172a] rounded-lg p-5 space-y-4">
                <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-2">
                  <div>
                    <h3 className="text-sm font-semibold text-white">
                      Step-by-Step Tutorial: {activeDevice.label}
                    </h3>
                    <p className="text-xs text-slate-400 mt-0.5">
                      Required release download: <span className="font-mono text-amber-300">{activeDevice.artifact}</span>
                    </p>
                  </div>
                  {activeDevice.terminalSnippet && (
                    <button
                      type="button"
                      onClick={() => void copyText('tutorial-cmd', activeDevice.terminalSnippet || '')}
                      className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded border border-slate-700 bg-slate-900 hover:bg-slate-800 text-xs text-slate-200 self-start"
                    >
                      {copiedKey === 'tutorial-cmd' ? (
                        <Check className="w-3.5 h-3.5 text-emerald-400" />
                      ) : (
                        <Copy className="w-3.5 h-3.5" />
                      )}
                      {copiedKey === 'tutorial-cmd' ? 'Copied Commands' : 'Copy Commands / Flags'}
                    </button>
                  )}
                </div>

                <ol className="space-y-2 text-xs text-slate-200 list-decimal pl-5 leading-relaxed">
                  {activeDevice.tutorialSteps.map((step) => (
                    <li key={step}>{step}</li>
                  ))}
                </ol>

                {activeDevice.terminalSnippet && (
                  <pre className="p-3 rounded-md border border-slate-800 bg-slate-950 text-xs font-mono text-emerald-300 overflow-x-auto">
                    {activeDevice.terminalSnippet}
                  </pre>
                )}
              </div>

              <div className="grid grid-cols-1 lg:grid-cols-2 gap-5">
                <div className="border border-slate-800 bg-[#0f172a] rounded-lg p-5 space-y-3">
                  <div className="flex items-center justify-between gap-2">
                    <h3 className="text-sm font-semibold text-white">
                      {activeDevice.label} — Setup Notes
                    </h3>
                    <button
                      type="button"
                      onClick={() => void copyText('platform-toml', devicePlatformToml)}
                      className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded border border-slate-700 bg-slate-900 hover:bg-slate-800 text-xs text-slate-200"
                    >
                      {copiedKey === 'platform-toml' ? <Check className="w-3.5 h-3.5 text-emerald-400" /> : <Copy className="w-3.5 h-3.5" />}
                      {copiedKey === 'platform-toml' ? 'Copied' : 'Copy [platform]'}
                    </button>
                  </div>
                  <ul className="space-y-2 text-xs text-slate-300 list-disc pl-4">
                    {activeDevice.notes.map((line) => (
                      <li key={line}>{line}</li>
                    ))}
                  </ul>
                  <pre className="p-3 rounded-md border border-slate-800 bg-slate-950 text-xs font-mono text-slate-200 overflow-x-auto">
                    {devicePlatformToml}
                  </pre>
                </div>

                <div className="border border-slate-800 bg-[#0f172a] rounded-lg p-5 space-y-3">
                  <div className="flex items-center justify-between gap-2">
                    <h3 className="text-sm font-semibold text-white">Generated DefaultEngine.ini Override</h3>
                    <button
                      type="button"
                      onClick={() => void copyText('engine-ini', deviceEngineIni)}
                      className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded border border-slate-700 bg-slate-900 hover:bg-slate-800 text-xs text-slate-200"
                    >
                      {copiedKey === 'engine-ini' ? <Check className="w-3.5 h-3.5 text-emerald-400" /> : <Copy className="w-3.5 h-3.5" />}
                      {copiedKey === 'engine-ini' ? 'Copied INI' : 'Copy INI'}
                    </button>
                  </div>
                  <p className="text-xs text-slate-400">
                    {activeDevice.requiresLanBridge
                      ? `Points ${activeDevice.label} directly at your host LAN bridge (${effectiveLanIp}:3551 HTTP & :3552 XMPP).`
                      : `Runs locally on 127.0.0.1 loopback for ${activeDevice.label}. Or run /platform inside Discord to update live.`}
                  </p>
                  <pre className="p-3 rounded-md border border-slate-800 bg-slate-950 text-xs font-mono text-emerald-300 overflow-x-auto">
                    {deviceEngineIni}
                  </pre>
                </div>
              </div>

              {activeDevice.id === 'ps5_jailbroken' && (
                <div className="border border-amber-500/30 bg-[#0f172a] rounded-lg p-5 space-y-4">
                  <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-2">
                    <div>
                      <h3 className="text-sm font-semibold text-amber-300">
                        PS5 .pkg Error Fix — Run Unpacked via Itemzflow + etaHEN / kstuff
                      </h3>
                      <p className="text-xs text-slate-400 mt-0.5">
                        Repacking native PS5 Fortnite builds into a retail <span className="font-mono text-slate-200">.pkg</span> fails with <span className="font-mono text-red-300">CE-100028-1</span> / keystone / encryption errors. Skip <span className="font-mono text-slate-200">.pkg</span> and launch the unpacked decrypted folder directly:
                      </p>
                    </div>
                  </div>
                  <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
                    <ol className="text-xs text-slate-300 space-y-2 list-decimal pl-4">
                      <li>
                        Enable <span className="font-mono text-white">etaHEN</span> + <span className="font-mono text-white">kstuff</span> in PS5 <span className="font-mono text-slate-200">etaHEN Toolbox</span> so decrypted <span className="font-mono text-slate-200">eboot.bin</span> runs without a retail `.pkg`.
                      </li>
                      <li>
                        Copy the unpacked folder (<span className="font-mono text-slate-200">eboot.bin, sce_sys/, FortniteGame/, Engine/</span>) over FTP (port <span className="font-mono text-slate-200">1337/2121</span>) to <span className="font-mono text-amber-300">/data/games/ProjectR/</span> or exFAT USB <span className="font-mono text-amber-300">/mnt/usb0/ProjectR/</span>.
                      </li>
                      <li>
                        Place the generated <span className="font-mono text-slate-200">DefaultEngine.ini</span> into <span className="font-mono text-slate-200">FortniteGame/Saved/Config/PS5/</span> and <span className="font-mono text-slate-200">FortniteGame/Config/</span>.
                      </li>
                      <li>
                        Open <span className="font-mono text-white">Itemzflow</span> &rarr; <span className="font-mono text-slate-200">Scan / Add Path</span> &rarr; <span className="font-mono text-slate-200">Change App Type: PS5 App</span> (or <span className="font-mono text-slate-200">PS4 App</span> for older PS4-compat dumps) &rarr; <span className="font-mono text-emerald-300">Launch</span>.
                      </li>
                    </ol>
                    <div className="space-y-2">
                      <div className="flex items-center justify-between">
                        <span className="text-xs font-medium text-slate-300">
                          Optional <span className="font-mono">sce_sys/param.json</span> (for Itemzflow)
                        </span>
                        <button
                          type="button"
                          onClick={() =>
                            void copyText(
                              'ps5-param',
                              `{\n  "applicationCategoryType": 0,\n  "contentId": "UP1477-PPSA01922_00-PROJECTROFFLINE0",\n  "localizedParameters": {\n    "defaultLanguage": "en-US",\n    "en-US": { "titleName": "Project R Offline" }\n  },\n  "titleId": "PPSA01922",\n  "contentVersion": "01.000.000"\n}`,
                            )
                          }
                          className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded border border-slate-700 bg-slate-900 hover:bg-slate-800 text-xs text-slate-200"
                        >
                          {copiedKey === 'ps5-param' ? (
                            <Check className="w-3.5 h-3.5 text-emerald-400" />
                          ) : (
                            <Copy className="w-3.5 h-3.5" />
                          )}
                          {copiedKey === 'ps5-param' ? 'Copied JSON' : 'Copy param.json'}
                        </button>
                      </div>
                      <pre className="p-3 rounded-md border border-slate-800 bg-slate-950 text-[11px] font-mono text-slate-200 overflow-x-auto">
{`{
  "applicationCategoryType": 0,
  "contentId": "UP1477-PPSA01922_00-PROJECTROFFLINE0",
  "localizedParameters": {
    "defaultLanguage": "en-US",
    "en-US": { "titleName": "Project R Offline" }
  },
  "titleId": "PPSA01922",
  "contentVersion": "01.000.000"
}`}
                      </pre>
                    </div>
                  </div>
                </div>
              )}
            </section>
          ) : (
            <section className="border border-slate-800 bg-[#0f172a] rounded-lg overflow-hidden">
              <div className="px-5 py-4 border-b border-slate-800">
                <h2 className="text-base font-semibold text-white">Project R Suite Architecture (v1.0.0 – v31.40)</h2>
                <p className="text-xs text-slate-400 mt-0.5">
                  Strict loopback bindings across Rust, C++20 MSVC, and .NET 10 components supporting Chapter 1 through Chapter 5 Season 4.
                </p>
              </div>
              <div className="overflow-x-auto">
                <table className="w-full text-left border-collapse">
                  <thead>
                    <tr className="border-b border-slate-800 text-[11px] uppercase tracking-wider text-slate-400 bg-slate-900/40">
                      <th className="py-2.5 px-5 font-medium">Module</th>
                      <th className="py-2.5 px-4 font-medium">Artifact</th>
                      <th className="py-2.5 px-4 font-medium">Loopback / Host</th>
                      <th className="py-2.5 px-5 font-medium">Capabilities</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-slate-800/70 text-xs">
                    {SUITE_MODULES.map((mod) => (
                      <tr key={mod.name} className="hover:bg-slate-800/30">
                        <td className="py-3 px-5 font-mono font-medium text-white whitespace-nowrap">{mod.name}</td>
                        <td className="py-3 px-4 font-mono text-amber-300 whitespace-nowrap">{mod.output}</td>
                        <td className="py-3 px-4 font-mono tabular-nums text-slate-300 whitespace-nowrap">{mod.endpoint}</td>
                        <td className="py-3 px-5 text-slate-400">{mod.scope}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </section>
          )}
        </main>
      </div>
    </div>
  );
}
