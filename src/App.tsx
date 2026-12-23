import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Check,
  Coins,
  Copy,
  Download,
  ExternalLink,
  Gamepad2,
  Link2,
  LogOut,
  Plus,
  RefreshCw,
  Search,
  Server,
  ShieldCheck,
  ShoppingBag,
  SlidersHorizontal,
  Terminal,
  Trash2,
  Trophy,
} from 'lucide-react';
import { isTrustedOAuthOrigin } from './lib/oauthOrigin';
import { LockerCheckerPanel } from './components/LockerCheckerPanel';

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

interface LockerItem {
  templateId: string;
  name: string;
  category: 'Outfit' | 'Back Bling' | 'Pickaxe' | 'Glider' | 'Emote' | 'Wrap' | 'Kicks' | 'Vehicle' | 'Instrument' | 'Other';
  rarity: 'Common' | 'Uncommon' | 'Rare' | 'Epic' | 'Legendary' | 'Icon' | 'Marvel' | 'Gaming';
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

interface ShopCatalogOffer {
  offerId: string;
  title: string;
  description: string;
  section: 'Featured' | 'Daily' | 'Curated Bundles';
  templateId: string;
  category: LockerItem['category'];
  rarity: LockerItem['rarity'];
  priceVbucks: number;
}

interface StwMission {
  zone: string;
  missionName: string;
  powerLevel: number;
  vbucksReward: number;
}

interface PortalVaultState {
  accountId: string;
  displayName: string;
  buildVersion: string;
  progressionMode: 'unlock_all' | 'progression';
  vbucks: number;
  returnTickets: number;
  battlePassLevel: number;
  xp: number;
  solidGoldPeelyPercent: number;
  scratched8BallPercent: number;
  stwPowerLevel: number;
  stwTwinePeaksUnlocked: boolean;
  targetDevice: string;
  lanHostIp: string;
  playlistId: string;
  botCount: number;
  launcherPendingAction: string | null;
  sessionActive: boolean;
  lastModifiedBy: string;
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
  shopRotationId: string;
  shopRotatedAt: string;
  shopOffers: ShopCatalogOffer[];
}

interface BotGatewayStatus {
  enabled: boolean;
  connected: boolean;
  botTag: string | null;
  lastError: string | null;
  connectedAt: string | null;
  handledInteractions: number;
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
    scope: 'OT1 – v44.10 presets, AccountVault, MCP profiles, Locker V4, ShopAI, Shield',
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
    scope: 'Discord Gateway v10 bot, 20 Slash Commands (/help, /play, /search, /buy, /loadout, etc.) & Rich Presence',
  },
  {
    name: 'project-r-gameserver',
    output: 'ProjectR_GS.dll',
    endpoint: '127.0.0.1:7777 (60 Hz UDP)',
    scope: 'C++20 UE reflection server, BR/ZB/Reload/Creative/STW, bots/NPCs/bosses (best-effort), Match Rewards, live events',
  },
  {
    name: 'project-r-backporter',
    output: 'project-r-backporter.exe',
    endpoint: '.NET 10 CLI (~mods/)',
    scope: 'UE4/UE5 cosmetic/Kicks extraction and downgrade to target build version',
  },
];

interface IosStatus {
  platform: string;
  label: string;
  bundleIdentifier: string;
  version: string;
  publicBaseUrl: string;
  ipaAvailable: boolean;
  rootCaAvailable: boolean;
  ipaUrl: string;
  rootCaUrl: string;
  manifestUrl: string;
  otaInstallUrl: string;
  patchScriptUrl: string;
  distHint: string;
}

interface DevicePlatformSpec {
  id: string;
  label: string;
  family:
    | 'Windows & Laptops'
    | 'Workstations'
    | 'Linux & Handhelds'
    | 'Apple (Mac)'
    | 'Apple (iOS)'
    | 'Android (APK)'
    | 'Nintendo (Homebrew)'
    | 'Consoles (LAN Bridge)';
  requiresLanBridge: boolean;
  artifact: string;
  notes: string[];
  tutorialSteps: string[];
  terminalSnippet?: string;
}

function isPrivateLanIp(raw: string): boolean {
  const clean = raw.trim();
  if (clean === '127.0.0.1') return true;
  if (!/^(\d{1,3}\.){3}\d{1,3}$/.test(clean)) return false;
  const octets = clean.split('.').map((part) => Number(part));
  if (octets.some((o) => !Number.isInteger(o) || o < 0 || o > 255)) return false;
  const [a, b] = octets;
  return (
    a === 10 ||
    (a === 192 && b === 168) ||
    (a === 172 && b >= 16 && b <= 31) ||
    (a === 100 && b >= 64 && b <= 127)
  );
}

const DEVICE_PLATFORMS: DevicePlatformSpec[] = [
  {
    id: 'windows_desktop',
    label: 'Windows Desktop (x64)',
    family: 'Windows & Laptops',
    requiresLanBridge: false,
    artifact: 'ProjectR-Windows-PC-Handheld.zip',
    notes: [
      'Direct local DX12 / Nanite / Lumen (UE5) or DX11/DX12 (UE4) playback on 127.0.0.1.',
      'Injects ProjectR_Hook.dll + ProjectR_GS.dll side-by-side with isolated Saved_ProjectR_* saves.',
    ],
    tutorialSteps: [
      'Download ProjectR-Windows-PC-Handheld.zip from GitHub Releases and extract everything into C:\\ProjectR\\.',
      'Keep any archived Fortnite build (OT1 – v44.10) containing FortniteClient-Win64-Shipping.exe.',
      'Right-click ProjectR-Launcher.exe -> Run as Administrator, browse to your Fortnite folder, and click Auto-Detect Version.',
      'Click Prepare & Clone Client once, pick your Playlist and Bot Fill (0–99), and click Play Offline Session.',
    ],
    terminalSnippet:
      '.\\ProjectR-Launcher.exe --e2e-test --mock-verify\n# Or launch ProjectR-Bot alongside:\n$env:DISCORD_BOT_TOKEN = "YOUR_BOT_TOKEN"; .\\ProjectR-Bot.exe',
  },
  {
    id: 'gaming_laptop',
    label: 'Gaming Laptop (144Hz–240Hz DX12)',
    family: 'Windows & Laptops',
    requiresLanBridge: false,
    artifact: 'ProjectR-Windows-PC-Handheld.zip',
    notes: [
      'Pre-tuned 1080p Borderless 144Hz+ DX12 profile with VSync disabled for low-latency laptop panels.',
      'Supports full Locker V4, ShopAI, STW PL 145, and 0–99 Bot Fill.',
    ],
    tutorialSteps: [
      'Plug in AC power, switch your laptop to Performance/Turbo mode, and enable Discrete GPU / MUX if supported.',
      'Extract ProjectR-Windows-PC-Handheld.zip to C:\\ProjectR\\ and run ProjectR-Launcher.exe as Administrator.',
      'Select Gaming Laptop (144Hz–240Hz DX12) in Play & Setup and click Prepare & Clone Client.',
      'Optional: under Windows Settings -> Display -> Graphics, set ProjectRClient-Win64-Shipping.exe to High Performance GPU.',
    ],
  },
  {
    id: 'workstation_desktop',
    label: 'Workstation Desktop (Xeon / Threadripper / RTX / Radeon Pro)',
    family: 'Workstations',
    requiresLanBridge: false,
    artifact: 'ProjectR-Windows-PC-Handheld.zip / ProjectR-Linux-SteamDeck.tar.gz',
    notes: [
      'High-end profile: 4K (3840×2160) DX12, VSync off, 240 FPS limit for Xeon / Threadripper / Core i9 / Ryzen 9 workstations with RTX or Radeon Pro GPUs.',
      'Runs the local backend, launcher, and game on 127.0.0.1 with Unlock All, ShopAI, STW PL 145, and 0–99 Bot Fill.',
    ],
    tutorialSteps: [
      'Download ProjectR-Windows-PC-Handheld.zip (or ProjectR-Linux-SteamDeck.tar.gz for a Linux workstation) and extract it to C:\\ProjectR\\ or ~/Applications/ProjectR/.',
      'Keep your archived Fortnite build with FortniteClient-Win64-Shipping.exe on a fast SSD.',
      'Run ProjectR-Launcher, browse to the build folder, select Workstation Desktop, and click Prepare & Clone Client.',
      'Click Play Offline Session. On Linux, start ./ProjectR-Backend and launch the client through Proton with the offline flags.',
    ],
  },
  {
    id: 'workstation_laptop',
    label: 'Workstation Laptop (Mobile Workstation)',
    family: 'Workstations',
    requiresLanBridge: false,
    artifact: 'ProjectR-Windows-PC-Handheld.zip / ProjectR-Linux-SteamDeck.tar.gz',
    notes: [
      'Mobile workstation profile: 2560×1600 DX12, VSync off, 165 FPS limit, tuned for RTX Ada / Radeon Pro mobile GPUs.',
    ],
    tutorialSteps: [
      'Plug in AC power and set the laptop to Performance mode.',
      'Run ProjectR-Launcher, browse to your Fortnite build folder, select Workstation Laptop, and click Prepare & Clone Client.',
      'Copy DefaultEngine.ini and GameUserSettings.ini into FortniteGame/Config/, then click Play Offline Session.',
    ],
  },
  {
    id: 'handheld_windows',
    label: 'Windows Handheld (ROG Ally / Legion Go / MSI Claw)',
    family: 'Linux & Handhelds',
    requiresLanBridge: false,
    artifact: 'ProjectR-Windows-PC-Handheld.zip',
    notes: [
      'Auto-generates 720p DX11 ES3.1 Performance Mode GameUserSettings.ini tailored for Z1 Extreme / Intel Arc handheld APUs.',
      'Built-in gamepad compatibility with VRR uncapped pacing.',
    ],
    tutorialSteps: [
      'Set your handheld TDP to 15W–25W and switch Control Mode to Gamepad.',
      'Extract ProjectR-Windows-PC-Handheld.zip, open ProjectR-Launcher.exe, and choose Windows Handheld.',
      'Click Prepare & Clone Client to apply the 720p DX11 ES3.1 preset + VRR uncapped sync.',
      'Click Play Offline Session and play anywhere offline on 127.0.0.1.',
    ],
  },
  {
    id: 'linux_desktop',
    label: 'Linux Desktop (Ubuntu / Fedora / Arch / Proton)',
    family: 'Linux & Handhelds',
    requiresLanBridge: false,
    artifact: 'ProjectR-Linux-SteamDeck.tar.gz',
    notes: [
      'Native Linux x64 binaries (ProjectR-Backend, ProjectR-Launcher, ProjectR-Bot) run directly on Ubuntu, Fedora, Arch, Mint, Pop!_OS, and Bazzite.',
      'Launches your Win64 Fortnite folder through Proton Experimental / GE-Proton or Lutris/Heroic on 127.0.0.1:3551.',
    ],
    tutorialSteps: [
      'Download ProjectR-Linux-SteamDeck.tar.gz from GitHub Releases, extract into ~/Applications/ProjectR/, and run chmod +x ProjectR-Launcher ProjectR-Backend ProjectR-Bot.',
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
    artifact: 'ProjectR-Linux-SteamDeck.tar.gz',
    notes: [
      'Native x86_64 Linux binaries (ProjectR-Backend, ProjectR-Launcher, ProjectR-Bot) on 127.0.0.1.',
      'Pre-tuned 1280x720 60 FPS DX11 ES3.1 preset + native SteamOS controller support via Proton.',
    ],
    tutorialSteps: [
      'Switch Steam Deck to Desktop Mode, extract ProjectR-Linux-SteamDeck.tar.gz to ~/ProjectR/, and run chmod +x on the binaries.',
      'Open ./ProjectR-Launcher, pick Steam Deck / Linux Handheld, and click Export Device Config (creates 720p GameUserSettings.ini + DefaultEngine.ini).',
      'Copy DefaultEngine.ini into FortniteGame/Config/DefaultEngine.ini inside your Fortnite build folder.',
      'Add FortniteClient-Win64-Shipping.exe as a Non-Steam Game with Proton Experimental + offline launch flags, start ./ProjectR-Backend, and launch from Gaming Mode.',
    ],
    terminalSnippet:
      'chmod +x ~/ProjectR/ProjectR-*\n~/ProjectR/ProjectR-Backend &\n# Non-Steam Game Launch Options:\n-AUTH_LOGIN=ProjectRUser@projectr.local -AUTH_PASSWORD=projectr_offline -AUTH_TYPE=epic -epicapp=Fortnite -epicenv=Prod -epicportal -skippatchcheck -nossl -NOSSLPINNING',
  },
  {
    id: 'chromebook',
    label: 'Chromebook (ChromeOS Linux / Crostini / Android)',
    family: 'Linux & Handhelds',
    requiresLanBridge: false,
    artifact: 'ProjectR-Linux-SteamDeck.tar.gz',
    notes: [
      'Runs ProjectR-Backend and ProjectR-Launcher natively inside ChromeOS Linux (Crostini Debian container) on 127.0.0.1:3551.',
      'Hardware GPU acceleration supported via chrome://flags/#crostini-gpu-support.',
      'Supports x86_64 and ARM64 Chromebooks running local Fortnite builds via Wine/Box64 or Android APK with local loopback redirection.',
    ],
    tutorialSteps: [
      'In ChromeOS Settings -> Advanced -> Developers, turn on "Linux development environment" (Crostini).',
      'Download ProjectR-Linux-SteamDeck.tar.gz from GitHub Releases, move it to "Linux files", and extract with tar -xvf ProjectR-Linux-SteamDeck.tar.gz.',
      'Enable GPU acceleration by navigating to chrome://flags/#crostini-gpu-support, setting to Enabled, and restarting your Chromebook.',
      'In the Terminal, run chmod +x ProjectR-* and start ./ProjectR-Backend & so the local loopback server runs on 127.0.0.1:3551.',
      'Launch your local Fortnite build through Wine/Proton or side-by-side Android build pointing to local loopback.',
    ],
    terminalSnippet:
      'sudo apt update && sudo apt install -y libssl-dev wine\nchmod +x ~/ProjectR/ProjectR-*\n~/ProjectR/ProjectR-Backend &\n~/ProjectR/ProjectR-Launcher',
  },
  {
    id: 'mac_apple',
    label: 'Mac (Apple Silicon M1–M6+ & Intel macOS)',
    family: 'Apple (Mac)',
    requiresLanBridge: false,
    artifact: 'ProjectR-Mac-AppleSilicon.zip',
    notes: [
      'Native Universal macOS binary (MacBook, iMac, Mac mini, Mac Studio, Mac Pro — arm64 Apple M1–M6+ & x86_64 Intel) packaged via lipo.',
      'Native Mac builds (up to v13.40) are detected at FortniteGame/Binaries/Mac/FortniteClient-Mac-Shipping.app/Contents/MacOS/FortniteClient-Mac-Shipping; Win64 builds run via Metal / CrossOver / Whisky / Game Porting Toolkit.',
    ],
    tutorialSteps: [
      'Extract ProjectR-Mac-AppleSilicon.zip to ~/Applications/ProjectR/ and run xattr -cr ~/Applications/ProjectR to clear macOS Gatekeeper quarantine.',
      'Run ./ProjectR-Launcher, select Mac (Apple M1–M6+ & Intel macOS), browse to your Fortnite build folder, and click Prepare & Clone Client. Native Mac builds are detected automatically.',
      'Copy DefaultEngine.ini and GameUserSettings.ini into your Mac build FortniteGame/Saved/Config/MacClient/ (create the folder if needed), then click Play Offline Session to launch FortniteClient-Mac-Shipping.app.',
      'Win64 builds: open FortniteClient-Win64-Shipping.exe in CrossOver / Whisky / GPTK (D3DMetal + MSync enabled) with DefaultEngine.ini at FortniteGame/Config/DefaultEngine.ini and the offline launch flags.',
    ],
    terminalSnippet:
      'xattr -cr ~/Applications/ProjectR\nchmod +x ~/Applications/ProjectR/ProjectR-*\n~/Applications/ProjectR/ProjectR-Launcher',
  },
  {
    id: 'xbox_dev_mode',
    label: 'Xbox Dev Mode (Series X|S, One X|S, One UWP)',
    family: 'Consoles (LAN Bridge)',
    requiresLanBridge: true,
    artifact: 'LAN Bridge + DefaultEngine.ini',
    notes: [
      'Works on every Xbox model that can activate Developer Mode: Xbox Series X, Series S, Xbox One X, Xbox One S, and the original Xbox One.',
      'Upload UWP/GDK build + DefaultEngine.ini through Xbox Device Portal (https://<xbox-ip>:11443).',
      'Enable lan_bridge_enabled = true in ProjectR.toml so your Xbox reaches ProjectR-Backend on your private LAN IP.',
    ],
    tutorialSteps: [
      'Activate Developer Mode on your Xbox with the Xbox Dev Mode Activation app (all Xbox One and Series models) and open its Remote Access portal in a browser (https://<XBOX_IP>:11443).',
      'On your host PC/Mac/Linux machine, enter your Host LAN IP above, select Xbox Dev Mode in ProjectR-Launcher, and click Export Device Config.',
      'Place the generated DefaultEngine.ini into your UWP/GDK build FortniteGame/Config/ and install it via Xbox Device Portal.',
      'Start Play Offline Session on your host machine so the LAN Bridge listens on :3551/:3552, then launch Fortnite on Xbox.',
    ],
  },
  {
    id: 'ps5_jailbroken',
    label: 'Jailbroken PS5 (PS5 / Slim / Pro — etaHEN + Itemzflow)',
    family: 'Consoles (LAN Bridge)',
    requiresLanBridge: true,
    artifact: 'Loose Folder + Itemzflow (No .pkg)',
    notes: [
      'Covers PS5, PS5 Slim, and PS5 Pro on jailbreakable firmware with etaHEN + kstuff.',
      'Skip .pkg building on native PS5 dumps (repacked .pkg fails with CE-100028-1 / license errors).',
      'Use etaHEN + kstuff + Itemzflow with your unpacked game folder over FTP (/data/games/ProjectR/) or exFAT USB (/mnt/usb0/ProjectR/).',
    ],
    tutorialSteps: [
      'On your PS5 (PS5, PS5 Slim, or PS5 Pro), verify both etaHEN and kstuff are enabled in etaHEN Toolbox so decrypted eboot.bin runs cleanly.',
      'On your host PC/Mac/Linux machine, select Jailbroken PS5, enter your Host LAN IP, click Export Device Config, and start Play Offline Session.',
      'Copy the unpacked decrypted game folder (no .pkg) over FTP (:1337/:2121) to /data/games/ProjectR/ or exFAT USB /mnt/usb0/ProjectR/.',
      'Copy DefaultEngine.ini into FortniteGame/Saved/Config/PS5/ (and FortniteGame/Config/), then open Itemzflow -> Scan Path -> Change App Type (PS5 App) -> Launch.',
    ],
  },
  {
    id: 'ps4_jailbroken',
    label: 'Jailbroken PS4 (PS4 / Slim / Pro — GoldHEN)',
    family: 'Consoles (LAN Bridge)',
    requiresLanBridge: true,
    artifact: 'PS4 fPKG + DefaultEngine.ini',
    notes: [
      'Works on jailbroken PS4, PS4 Slim, and PS4 Pro with GoldHEN.',
      'Use a PS4 Fake PKG (fPKG) built with orbis-pub-gen, or an unpacked GoldHEN build. Put DefaultEngine.ini inside Image0/FortniteGame/Config/ before packaging.',
    ],
    tutorialSteps: [
      'Jailbreak your PS4 with GoldHEN and enable the FTP server (or connect an exFAT/FAT32 USB drive).',
      'On your host PC/Mac/Linux machine, enter your Host LAN IP, select Jailbroken PS4 in ProjectR-Launcher, click Export Device Config, and click Play Offline Session.',
      'Place DefaultEngine.ini inside Image0/FortniteGame/Config/ and build the fPKG with orbis-pub-gen (or copy your unpacked build over FTP).',
      'Install and launch the fPKG on the PS4 while the host LAN Bridge listens on :3551/:3552.',
    ],
  },
  {
    id: 'switch_jailbroken',
    label: 'Nintendo Switch (Switch 1 / Lite / OLED / Switch 2 — Homebrew)',
    family: 'Nintendo (Homebrew)',
    requiresLanBridge: true,
    artifact: 'Switch build + DefaultEngine.ini (LAN Bridge)',
    notes: [
      'Switch 1 (unpatched) and modchipped Switch Lite / OLED with Atmosphere homebrew. Switch 2 has no public homebrew yet; the platform profile is ready for when one exists.',
      'Keep the host backend running on your PC/Mac/Linux machine and connect the Switch over your private LAN.',
    ],
    tutorialSteps: [
      'On your host PC/Mac/Linux machine, enter your Host LAN IP, select Nintendo Switch in ProjectR-Launcher, click Export Device Config, and click Play Offline Session.',
      'Copy your Switch Fortnite build and DefaultEngine.ini (FortniteGame/Config/) to the SD card (/switch/ProjectR/).',
      'Boot Atmosphere with LayeredFS and launch the game while the host LAN Bridge listens on :3551 (HTTP) and :3552 (XMPP).',
      'Make sure the build matches a supported version and the host port is reachable from the Switch.',
    ],
  },
  {
    id: 'ios_ch1_s3',
    label: 'iOS (iPhone / iPad — Chapter 1 Season 3, v3.5)',
    family: 'Apple (iOS)',
    requiresLanBridge: true,
    artifact: 'ProjectR-3.5.ipa + Root CA',
    notes: [
      'Use a decrypted Chapter 1 Season 3 (v3.5) .ipa. Encrypted App Store .ipa files crash at launch.',
      'Redirect iOS traffic with a Wi-Fi HTTP proxy (Surge, Shadowrocket, or a LAN proxy on your host) plus your trusted Root CA. No binary patching is needed for v3.5.',
      'Host the patched .ipa in the portal ios-dist/ folder so the portal can serve the OTA manifest.plist and direct downloads.',
    ],
    tutorialSteps: [
      'Get a decrypted Chapter 1 Season 3 (v3.5) .ipa and patch Payload/FortniteClient.app/ue4commandline.txt: append -epicapp=Fortnite -epicenv=Prod -epicportal -skippatchcheck -nossl -NOSSLPINNING. Or run: python3 patch_ios_ipa.py Fortnite-3.5-decrypted.ipa ProjectR-3.5.ipa.',
      'Sign the patched .ipa with your own certificate (Sideloadly, AltStore, SideStore, or an Enterprise/Developer cert for OTA installs).',
      'On your PC/Mac/Linux host: select iOS (Chapter 1 Season 3), enter your Host LAN IP, click Export Device Config, then click Play Offline Session to start the LAN Bridge on :3551/:3552.',
      'Put ProjectR-3.5.ipa and projectr-root-ca.crt in the portal ios-dist/ folder and serve the portal over HTTPS. The portal publishes /api/ios/manifest.plist for OTA installs.',
      'On the iPhone/iPad: set the Wi-Fi HTTP Proxy to your host, install projectr-root-ca.crt, and trust it in Settings > General > VPN & Device Management, then Settings > General > About > Certificate Trust Settings.',
      'Install the game: tap Install on iOS (OTA) in the portal, or sideload ProjectR-3.5.ipa from a PC/Mac with Sideloadly / AltStore / SideStore (or ideviceinstaller -i ProjectR-3.5.ipa).',
    ],
    terminalSnippet:
      'python3 patch_ios_ipa.py Fortnite-3.5-decrypted.ipa ProjectR-3.5.ipa\n# Optional USB sideload (libimobiledevice):\nideviceinstaller -i ProjectR-3.5.ipa\n# Root CA (self-signed, for the proxy + trust step):\nopenssl req -x509 -newkey rsa:2048 -nodes -keyout projectr-ca.key -out projectr-root-ca.crt -days 3650 -subj "/CN=Project R Root CA"',
  },
  {
    id: 'android',
    label: 'Android (APK — LAN Bridge)',
    family: 'Android (APK)',
    requiresLanBridge: true,
    artifact: 'Patch Script + LAN Bridge',
    notes: [
      'Use a Fortnite Android .apk that matches a supported version (for example v5.41, v7.40, v8.51, v10.40, v12.61, v14.60, or v17.50).',
      'No certificate service is needed: re-sign the patched APK with your own key (zipalign + apksigner) and install it.',
      'Keep the phone on the same Wi-Fi as the host, or connect both to a private Tailscale network.',
    ],
    tutorialSteps: [
      'On your host PC/Mac/Linux machine, select Android (APK), enter your Host LAN IP, click Export Device Config, and click Play Offline Session so the LAN Bridge listens on :3551 (HTTP) and :3552 (XMPP).',
      'Patch the APK: python3 patch_android_apk.py Fortnite-android.apk ProjectR-Fortnite.apk 5.41 (use the version of your build). The script adds assets/UE4CommandLine.txt with the offline launch flags.',
      'Align and sign the APK with your own key: zipalign -f 4 ProjectR-Fortnite.apk aligned.apk, then apksigner sign --ks my-key.jks --out ProjectR-Fortnite-signed.apk aligned.apk.',
      'Uninstall any old Fortnite app (the signing key changes), install ProjectR-Fortnite-signed.apk, then open it while the host LAN Bridge is running.',
    ],
    terminalSnippet:
      'python3 patch_android_apk.py Fortnite-android.apk ProjectR-Fortnite.apk 5.41\nzipalign -f 4 ProjectR-Fortnite.apk ProjectR-Fortnite-aligned.apk\napksigner sign --ks my-key.jks --out ProjectR-Fortnite-signed.apk ProjectR-Fortnite-aligned.apk\nadb install -r ProjectR-Fortnite-signed.apk',
  },
];

const SEASON_OPTIONS = [
  { version: '44.10', label: 'v44.10 — Current Season (Fortnite Infinite S1 / Winterfest)' },
  { version: '44.00', label: 'v44.00 — Fortnite Infinite Season 1 Launch (Chapter 8)' },
  { version: '40.00', label: 'v40.00 — Chapter 7 Era' },
  { version: '35.00', label: 'v35.00 — Chapter 6 Season 2' },
  { version: '33.00', label: 'v33.00 — Chapter 6 Season 1' },
  { version: '32.00', label: 'v32.00 — Chapter 2 Remix' },
  { version: '31.40', label: 'v31.40 — Chapter 5 Season 4 (Absolute Doom)' },
  { version: '29.40', label: 'v29.40 — Chapter 5 Season 2 (Myths & Mortals)' },
  { version: '27.00', label: 'v27.00 — Fortnite OG (Chapter 4 Season OG)' },
  { version: '24.40', label: 'v24.40 — Chapter 4 Season 2 (MEGA)' },
  { version: '20.40', label: 'v20.40 — Chapter 3 Season 2' },
  { version: '17.50', label: 'v17.50 — Chapter 2 Season 7 (Invasion)' },
  { version: '14.60', label: 'v14.60 — Chapter 2 Season 4 (Marvel)' },
  { version: '12.61', label: 'v12.61 — Chapter 2 Season 2 (Golden Peely)' },
  { version: '10.40', label: 'v10.40 — Season X' },
  { version: '8.51', label: 'v8.51 — Chapter 1 Season 8' },
  { version: '7.40', label: 'v7.40 — Chapter 1 Season 7' },
  { version: '5.41', label: 'v5.41 — Chapter 1 Season 5' },
  { version: '3.50', label: 'v3.50 — Chapter 1 Season 3' },
  { version: '1.8.0', label: 'v1.8.0 — Chapter 1 Season 1' },
  { version: 'OT11', label: 'OT11 — Online Test 11 (Pre-Release Alpha)' },
  { version: 'OT10', label: 'OT10 — Online Test 10 (Alpha)' },
  { version: 'OT6.5', label: 'OT6.5 — Online Test 6.5 (Alpha)' },
  { version: 'OT1', label: 'OT1 — Online Test 1 (Earliest Alpha)' },
];

const QUICK_GRANT_PRESETS = [
  { label: 'Renegade Raider', templateId: 'AthenaCharacter:CID_028_Athena_Commando_F_RenegadeRaider' },
  { label: 'Black Knight', templateId: 'AthenaCharacter:CID_035_Athena_Commando_M_Medieval' },
  { label: 'Travis Scott', templateId: 'AthenaCharacter:CID_703_Athena_Commando_M_Cyclone' },
  { label: 'Star Wand', templateId: 'AthenaPickaxe:Pickaxe_ID_178_StarWand' },
  { label: 'Griddy', templateId: 'AthenaDance:EID_Griddy' },
  { label: 'Air Jordan 1 Kicks', templateId: 'CosmeticShoes:Shoes_AirJordan1_Chicago' },
];

const CATEGORY_TO_SLOT: Partial<Record<LockerItem['category'], keyof EquippedLoadout>> = {
  Outfit: 'character',
  'Back Bling': 'backpack',
  Pickaxe: 'pickaxe',
  Glider: 'glider',
  Emote: 'emote',
  Wrap: 'wrap',
  Kicks: 'shoes',
  Vehicle: 'vehicle',
};

type ActiveView = 'download' | 'locker-stats' | 'bot-linking' | 'slash-commands' | 'devices' | 'suite-map';

const NAV_ITEMS: { id: ActiveView; label: string; hint: string; icon: typeof Download }[] = [
  { id: 'download', label: 'Download & Install', hint: 'One-click setup for every platform', icon: Download },
  { id: 'locker-stats', label: 'Locker & Stats', hint: 'Edit cosmetics, V-Bucks, and stats without the game open', icon: Trophy },
  { id: 'bot-linking', label: 'Discord Bot & Servers', hint: 'Link Discord, invite the bot, and manage servers', icon: Link2 },
  { id: 'slash-commands', label: 'Slash Commands', hint: '20 Discord commands for the launcher, locker, shop and backend', icon: Terminal },
  { id: 'devices', label: 'Hardware & Tutorials', hint: 'Setup guides for PC, Mac, Linux, workstations, consoles, and mobile', icon: Gamepad2 },
  { id: 'suite-map', label: 'Suite Architecture', hint: 'Binaries, loopback ports, and data flow', icon: ShieldCheck },
];
type CommandCategoryFilter = 'All' | SlashCommandSpec['category'];
type LockerCategoryFilter = 'All' | LockerItem['category'];

export default function App() {
  const [activeView, setActiveView] = useState<ActiveView>('download');
  const [githubRepo, setGithubRepo] = useState<string>(() => {
    try {
      return window.localStorage.getItem('projectr_github_repo') || 'sssssssfhhtgrfeg/Project-RV1';
    } catch {
      return 'sssssssfhhtgrfeg/Project-RV1';
    }
  });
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
  const [iosStatus, setIosStatus] = useState<IosStatus | null>(null);

  const [vault, setVault] = useState<PortalVaultState | null>(null);
  const [vaultCacheStats, setVaultCacheStats] = useState<{
    releasedCount?: number;
    unreleasedExcluded?: number;
  } | null>(null);
  const [stwMissions, setStwMissions] = useState<StwMission[]>([]);
  const [gatewayStatus, setGatewayStatus] = useState<BotGatewayStatus | null>(null);
  const [vaultBusy, setVaultBusy] = useState(false);
  const [vbucksInput, setVbucksInput] = useState('13500');
  const [winsInput, setWinsInput] = useState('42');
  const [elimsInput, setElimsInput] = useState('618');
  const [matchesInput, setMatchesInput] = useState('114');
  const [bpLevelInput, setBpLevelInput] = useState('200');
  const [stwPlInput, setStwPlInput] = useState('145');
  const [grantTemplateInput, setGrantTemplateInput] = useState('');
  const [lockerCategory, setLockerCategory] = useState<LockerCategoryFilter>('All');
  const [lockerSearch, setLockerSearch] = useState('');

  const popupRef = useRef<Window | null>(null);
  const pollTimerRef = useRef<number | null>(null);

  const stopPolling = useCallback(() => {
    if (pollTimerRef.current !== null) {
      window.clearInterval(pollTimerRef.current);
      pollTimerRef.current = null;
    }
  }, []);

  const syncVaultForm = useCallback((next: PortalVaultState) => {
    setVbucksInput(String(next.vbucks));
    setWinsInput(String(next.stats.wins));
    setElimsInput(String(next.stats.eliminations));
    setMatchesInput(String(next.stats.matchesPlayed));
    setBpLevelInput(String(next.battlePassLevel));
    setStwPlInput(String(next.stwPowerLevel));
  }, []);

  const loadVault = useCallback(async () => {
    try {
      const resp = await fetch('/api/vault');
      if (!resp.ok) return;
      const data = (await resp.json()) as {
        vault?: PortalVaultState;
        stwMissions?: StwMission[];
        gatewayStatus?: BotGatewayStatus;
        cacheStats?: { releasedCount?: number; unreleasedExcluded?: number };
      };
      if (data.vault) {
        setVault(data.vault);
        syncVaultForm(data.vault);
      }
      if (data.cacheStats) {
        setVaultCacheStats(data.cacheStats);
      }
      if (Array.isArray(data.stwMissions)) {
        setStwMissions(data.stwMissions);
      }
      if (data.gatewayStatus) {
        setGatewayStatus(data.gatewayStatus);
      }
    } catch {
      // Non-blocking initial vault fetch
    }
  }, [syncVaultForm]);

  const loadStatus = useCallback(async () => {
    setLoadingStatus(true);
    try {
      const resp = await fetch('/api/auth/status', { credentials: 'include' });
      if (!resp.ok) {
        throw new Error('Could not query Discord link status');
      }
      const data = (await resp.json()) as AuthStatusResponse;
      setStatus(data);
      if (data.configuredClientId) {
        setBotClientId((prev) => prev || data.configuredClientId);
      }
      if (data.linkedBinding) {
        setSelectedGuildId(data.linkedBinding.guildId);
        if (data.linkedBinding.botClientId) {
          setBotClientId(data.linkedBinding.botClientId);
        }
      } else if (data.guilds.length > 0) {
        const firstManageable = data.guilds.find((g) => g.canManage) || data.guilds[0];
        setSelectedGuildId((prev) => prev || firstManageable.id);
      }
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : 'Status check failed');
    } finally {
      setLoadingStatus(false);
    }
  }, []);

  useEffect(() => {
    void loadStatus();
    void loadVault();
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
    void (async () => {
      try {
        const resp = await fetch('/api/ios/status');
        if (resp.ok) {
          setIosStatus((await resp.json()) as IosStatus);
        }
      } catch {
        // Non-blocking iOS hosting status load
      }
    })();
  }, [loadStatus, loadVault]);

  useEffect(() => {
    if (activeView !== 'locker-stats') return;
    const id = window.setInterval(() => {
      void loadVault();
    }, 10000);
    return () => window.clearInterval(id);
  }, [activeView, loadVault]);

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
    if (connecting) return;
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
          ? `Synced ${data.count ?? slashCommands.length} unique global slash commands and cleared duplicate server overrides across ${guildCount} server(s).`
          : `Synced ${data.count ?? slashCommands.length} slash commands to Discord (${
              data.scope === 'guild' && selectedGuild ? selectedGuild.name : 'Global Application Scope'
            }).`,
      );
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : 'Unable to register Discord commands');
    } finally {
      setSyncingCommands(false);
    }
  };

  const mutateVault = async (
    endpoint: string,
    payload: Record<string, unknown>,
    successText?: string,
  ) => {
    setErrorMsg(null);
    setVaultBusy(true);
    try {
      const resp = await fetch(endpoint, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(payload),
      });
      const data = (await resp.json()) as {
        ok?: boolean;
        error?: string;
        vault?: PortalVaultState;
        boughtTitle?: string;
      };
      if (!resp.ok || !data.ok) {
        throw new Error(data.error || 'Vault update failed');
      }
      if (data.vault) {
        setVault(data.vault);
        syncVaultForm(data.vault);
      }
      if (successText) {
        setNoticeMsg(successText);
      } else if (data.boughtTitle) {
        setNoticeMsg(`Purchased ${data.boughtTitle} and added it to your Locker.`);
      }
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : 'Could not update Locker & Stats');
    } finally {
      setVaultBusy(false);
    }
  };

  const filteredLockerItems = useMemo(() => {
    if (!vault) return [];
    const q = lockerSearch.trim().toLowerCase();
    const rawItems =
      vault.progressionMode === 'unlock_all' && vault.grantedItems.length < 50
        ? [
            ...vault.grantedItems,
            { templateId: 'AthenaCharacter:CID_028_Athena_Commando_F_RenegadeRaider', name: 'Renegade Raider', category: 'Outfit' as const, rarity: 'Epic' as const, seasonAdded: '1.8.0', grantedAt: '' },
            { templateId: 'AthenaCharacter:CID_030_Athena_Commando_M_Halloween', name: 'Skull Trooper (Purple)', category: 'Outfit' as const, rarity: 'Epic' as const, seasonAdded: '1.8.0', grantedAt: '' },
            { templateId: 'AthenaCharacter:CID_029_Athena_Commando_F_Halloween', name: 'Ghoul Trooper (Pink)', category: 'Outfit' as const, rarity: 'Epic' as const, seasonAdded: '1.8.0', grantedAt: '' },
            { templateId: 'AthenaCharacter:CID_035_Athena_Commando_M_Medieval', name: 'Black Knight', category: 'Outfit' as const, rarity: 'Legendary' as const, seasonAdded: '2.00', grantedAt: '' },
            { templateId: 'AthenaCharacter:CID_175_Athena_Commando_M_Celestial', name: 'Galaxy', category: 'Outfit' as const, rarity: 'Epic' as const, seasonAdded: '5.00', grantedAt: '' },
            { templateId: 'AthenaCharacter:CID_313_Athena_Commando_M_KpopFashion', name: 'IKONIK', category: 'Outfit' as const, rarity: 'Epic' as const, seasonAdded: '8.00', grantedAt: '' },
            { templateId: 'AthenaCharacter:CID_434_Athena_Commando_F_Stealth', name: 'Wonder', category: 'Outfit' as const, rarity: 'Epic' as const, seasonAdded: '8.20', grantedAt: '' },
            { templateId: 'AthenaCharacter:CID_703_Athena_Commando_M_Cyclone', name: 'Travis Scott', category: 'Outfit' as const, rarity: 'Icon' as const, seasonAdded: '12.40', grantedAt: '' },
            { templateId: 'AthenaPickaxe:Pickaxe_Lockjaw', name: "Raider's Revenge", category: 'Pickaxe' as const, rarity: 'Epic' as const, seasonAdded: '1.8.0', grantedAt: '' },
            { templateId: 'AthenaGlider:Glider_ID_001_Shark', name: 'Mako', category: 'Glider' as const, rarity: 'Rare' as const, seasonAdded: '1.8.0', grantedAt: '' },
          ]
        : vault.grantedItems;

    const seen = new Set<string>();
    const baseItems = rawItems.filter((item) => {
      const key = (item.templateId || '').toLowerCase();
      if (seen.has(key)) return false;
      seen.add(key);
      return true;
    });

    return baseItems.filter((item) => {
      if (lockerCategory !== 'All' && item.category !== lockerCategory) return false;
      if (!q) return true;
      return (
        item.name.toLowerCase().includes(q) ||
        item.templateId.toLowerCase().includes(q) ||
        item.category.toLowerCase().includes(q)
      );
    });
  }, [lockerCategory, lockerSearch, vault]);

  const equippedSlotSummary = useMemo(() => {
    if (!vault) return [];
    const labelMap: Array<{ slot: keyof EquippedLoadout; label: string }> = [
      { slot: 'character', label: 'Outfit' },
      { slot: 'backpack', label: 'Back Bling' },
      { slot: 'pickaxe', label: 'Pickaxe' },
      { slot: 'glider', label: 'Glider' },
      { slot: 'emote', label: 'Emote' },
      { slot: 'wrap', label: 'Wrap' },
      { slot: 'shoes', label: 'Kicks' },
      { slot: 'vehicle', label: 'Vehicle' },
    ];
    return labelMap.map(({ slot, label }) => {
      const tid = vault.equipped[slot];
      const match = vault.grantedItems.find((i) => i.templateId.toLowerCase() === tid.toLowerCase());
      return {
        slot,
        label,
        templateId: tid,
        displayName: match ? match.name : tid.split(':')[1] || tid,
      };
    });
  }, [vault]);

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
    return isPrivateLanIp(clean) ? clean : '127.0.0.1';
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

  const currentNav = NAV_ITEMS.find((item) => item.id === activeView) ?? NAV_ITEMS[0];

  return (
    <div className="pr-shell min-h-screen text-white flex flex-col md:flex-row">
      {/* Left Navigation Sidebar */}
      <aside className="pr-sidebar w-full md:w-72 shrink-0 flex flex-col justify-between">
        <div>
          <div className="px-5 pt-5 pb-4 flex items-center gap-3">
            <div className="pr-logo" aria-hidden="true">
              R
            </div>
            <div className="min-w-0">
              <div className="text-[15px] font-bold tracking-tight text-white leading-tight">Project R</div>
              <div className="text-[11px] font-medium text-zinc-500 mt-0.5">Offline Preservation Suite</div>
            </div>
          </div>

          <div className="pr-sidebar-label px-6 pt-2 pb-2 text-[10px] font-semibold uppercase tracking-[0.18em] text-zinc-600">
            Workspace
          </div>
          <nav className="px-3 pb-4 space-y-1" aria-label="Portal sections">
            {NAV_ITEMS.map((item) => {
              const Icon = item.icon;
              const active = activeView === item.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  aria-current={active ? 'page' : undefined}
                  onClick={() => setActiveView(item.id)}
                  className={`pr-nav-item ${active ? 'pr-nav-item-active' : ''}`}
                >
                  <Icon className="w-4 h-4 shrink-0" />
                  <span className="truncate">{item.label}</span>
                </button>
              );
            })}
          </nav>
        </div>

        <div className="pr-sidebar-status m-3 p-4 rounded-2xl border border-white/[0.07] bg-white/[0.025] text-xs space-y-2.5">
          <div className="flex items-center justify-between pb-2 border-b border-white/[0.06]">
            <div className="flex items-center gap-2 text-white font-semibold text-[12px]">
              <span className="relative flex h-2 w-2">
                <span className="absolute inline-flex h-full w-full rounded-full bg-emerald-400 opacity-60 animate-ping" />
                <span className="relative inline-flex h-2 w-2 rounded-full bg-emerald-400" />
              </span>
              <span>ProjectR-Shield Active</span>
            </div>
            <span className="text-[10px] px-2 py-0.5 rounded-full bg-emerald-400/10 border border-emerald-400/25 text-emerald-300 font-mono">
              Synced
            </span>
          </div>
          <div className="flex items-center justify-between text-zinc-500">
            <span>Discord Bot</span>
            <span className={gatewayStatus?.connected ? 'text-emerald-300 font-medium' : 'text-zinc-400'}>
              {gatewayStatus?.connected ? `Online (${gatewayStatus.botTag || 'Bot'})` : 'Standby'}
            </span>
          </div>
          <div className="flex items-center justify-between text-zinc-500">
            <span>Account Link</span>
            <span className={status?.connected ? 'text-emerald-300 font-medium' : 'text-zinc-400'}>
              {loadingStatus ? 'Checking' : status?.connected ? 'Connected' : 'Not Linked'}
            </span>
          </div>
          <div className="flex items-center justify-between text-zinc-500">
            <span>Slash Commands</span>
            <span className="font-mono tabular-nums text-zinc-200">{slashCommands.length || 20} Available</span>
          </div>
          <div className="flex items-center justify-between text-zinc-500">
            <span>Active Season</span>
            <span className="font-mono tabular-nums text-zinc-200">
              {(vault?.buildVersion || '44.10').toUpperCase().startsWith('OT')
                ? vault?.buildVersion
                : `v${vault?.buildVersion || '44.10'}`}
            </span>
          </div>
        </div>
      </aside>

      {/* Main Content */}
      <div className="flex-1 min-w-0 flex flex-col">
        {/* Top Bar */}
        <header className="pr-topbar sticky top-0 z-20 h-16 px-5 lg:px-8 flex items-center justify-between gap-4">
          <div className="min-w-0">
            <div className="text-[10px] font-semibold uppercase tracking-[0.18em] text-indigo-300/80">Project R</div>
            <div className="text-sm font-semibold text-white truncate">{currentNav.label}</div>
          </div>

          <div className="flex items-center gap-2 shrink-0">
            {status?.connected && status.user ? (
              <button
                type="button"
                onClick={handleDisconnect}
                className="pr-btn pr-btn-ghost pr-btn-sm"
              >
                <LogOut className="w-3.5 h-3.5" />
                Disconnect {status.user.displayName}
              </button>
            ) : (
              <button
                type="button"
                onClick={() => void handleConnectDiscord(false)}
                disabled={connecting}
                className="pr-btn pr-btn-primary pr-btn-sm"
              >
                <Link2 className="w-3.5 h-3.5" />
                {connecting ? 'Connecting...' : 'Connect Discord'}
              </button>
            )}

            {validClientId && (
              <a
                href={inviteUrl}
                target="_blank"
                rel="noopener noreferrer"
                className="pr-btn pr-btn-accent pr-btn-sm"
              >
                <ExternalLink className="w-3.5 h-3.5" />
                Add Bot to Server
              </a>
            )}
          </div>
        </header>

        <main className="pr-main relative flex-1 px-4 sm:px-6 lg:px-8 py-6 lg:py-8 max-w-6xl w-full mx-auto space-y-6">
          {errorMsg && (
            <div
              role="alert"
              className="rounded-2xl border border-red-500/30 bg-red-500/10 text-red-200 px-4 py-3 text-sm flex flex-col sm:flex-row sm:items-center justify-between gap-3"
            >
              <span>{errorMsg}</span>
              {/cookie|oauth|iframe|state/i.test(errorMsg) && (
                <a
                  href={window.location.origin}
                  target="_blank"
                  rel="noopener noreferrer"
                  className="pr-btn pr-btn-primary pr-btn-sm whitespace-nowrap shrink-0"
                >
                  <ExternalLink className="w-3.5 h-3.5" />
                  Open in New Tab to Connect
                </a>
              )}
            </div>
          )}
          {noticeMsg && (
            <div className="pr-card-soft text-zinc-200 px-4 py-3 text-sm">
              {noticeMsg}
            </div>
          )}

          {activeView === 'download' ? (
            <section className="space-y-6">
              {/* Hero */}
              <div className="pr-card pr-card-hero p-6 lg:p-8 space-y-5">
                <div className="flex flex-col lg:flex-row lg:items-end justify-between gap-5">
                  <div className="space-y-2.5 max-w-2xl">
                    <div className="inline-flex items-center gap-2 rounded-full border border-indigo-400/25 bg-indigo-400/10 px-3 py-1 text-[10.5px] font-semibold uppercase tracking-[0.14em] text-indigo-200">
                      <span className="h-1.5 w-1.5 rounded-full bg-indigo-300" />
                      Offline Preservation Suite · OT1 – v44.10
                    </div>
                    <h1 className="pr-hero-title text-2xl lg:text-[32px] font-bold tracking-tight leading-[1.15]">
                      Install Project R in 3 simple steps
                    </h1>
                    <p className="text-sm text-zinc-400 max-w-xl leading-relaxed">
                      Download the installer for PC, Mac, or Linux, run it, and press Play. No terminal commands and no manual config files. Console, iOS, and Android guides are below.
                    </p>
                  </div>
                  <div className="w-full lg:w-72 space-y-1.5 shrink-0">
                    <label htmlFor="gh-repo-slug" className="block text-[11px] font-medium text-zinc-400">
                      GitHub repo for EXE releases (optional)
                    </label>
                    <input
                      id="gh-repo-slug"
                      type="text"
                      value={githubRepo}
                      onChange={(e) => {
                        const val = e.target.value.trim();
                        setGithubRepo(val);
                        try {
                          window.localStorage.setItem('projectr_github_repo', val);
                        } catch {
                          // Ignore storage restrictions
                        }
                      }}
                      placeholder="sssssssfhhtgrfeg/Project-RV1"
                      className="pr-input w-full font-mono text-xs"
                    />
                  </div>
                </div>

                <div className="grid grid-cols-1 md:grid-cols-3 gap-3 pt-1">
                  <div className="pr-step p-4 space-y-1">
                    <div className="pr-eyebrow pr-eyebrow-strong">STEP 1</div>
                    <div className="text-sm font-semibold text-white">Download your file</div>
                    <div className="text-xs text-zinc-400">Pick your platform below: Windows, macOS, Linux, Android, and more.</div>
                  </div>
                  <div className="pr-step p-4 space-y-1">
                    <div className="pr-eyebrow pr-eyebrow-strong">STEP 2</div>
                    <div className="text-sm font-semibold text-white">Double-click to install</div>
                    <div className="text-xs text-zinc-400">Sets up shortcuts, settings, and the bot ID for you.</div>
                  </div>
                  <div className="pr-step p-4 space-y-1">
                    <div className="pr-eyebrow pr-eyebrow-strong">STEP 3</div>
                    <div className="text-sm font-semibold text-white">Pick Fortnite folder &amp; Play</div>
                    <div className="text-xs text-zinc-400">Select your Fortnite folder (OT1 – v44.10) and press Play.</div>
                  </div>
                </div>
              </div>

              {/* Clean Platform Download Cards */}
              {(() => {
                const cleanSlug = githubRepo.replace(/^https?:\/\/github\.com\//i, '').replace(/\/+$/, '');
                const validSlug = /^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+$/.test(cleanSlug);
                const releaseUrl = (file: string) =>
                  validSlug ? `https://github.com/${cleanSlug}/releases/latest/download/${file}` : '';

                return (
                  <div className="grid grid-cols-1 lg:grid-cols-3 gap-5">
                    {/* Windows EXE Card */}
                    <div className="pr-card p-5 flex flex-col justify-between gap-4">
                      <div className="space-y-2">
                        <div className="pr-eyebrow pr-eyebrow-strong">
                          Recommended • Windows
                        </div>
                        <h2 className="text-lg font-semibold text-white">Windows Installer (.exe)</h2>
                        <p className="text-xs text-zinc-400 leading-relaxed">
                          For Windows Desktop, Gaming Laptops, ROG Ally, Legion Go, and MSI Claw. Installs like any normal app with a Desktop shortcut.
                        </p>
                      </div>
                      <div className="space-y-2">
                        {validSlug ? (
                          <a
                            href={releaseUrl('ProjectR-Setup-Windows-x64.exe')}
                            target="_blank"
                            rel="noopener noreferrer"
                            className="pr-btn pr-btn-primary pr-btn-lg w-full"
                          >
                            <Download className="w-4 h-4" />
                            Download ProjectR-Setup.exe
                          </a>
                        ) : (
                          <div className="pr-card-soft px-3 py-2 text-[11px] text-zinc-300">
                            Sync to GitHub once to auto-build <span className="font-mono text-zinc-200">ProjectR-Setup-Windows-x64.exe</span> on your Releases tab, then enter <span className="font-mono text-white">username/repo</span> above.
                          </div>
                        )}
                        <div className="flex items-center gap-2">
                          <a
                            href="/api/downloads/Install-ProjectR.bat"
                            className="flex-1 pr-btn pr-btn-ghost"
                          >
                            <Download className="w-3.5 h-3.5" />
                            1-Click Installer (.bat)
                          </a>
                          <a
                            href="/api/downloads/ProjectR.toml"
                            className="pr-btn pr-btn-ghost"
                          >
                            Config
                          </a>
                        </div>
                      </div>
                    </div>

                    {/* Mac Card */}
                    <div className="pr-card p-5 flex flex-col justify-between gap-4">
                      <div className="space-y-2">
                        <div className="pr-eyebrow">
                          Apple Silicon
                        </div>
                        <h2 className="text-lg font-semibold text-white">macOS Apple Silicon</h2>
                        <p className="text-xs text-zinc-400 leading-relaxed">
                          Extract the download and double-click <span className="font-mono text-zinc-200">Install-ProjectR.command</span>. It unlocks the app automatically and puts Project R in Applications.
                        </p>
                      </div>
                      <div className="space-y-2">
                        {validSlug ? (
                          <a
                            href={releaseUrl('ProjectR-Mac-AppleSilicon.zip')}
                            target="_blank"
                            rel="noopener noreferrer"
                            className="pr-btn pr-btn-primary pr-btn-lg w-full"
                          >
                            <Download className="w-4 h-4" />
                            Download for Mac
                          </a>
                        ) : (
                          <div className="pr-card-soft px-3 py-2 text-[11px] text-zinc-300">
                            Auto-built as <span className="font-mono text-zinc-200">ProjectR-Mac-AppleSilicon.zip</span> on GitHub Releases.
                          </div>
                        )}
                        <a
                          href="/api/downloads/Install-ProjectR.command"
                          className="w-full pr-btn pr-btn-ghost"
                        >
                          <Download className="w-3.5 h-3.5" />
                          1-Click Mac Installer (.command)
                        </a>
                      </div>
                    </div>

                    {/* Linux & Steam Deck Card */}
                    <div className="pr-card p-5 flex flex-col justify-between gap-4">
                      <div className="space-y-2">
                        <div className="pr-eyebrow">
                          Linux &amp; SteamOS
                        </div>
                        <h2 className="text-lg font-semibold text-white">Linux &amp; Steam Deck</h2>
                        <p className="text-xs text-zinc-400 leading-relaxed">
                          For Ubuntu, Fedora, Arch, Bazzite, and Steam Deck. Run <span className="font-mono text-zinc-200">install-projectr.sh</span> once to add Project R to your app menu and launch it.
                        </p>
                      </div>
                      <div className="space-y-2">
                        {validSlug ? (
                          <a
                            href={releaseUrl('ProjectR-Linux-SteamDeck.tar.gz')}
                            target="_blank"
                            rel="noopener noreferrer"
                            className="pr-btn pr-btn-primary pr-btn-lg w-full"
                          >
                            <Download className="w-4 h-4" />
                            Download for Linux / Steam Deck
                          </a>
                        ) : (
                          <div className="pr-card-soft px-3 py-2 text-[11px] text-zinc-300">
                            Auto-built as <span className="font-mono text-zinc-200">ProjectR-Linux-SteamDeck.tar.gz</span> on GitHub Releases.
                          </div>
                        )}
                        <a
                          href="/api/downloads/install-projectr.sh"
                          className="w-full pr-btn pr-btn-ghost"
                        >
                          <Download className="w-3.5 h-3.5" />
                          1-Click Linux Installer (.sh)
                        </a>
                      </div>
                    </div>
                  </div>
                );
              })()}

              {/* iOS Chapter 1 Season 3 (v3.5) Card */}
              <div className="pr-card p-5 space-y-4">
                <div className="flex flex-col md:flex-row md:items-center justify-between gap-3">
                  <div className="space-y-1">
                    <div className="pr-eyebrow">
                      Apple (iOS) • Chapter 1 Season 3 (v3.5)
                    </div>
                    <h2 className="text-lg font-semibold text-white">iPhone &amp; iPad</h2>
                    <p className="text-xs text-zinc-400 leading-relaxed max-w-3xl">
                      Patch a decrypted v3.5 <span className="font-mono text-zinc-200">.ipa</span> with{' '}
                      <span className="font-mono text-zinc-200">-skippatchcheck</span>, point the iPhone Wi-Fi HTTP Proxy at your host, trust the Project R Root CA, then install OTA or sideload with Sideloadly / AltStore.
                    </p>
                  </div>
                  <button
                    type="button"
                    onClick={() => {
                      setSelectedDeviceId('ios_ch1_s3');
                      setActiveView('devices');
                    }}
                    className="pr-btn pr-btn-ghost pr-btn-sm shrink-0 whitespace-nowrap"
                  >
                    Open iOS Guide
                  </button>
                </div>
                {iosStatus ? (
                  <div className="space-y-3">
                    <div className="flex flex-wrap gap-2">
                      {iosStatus.ipaAvailable ? (
                        <>
                          <a
                            href={iosStatus.otaInstallUrl}
                            className="pr-btn pr-btn-primary"
                          >
                            <Download className="w-4 h-4" />
                            Install on iOS (OTA)
                          </a>
                          <a
                            href={iosStatus.ipaUrl}
                            download
                            className="pr-btn pr-btn-ghost"
                          >
                            <Download className="w-3.5 h-3.5" />
                            ProjectR-3.5.ipa
                          </a>
                        </>
                      ) : (
                        <div className="pr-card-soft px-3 py-2 text-[11px] text-zinc-300">
                          Not hosted yet. Put <span className="font-mono text-zinc-200">ProjectR-3.5.ipa</span> and{' '}
                          <span className="font-mono text-zinc-200">projectr-root-ca.crt</span> in the portal{' '}
                          <span className="font-mono text-zinc-200">ios-dist/</span> folder.
                        </div>
                      )}
                      {iosStatus.rootCaAvailable && (
                        <a
                          href={iosStatus.rootCaUrl}
                          download
                          className="pr-btn pr-btn-ghost"
                        >
                          <ShieldCheck className="w-3.5 h-3.5" />
                          Root CA (.crt)
                        </a>
                      )}
                      <a
                        href={iosStatus.patchScriptUrl}
                        download
                        className="pr-btn pr-btn-ghost"
                      >
                        <Terminal className="w-3.5 h-3.5" />
                        patch_ios_ipa.py
                      </a>
                    </div>
                    <div className="text-[11px] text-zinc-500">
                      OTA needs an Apple Developer/Enterprise-signed .ipa and HTTPS. Free-account users: sideload the direct .ipa with Sideloadly, AltStore, or SideStore. Public URL: <span className="font-mono text-zinc-400">{iosStatus.publicBaseUrl}</span>
                    </div>
                  </div>
                ) : (
                  <div className="text-[11px] text-zinc-500">
                    iOS hosting status unavailable. Open the portal to configure <span className="font-mono text-zinc-300">IOS_PUBLIC_BASE_URL</span>.
                  </div>
                )}
              </div>

              {/* Android (APK) Card */}
              <div className="pr-card p-5 space-y-4">
                <div className="flex flex-col md:flex-row md:items-center justify-between gap-3">
                  <div className="space-y-1">
                    <div className="pr-eyebrow">
                      Android • APK Builds (LAN Bridge)
                    </div>
                    <h2 className="text-lg font-semibold text-white">Android Phones &amp; Tablets</h2>
                    <p className="text-xs text-zinc-400 leading-relaxed max-w-3xl">
                      Patch a Fortnite Android <span className="font-mono text-zinc-200">.apk</span> with{' '}
                      <span className="font-mono text-zinc-200">assets/UE4CommandLine.txt</span>, re-sign it with your own key, and connect to the host LAN Bridge over Wi-Fi or a private Tailscale network.
                    </p>
                  </div>
                  <button
                    type="button"
                    onClick={() => {
                      setSelectedDeviceId('android');
                      setActiveView('devices');
                    }}
                    className="pr-btn pr-btn-ghost pr-btn-sm shrink-0 whitespace-nowrap"
                  >
                    Open Android Guide
                  </button>
                </div>
                <div className="flex flex-wrap gap-2">
                  <a
                    href="/api/downloads/patch_android_apk.py"
                    download
                    className="pr-btn pr-btn-ghost"
                  >
                    <Terminal className="w-3.5 h-3.5" />
                    patch_android_apk.py
                  </a>
                </div>
                <div className="text-[11px] text-zinc-500">
                  No certificate service is needed. Align and sign the patched APK with <span className="font-mono text-zinc-400">zipalign</span> + <span className="font-mono text-zinc-400">apksigner</span>, uninstall the old Fortnite app, then install it.
                </div>
              </div>

              {/* Quick Info Strip for Consoles & No-Launch Locker */}
              <div className="grid grid-cols-1 lg:grid-cols-2 gap-5">
                <div className="pr-card p-5 flex items-start justify-between gap-4">
                  <div className="space-y-1">
                    <h3 className="text-sm font-semibold text-white">Xbox Dev Mode, PS4/PS5, Switch, iOS &amp; Android</h3>
                    <p className="text-xs text-zinc-400">
                      Install Project R on your PC/Mac/Linux first, then open Hardware &amp; Tutorials for the copy-paste config, PS5 Itemzflow loose-folder fix (no <span className="font-mono text-zinc-200">.pkg</span> needed), the iOS v3.5 patch + Root CA steps, the Android APK patch + re-sign steps, the PS4 fPKG steps, and the Switch homebrew notes.
                    </p>
                  </div>
                  <button
                    type="button"
                    onClick={() => setActiveView('devices')}
                    className="pr-btn pr-btn-ghost pr-btn-sm shrink-0 whitespace-nowrap"
                  >
                    Open Guide
                  </button>
                </div>

                <div className="pr-card p-5 flex items-start justify-between gap-4">
                  <div className="space-y-1">
                    <h3 className="text-sm font-semibold text-white">Edit Locker &amp; Stats Without Installing</h3>
                    <p className="text-xs text-zinc-400">
                      Customize skins, V-Bucks, career stats, seasons, and the Item Shop right inside this site or using Discord commands while the game is closed.
                    </p>
                  </div>
                  <button
                    type="button"
                    onClick={() => setActiveView('locker-stats')}
                    className="pr-btn pr-btn-primary pr-btn-sm shrink-0 whitespace-nowrap"
                  >
                    Open Locker
                  </button>
                </div>
              </div>
            </section>
          ) : activeView === 'locker-stats' ? (
            <section className="space-y-5">
              {/* Account Header & Mode Bar */}
              <div className="pr-card p-5 space-y-4">
                <div className="space-y-1.5 min-w-0">
                  <div className="flex flex-wrap items-center gap-2.5">
                    <h2 className="text-base font-semibold text-white">
                      {vault?.displayName || 'ProjectRPlayer'} — Offline Locker &amp; Career Stats
                    </h2>
                    <span className="inline-flex items-center gap-1.5 rounded-full border border-emerald-400/25 bg-emerald-400/10 px-2.5 py-0.5 text-[10px] font-semibold uppercase tracking-[0.12em] text-emerald-300">
                      <span className="h-1.5 w-1.5 rounded-full bg-emerald-400" />
                      {gatewayStatus?.connected
                        ? `Bot Online (@${gatewayStatus.botTag || 'ProjectR-Bot'})`
                        : 'Portal Vault Ready'}
                    </span>
                  </div>
                  <p className="text-xs text-zinc-400 max-w-3xl leading-relaxed">
                    Modify Cosmetics, V-Bucks, Career Stats, Seasons, and Item Shop directly here or with Discord slash commands without launching Fortnite.
                    {vault?.lastModifiedBy ? (
                      <span className="text-zinc-300"> Last synced by {vault.lastModifiedBy}.</span>
                    ) : null}
                  </p>
                </div>

                <div className="flex flex-wrap items-center gap-2.5">
                  <select
                    aria-label="Active Season Version"
                    value={vault?.buildVersion || '44.10'}
                    disabled={vaultBusy}
                    onChange={(e) =>
                      void mutateVault(
                        '/api/vault/season',
                        { buildVersion: e.target.value },
                        `Switched active season to ${e.target.value.toUpperCase().startsWith('OT') ? e.target.value : `v${e.target.value}`}.`,
                      )
                    }
                    className="pr-input font-mono text-xs"
                  >
                    {SEASON_OPTIONS.map((s) => (
                      <option key={s.version} value={s.version}>
                        {s.label}
                      </option>
                    ))}
                  </select>

                  <div className="pr-segmented inline-flex text-xs">
                    <button
                      type="button"
                      disabled={vaultBusy}
                      onClick={() =>
                        void mutateVault(
                          '/api/vault/mode',
                          { progressionMode: 'unlock_all' },
                          'Unlock All active: maxed V-Bucks (1M), BP Level 1000, STW PL 145, and all released OT1–v44.10 cosmetics (unreleased excluded).',
                        )
                      }
                      className={`pr-seg-btn ${
                        vault?.progressionMode !== 'progression' ? 'pr-seg-btn-active' : ''
                      }`}
                    >
                      Unlock All
                    </button>
                    <button
                      type="button"
                      disabled={vaultBusy}
                      onClick={() =>
                        void mutateVault(
                          '/api/vault/mode',
                          { progressionMode: 'progression' },
                          'Locker mode set to Progression.',
                        )
                      }
                      className={`pr-seg-btn ${
                        vault?.progressionMode === 'progression' ? 'pr-seg-btn-active' : ''
                      }`}
                    >
                      Progression
                    </button>
                  </div>

                  <button
                    type="button"
                    onClick={() => void loadVault()}
                    className="pr-btn pr-btn-ghost pr-btn-sm"
                  >
                    <RefreshCw className="w-3.5 h-3.5" />
                    Sync with Bot
                  </button>
                </div>
              </div>

              {/* V-Bucks, Career Stats & Progressive Skins */}
              <div className="grid grid-cols-1 lg:grid-cols-3 gap-5">
                {/* V-Bucks & Economy */}
                <div className="pr-card p-5 space-y-4">
                  <div className="flex items-center justify-between">
                    <h3 className="text-sm font-semibold text-white flex items-center gap-2">
                      <Coins className="w-4 h-4 text-white" />
                      V-Bucks &amp; Economy
                    </h3>
                    <span className="text-xs font-mono text-zinc-400">
                      Refunds: {vault?.returnTickets ?? 3}/3
                    </span>
                  </div>

                  <div>
                    <div className="text-2xl font-semibold font-mono tabular-nums text-zinc-200">
                      {(vault?.vbucks ?? 1_000_000).toLocaleString()} V-Bucks
                    </div>
                    <div className="text-xs text-zinc-400 mt-1">
                      Target Device: <span className="font-mono text-zinc-200">{vault?.targetDevice || 'windows_desktop'}</span>
                    </div>
                  </div>

                  <div className="flex items-center gap-2">
                    <input
                      type="number"
                      min={0}
                      max={1000000}
                      value={vbucksInput}
                      onChange={(e) => setVbucksInput(e.target.value)}
                      aria-label="V-Bucks Amount"
                      className="pr-input flex-1 min-w-0 font-mono tabular-nums"
                    />
                    <button
                      type="button"
                      disabled={vaultBusy}
                      onClick={() =>
                        void mutateVault(
                          '/api/vault/vbucks',
                          { amount: Number(vbucksInput) },
                          `Set V-Bucks balance to ${Number(vbucksInput || 0).toLocaleString()}.`,
                        )
                      }
                      className="pr-btn pr-btn-primary pr-btn-sm"
                    >
                      Set
                    </button>
                  </div>

                  <div className="flex flex-wrap gap-2">
                    <button
                      type="button"
                      disabled={vaultBusy}
                      onClick={() => {
                        const next = Math.min(1_000_000, (vault?.vbucks ?? 0) + 5000);
                        void mutateVault('/api/vault/vbucks', { amount: next }, `Added 5,000 V-Bucks.`);
                      }}
                      className="pr-chip"
                    >
                      +5,000
                    </button>
                    <button
                      type="button"
                      disabled={vaultBusy}
                      onClick={() =>
                        void mutateVault('/api/vault/vbucks', { amount: 100000 }, 'Set V-Bucks balance to 100,000.')
                      }
                      className="pr-chip"
                    >
                      100,000
                    </button>
                    <button
                      type="button"
                      disabled={vaultBusy}
                      onClick={() =>
                        void mutateVault('/api/vault/vbucks', { amount: 13500 }, 'Reset V-Bucks balance to 13,500.')
                      }
                      className="pr-chip"
                    >
                      13,500
                    </button>
                  </div>
                </div>

                {/* Career Stats & Battle Pass */}
                <div className="pr-card p-5 space-y-3">
                  <div className="flex items-center justify-between">
                    <h3 className="text-sm font-semibold text-white flex items-center gap-2">
                      <Trophy className="w-4 h-4 text-white" />
                      Career Stats &amp; Battle Pass
                    </h3>
                    <span className="text-xs font-mono text-zinc-400">
                      {(vault?.xp ?? 80_000_000).toLocaleString()} XP
                    </span>
                  </div>

                  <div className="grid grid-cols-2 gap-2.5 text-xs">
                    <label className="space-y-1">
                      <span className="text-zinc-400 block">Victory Royales</span>
                      <input
                        type="number"
                        min={0}
                        max={100000}
                        value={winsInput}
                        onChange={(e) => setWinsInput(e.target.value)}
                        className="pr-input w-full font-mono tabular-nums"
                      />
                    </label>
                    <label className="space-y-1">
                      <span className="text-zinc-400 block">Eliminations</span>
                      <input
                        type="number"
                        min={0}
                        max={1000000}
                        value={elimsInput}
                        onChange={(e) => setElimsInput(e.target.value)}
                        className="pr-input w-full font-mono tabular-nums"
                      />
                    </label>
                    <label className="space-y-1">
                      <span className="text-zinc-400 block">Matches Played</span>
                      <input
                        type="number"
                        min={0}
                        max={1000000}
                        value={matchesInput}
                        onChange={(e) => setMatchesInput(e.target.value)}
                        className="pr-input w-full font-mono tabular-nums"
                      />
                    </label>
                    <label className="space-y-1">
                      <span className="text-zinc-400 block">Battle Pass Level</span>
                      <input
                        type="number"
                        min={1}
                        max={1000}
                        value={bpLevelInput}
                        onChange={(e) => setBpLevelInput(e.target.value)}
                        className="pr-input w-full font-mono tabular-nums"
                      />
                    </label>
                  </div>

                  <div className="flex flex-wrap items-center gap-2 pt-2 border-t border-white/[0.06]">
                    <button
                      type="button"
                      disabled={vaultBusy}
                      onClick={() =>
                        void mutateVault(
                          '/api/vault/stats',
                          {
                            wins: Number(winsInput),
                            eliminations: Number(elimsInput),
                            matchesPlayed: Number(matchesInput),
                            battlePassLevel: Number(bpLevelInput),
                            stwPowerLevel: Number(stwPlInput),
                          },
                          'Saved Career Stats & Battle Pass Level.',
                        )
                      }
                      className="pr-btn pr-btn-primary flex-1"
                    >
                      Save Stats
                    </button>
                    <button
                      type="button"
                      disabled={vaultBusy}
                      onClick={() => {
                        const next = Math.min(1000, (vault?.battlePassLevel ?? 1) + 1);
                        setBpLevelInput(String(next));
                        void mutateVault('/api/vault/stats', { battlePassLevel: next }, `Purchased Battle Pass Level +1 (Level ${next}).`);
                      }}
                      className="pr-btn pr-btn-ghost"
                    >
                      +1 BP Lvl (950 V)
                    </button>
                    <button
                      type="button"
                      disabled={vaultBusy}
                      onClick={() => {
                        const next = Math.min(1000, (vault?.battlePassLevel ?? 1) + 10);
                        setBpLevelInput(String(next));
                        void mutateVault('/api/vault/stats', { battlePassLevel: next }, `Purchased Battle Pass Bundles +10 (Level ${next}).`);
                      }}
                      className="pr-btn pr-btn-ghost"
                    >
                      +10 Levels
                    </button>
                    <button
                      type="button"
                      disabled={vaultBusy}
                      onClick={() => {
                        setBpLevelInput('1000');
                        void mutateVault('/api/vault/stats', { battlePassLevel: 1000 }, 'Maxed Battle Pass Level to 1000 (80M XP).');
                      }}
                      className="pr-btn pr-btn-primary"
                    >
                      Max BP (1000)
                    </button>
                  </div>
                </div>

                {/* Progressive Styles */}
                <div className="pr-card p-5 space-y-4">
                  <div className="flex items-start justify-between gap-2">
                    <h3 className="text-sm font-semibold text-white">Progressive Skin Levels</h3>
                    <span className="text-[11px] font-mono text-zinc-400 text-right whitespace-nowrap">
                      {vault?.progressionMode === 'unlock_all' && (vaultCacheStats?.releasedCount ?? 0) > 100
                        ? `${vaultCacheStats!.releasedCount!.toLocaleString()} Released Items`
                        : `${vault?.grantedItems.length ?? 0} Featured Items`}
                    </span>
                  </div>

                  <div className="space-y-2">
                    <div className="flex items-center justify-between text-xs">
                      <span className="text-zinc-200 font-medium">Solid Gold Peely</span>
                      <span className="font-mono tabular-nums text-zinc-200">
                        {vault?.solidGoldPeelyPercent ?? 100}% (Lvl{' '}
                        {Math.trunc(((vault?.solidGoldPeelyPercent ?? 100) * 350) / 100)}/350)
                      </span>
                    </div>
                    <input
                      type="range"
                      min={0}
                      max={100}
                      value={vault?.solidGoldPeelyPercent ?? 100}
                      onChange={(e) => {
                        const pct = Number(e.target.value);
                        setVault((prev) => (prev ? { ...prev, solidGoldPeelyPercent: pct } : prev));
                      }}
                      onMouseUp={(e) =>
                        void mutateVault('/api/vault/progressive', {
                          solidGoldPeelyPercent: Number((e.target as HTMLInputElement).value),
                        })
                      }
                      onTouchEnd={(e) =>
                        void mutateVault('/api/vault/progressive', {
                          solidGoldPeelyPercent: Number((e.target as HTMLInputElement).value),
                        })
                      }
                      onKeyUp={(e) =>
                        void mutateVault('/api/vault/progressive', {
                          solidGoldPeelyPercent: Number((e.target as HTMLInputElement).value),
                        })
                      }
                      className="w-full accent-indigo-400"
                    />
                  </div>

                  <div className="space-y-2">
                    <div className="flex items-center justify-between text-xs">
                      <span className="text-zinc-200 font-medium">Scratched 8-Ball Corruption</span>
                      <span className="font-mono tabular-nums text-zinc-200">
                        {vault?.scratched8BallPercent ?? 100}%
                      </span>
                    </div>
                    <input
                      type="range"
                      min={0}
                      max={100}
                      value={vault?.scratched8BallPercent ?? 100}
                      onChange={(e) => {
                        const pct = Number(e.target.value);
                        setVault((prev) => (prev ? { ...prev, scratched8BallPercent: pct } : prev));
                      }}
                      onMouseUp={(e) =>
                        void mutateVault('/api/vault/progressive', {
                          scratched8BallPercent: Number((e.target as HTMLInputElement).value),
                        })
                      }
                      onTouchEnd={(e) =>
                        void mutateVault('/api/vault/progressive', {
                          scratched8BallPercent: Number((e.target as HTMLInputElement).value),
                        })
                      }
                      onKeyUp={(e) =>
                        void mutateVault('/api/vault/progressive', {
                          scratched8BallPercent: Number((e.target as HTMLInputElement).value),
                        })
                      }
                      className="w-full accent-indigo-400"
                    />
                  </div>

                  <div className="text-[11px] text-zinc-400 pt-1">
                    Or run <span className="font-mono text-zinc-200">/peely</span> or{' '}
                    <span className="font-mono text-zinc-200">/stats</span> in Discord to adjust live.
                  </div>
                </div>
              </div>

              {/* AK47 × Fortnite.gg Locker Image Generator */}
              <LockerCheckerPanel />

              {/* Active Equipped Loadout + Locker Inventory */}
              <div className="pr-card overflow-hidden">
                <div className="px-5 py-4 border-b border-white/[0.06] space-y-4">
                  <div className="flex flex-col md:flex-row md:items-center justify-between gap-3">
                    <div>
                      <h3 className="text-base font-semibold text-white">Active Loadout &amp; Locker Inventory</h3>
                      <p className="text-xs text-zinc-400 mt-0.5">
                        {vault?.progressionMode === 'unlock_all' && (vaultCacheStats?.releasedCount ?? 0) > 100
                          ? `Unlock All is active (${vaultCacheStats!.releasedCount!.toLocaleString()} released OT1–v44.10 items owned; ${vaultCacheStats!.unreleasedExcluded?.toLocaleString() ?? 0} unreleased excluded). Featured items below are pinned quick-equip shortcuts.`
                          : 'Grant new cosmetics by Template ID, equip them into your active preset, or revoke items anytime.'}
                      </p>
                    </div>
                    <form
                      onSubmit={(e) => {
                        e.preventDefault();
                        if (!grantTemplateInput.trim()) return;
                        void mutateVault(
                          '/api/vault/grant',
                          { templateId: grantTemplateInput.trim() },
                          `Granted ${grantTemplateInput.trim()} to Locker.`,
                        );
                        setGrantTemplateInput('');
                      }}
                      className="flex items-center gap-2 w-full md:w-auto"
                    >
                      <input
                        type="text"
                        value={grantTemplateInput}
                        onChange={(e) => setGrantTemplateInput(e.target.value)}
                        placeholder="AthenaCharacter:CID_028_..."
                        className="pr-input flex-1 w-full font-mono text-xs"
                      />
                      <button
                        type="submit"
                        disabled={vaultBusy || !grantTemplateInput.trim()}
                        className="pr-btn pr-btn-accent disabled:opacity-50 whitespace-nowrap"
                      >
                        <Plus className="w-3.5 h-3.5" />
                        Grant Item
                      </button>
                    </form>
                  </div>

                  {/* Equipped Loadout Slots */}
                  <div className="grid grid-cols-2 sm:grid-cols-4 lg:grid-cols-8 gap-2.5">
                    {equippedSlotSummary.map((slot) => (
                      <div
                        key={slot.slot}
                        className="pr-card-soft p-2.5 space-y-0.5"
                      >
                        <div className="text-[10px] font-mono uppercase tracking-wider text-zinc-500">
                          {slot.label}
                        </div>
                        <div className="text-xs font-medium text-white truncate" title={slot.templateId}>
                          {slot.displayName}
                        </div>
                      </div>
                    ))}
                  </div>

                  {/* Quick-Grant Presets + Exclusive Skins Presets + Filters */}
                  <div className="space-y-3 pt-1">
                    <div className="flex flex-wrap items-center gap-1.5 text-xs">
                      <span className="text-zinc-400 mr-1">Exclusive Presets:</span>
                      {[
                        { label: 'Renegade Raider', tid: 'AthenaCharacter:CID_028_Athena_Commando_F_RenegadeRaider' },
                        { label: 'Aerial Assault', tid: 'AthenaCharacter:CID_017_Athena_Commando_M' },
                        { label: 'Purple Skull', tid: 'AthenaCharacter:CID_030_Athena_Commando_M_Halloween' },
                        { label: 'Pink Ghoul', tid: 'AthenaCharacter:CID_029_Athena_Commando_F_Halloween' },
                        { label: 'Black Knight', tid: 'AthenaCharacter:CID_035_Athena_Commando_M_Medieval' },
                        { label: 'Galaxy', tid: 'AthenaCharacter:CID_175_Athena_Commando_M_Celestial' },
                        { label: 'IKONIK', tid: 'AthenaCharacter:CID_313_Athena_Commando_M_KpopFashion' },
                        { label: 'Wonder', tid: 'AthenaCharacter:CID_434_Athena_Commando_F_Stealth' },
                        { label: 'Honor Guard', tid: 'AthenaCharacter:CID_342_Athena_Commando_M_StreetRacerMetallic' },
                        { label: 'Wildcat', tid: 'AthenaCharacter:CID_909_Athena_Commando_M_Cat' },
                        { label: 'Travis Scott', tid: 'AthenaCharacter:CID_703_Athena_Commando_M_Cyclone' },
                        { label: 'Raiders Revenge', tid: 'AthenaPickaxe:Pickaxe_Lockjaw' },
                        { label: 'Mako Glider', tid: 'AthenaGlider:Glider_ID_001_Shark' },
                        { label: 'Floss Emote', tid: 'AthenaDance:EID_Floss' },
                      ].map((item) => (
                        <button
                          key={item.tid}
                          type="button"
                          disabled={vaultBusy}
                          onClick={() =>
                            void mutateVault(
                              '/api/vault/grant',
                              { templateId: item.tid, name: item.label },
                              `Granted ${item.label} to Locker.`,
                            )
                          }
                          className="pr-chip pr-chip-xs"
                        >
                          ★ {item.label}
                        </button>
                      ))}
                    </div>

                    <div className="flex flex-col lg:flex-row lg:items-center justify-between gap-3">
                      <div className="flex flex-wrap items-center gap-1.5 text-xs">
                        <span className="text-zinc-400 mr-1">Quick Grant:</span>
                        {QUICK_GRANT_PRESETS.map((preset) => (
                          <button
                            key={preset.templateId}
                            type="button"
                            disabled={vaultBusy}
                            onClick={() =>
                              void mutateVault(
                                '/api/vault/grant',
                                { templateId: preset.templateId, name: preset.label },
                                `Granted ${preset.label} to Locker.`,
                              )
                            }
                            className="pr-chip pr-chip-xs"
                          >
                            + {preset.label}
                          </button>
                        ))}
                      </div>

                      <div className="relative w-full lg:w-64">
                        <Search className="w-3.5 h-3.5 text-zinc-500 absolute left-3 top-1/2 -translate-y-1/2" />
                        <input
                          type="text"
                          value={lockerSearch}
                          onChange={(e) => setLockerSearch(e.target.value)}
                          placeholder="Search Locker items..."
                          className="pr-input pr-search w-full pr-3 text-xs"
                        />
                      </div>
                    </div>
                  </div>
                </div>

                <div className="px-5 py-2.5 border-b border-white/[0.06] flex flex-wrap items-center gap-4">
                  {(
                    [
                      'All',
                      'Outfit',
                      'Back Bling',
                      'Pickaxe',
                      'Glider',
                      'Emote',
                      'Wrap',
                      'Kicks',
                      'Vehicle',
                      'Instrument',
                    ] as LockerCategoryFilter[]
                  ).map((cat) => (
                    <button
                      key={cat}
                      type="button"
                      onClick={() => setLockerCategory(cat)}
                      className={`pr-tab ${lockerCategory === cat ? 'pr-tab-active' : ''}`}
                    >
                      {cat}
                    </button>
                  ))}
                </div>

                <div className="overflow-x-auto">
                  <table className="w-full text-left border-collapse">
                    <thead>
                      <tr className="pr-table-head border-b border-white/[0.06]">
                        <th className="py-2.5 px-5 font-medium">Cosmetic</th>
                        <th className="py-2.5 px-4 font-medium">Category</th>
                        <th className="py-2.5 px-4 font-medium">Rarity</th>
                        <th className="py-2.5 px-4 font-medium">Template ID</th>
                        <th className="py-2.5 px-5 font-medium text-right">Actions</th>
                      </tr>
                    </thead>
                    <tbody className="divide-y divide-white/[0.06] text-xs">
                      {filteredLockerItems.length === 0 ? (
                        <tr>
                          <td colSpan={5} className="py-8 text-center text-zinc-400">
                            No Locker items match your current filter.
                          </td>
                        </tr>
                      ) : (
                        filteredLockerItems.map((item, idx) => {
                          const targetSlot = CATEGORY_TO_SLOT[item.category];
                          const isEquipped =
                            Boolean(targetSlot) &&
                            vault?.equipped[targetSlot!]?.toLowerCase() === item.templateId.toLowerCase();
                          return (
                            <tr key={`${item.templateId}-${idx}`} className="pr-row">
                              <td className="py-2.5 px-5 font-medium text-white whitespace-nowrap">
                                {item.name}
                              </td>
                              <td className="py-2.5 px-4 text-zinc-300 whitespace-nowrap">{item.category}</td>
                              <td className="py-2.5 px-4 text-zinc-200 whitespace-nowrap">{item.rarity}</td>
                              <td className="py-2.5 px-4 font-mono text-[11px] text-zinc-400 max-w-xs truncate">
                                {item.templateId}
                              </td>
                              <td className="py-2.5 px-5 text-right whitespace-nowrap space-x-2">
                                {targetSlot && (
                                  <button
                                    type="button"
                                    disabled={vaultBusy || isEquipped}
                                    onClick={() =>
                                      void mutateVault(
                                        '/api/vault/equip',
                                        { slot: targetSlot, templateId: item.templateId },
                                        `Equipped ${item.name}.`,
                                      )
                                    }
                                    className={`pr-chip ${isEquipped ? 'pr-chip-active' : ''}`}
                                  >
                                    {isEquipped ? 'Equipped' : 'Equip'}
                                  </button>
                                )}
                                <button
                                  type="button"
                                  disabled={vaultBusy}
                                  onClick={() =>
                                    void mutateVault(
                                      '/api/vault/revoke',
                                      { templateId: item.templateId },
                                      `Removed ${item.name} from Locker.`,
                                    )
                                  }
                                  title="Remove from Locker"
                                  className="pr-chip p-1.5 hover:text-red-300 text-zinc-400"
                                >
                                  <Trash2 className="w-3.5 h-3.5" />
                                </button>
                              </td>
                            </tr>
                          );
                        })
                      )}
                    </tbody>
                  </table>
                </div>
              </div>

              {/* 24h ProjectR-ShopAI + STW Missions */}
              <div className="grid grid-cols-1 lg:grid-cols-2 gap-5">
                <div className="pr-card p-5 space-y-4">
                  <div className="flex items-center justify-between gap-2">
                    <div>
                      <h3 className="text-sm font-semibold text-white flex items-center gap-2">
                        <ShoppingBag className="w-4 h-4 text-white" />
                        24h ProjectR-ShopAI Catalog
                      </h3>
                      <p className="text-xs text-zinc-400 mt-0.5">
                        Purchase items directly with your offline V-Bucks balance.
                      </p>
                    </div>
                    <button
                      type="button"
                      disabled={vaultBusy}
                      onClick={() =>
                        void mutateVault('/api/vault/shop/rotate', {}, 'Rotated 24h AI Item Shop offers.')
                      }
                      className="pr-chip"
                    >
                      <RefreshCw className="w-3.5 h-3.5" />
                      Rotate Shop
                    </button>
                  </div>

                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                    {(vault?.shopOffers || []).map((offer) => {
                      const alreadyOwned = vault?.grantedItems.some(
                        (i) => i.templateId.toLowerCase() === offer.templateId.toLowerCase(),
                      );
                      return (
                        <div
                          key={offer.offerId}
                          className="pr-code flex flex-col justify-between gap-2.5"
                        >
                          <div>
                            <div className="text-[10px] font-mono uppercase tracking-wider text-zinc-400">
                              {offer.section} • {offer.rarity}
                            </div>
                            <div className="text-sm font-semibold text-white mt-0.5">{offer.title}</div>
                            <div className="text-xs text-zinc-400 mt-0.5">{offer.description}</div>
                          </div>
                          <div className="flex items-center justify-between gap-2 pt-1">
                            <span className="text-xs font-mono tabular-nums text-zinc-200 font-semibold">
                              {offer.priceVbucks.toLocaleString()} V-Bucks
                            </span>
                            <button
                              type="button"
                              disabled={vaultBusy || Boolean(alreadyOwned)}
                              onClick={() => void mutateVault('/api/vault/shop/buy', { offerId: offer.offerId })}
                              className={`pr-chip pr-chip-xs font-semibold ${alreadyOwned ? 'pr-chip-active' : 'pr-chip-primary'}`}
                            >
                              {alreadyOwned ? 'Owned' : 'Buy'}
                            </button>
                          </div>
                        </div>
                      );
                    })}
                  </div>
                </div>

                <div className="pr-card p-5 space-y-4">
                  <div>
                    <h3 className="text-sm font-semibold text-white">
                      Save the World Missions (PL {vault?.stwPowerLevel ?? 145} • Twine Peaks Unlocked)
                    </h3>
                    <p className="text-xs text-zinc-400 mt-0.5">
                      Stonewood through Twine Peaks PL 145 &amp; 144 Schematics ready for solo or LAN play.
                    </p>
                  </div>

                  <div className="overflow-x-auto">
                    <table className="w-full text-left border-collapse">
                      <thead>
                        <tr className="pr-table-head border-b border-white/[0.06]">
                          <th className="py-2 pr-3 font-medium">Zone</th>
                          <th className="py-2 pr-3 font-medium">Mission</th>
                          <th className="py-2 pr-3 font-medium">Power</th>
                          <th className="py-2 font-medium text-right">Reward</th>
                        </tr>
                      </thead>
                      <tbody className="divide-y divide-white/[0.06] text-xs">
                        {stwMissions.map((m) => (
                          <tr key={m.missionName}>
                            <td className="py-2.5 pr-3 text-zinc-300 whitespace-nowrap">{m.zone}</td>
                            <td className="py-2.5 pr-3 text-white font-medium">{m.missionName}</td>
                            <td className="py-2.5 pr-3 font-mono tabular-nums text-zinc-400">PL {m.powerLevel}</td>
                            <td className="py-2.5 text-right font-mono tabular-nums text-zinc-200 whitespace-nowrap">
                              +{m.vbucksReward} V-Bucks
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                </div>
              </div>
            </section>
          ) : activeView === 'bot-linking' ? (
            <>
              {/* Step 1 + Step 2 Flat Grid */}
              <section className="grid grid-cols-1 lg:grid-cols-2 gap-5">
                {/* Account & OAuth Card */}
                <div className="pr-card p-5 space-y-4">
                  <div className="flex items-start justify-between gap-3">
                    <div>
                      <h2 className="text-base font-semibold text-white">1. Link Discord Account</h2>
                      <p className="text-xs text-zinc-400 mt-1">
                        Sign in with Discord OAuth to fetch servers where you have Administrator or Manage Server permission.
                      </p>
                    </div>
                  </div>

                  {status?.connected && status.user ? (
                    <div className="pr-card-soft flex items-center justify-between gap-3 p-3">
                      <div className="flex items-center gap-3 min-w-0">
                        {status.user.avatarUrl ? (
                          <img
                            src={status.user.avatarUrl}
                            alt={status.user.displayName}
                            className="pr-avatar object-cover shrink-0"
                          />
                        ) : (
                          <div className="pr-avatar text-sm font-semibold text-white shrink-0">
                            {status.user.displayName.slice(0, 2).toUpperCase()}
                          </div>
                        )}
                        <div className="min-w-0">
                          <div className="text-sm font-semibold text-white truncate">
                            {status.user.displayName}
                          </div>
                          <div className="text-xs font-mono text-zinc-400 truncate">
                            @{status.user.username} • ID {status.user.id}
                          </div>
                        </div>
                      </div>
                      <span className="text-xs font-medium text-white shrink-0">Verified</span>
                    </div>
                  ) : (
                    <div className="pr-card-soft p-4 space-y-3">
                      <p className="text-xs text-zinc-300 leading-relaxed">
                        {status && !status.oauthConfigured
                          ? 'Set DISCORD_CLIENT_ID and DISCORD_CLIENT_SECRET in the local environment and register the callback URL below in the Discord Developer Portal.'
                          : 'Click Connect Discord Account to authorize read access to your Discord username and server list.'}
                      </p>
                      <button
                        type="button"
                        onClick={() => void handleConnectDiscord(false)}
                        disabled={connecting}
                        className="pr-btn pr-btn-primary"
                      >
                        <Link2 className="w-3.5 h-3.5" />
                        {connecting ? 'Waiting for Discord...' : 'Connect Discord Account'}
                      </button>
                    </div>
                  )}

                  {status?.linkedBinding && (
                    <div className="pr-card-soft p-3 text-xs space-y-1">
                      <div className="font-semibold text-zinc-200">Active Server Binding</div>
                      <div className="text-zinc-300">
                        Server: <span className="font-medium text-white">{status.linkedBinding.guildName}</span>{' '}
                        (<span className="font-mono">{status.linkedBinding.guildId}</span>)
                      </div>
                      <div className="text-zinc-400 font-mono tabular-nums">
                        App ID {status.linkedBinding.botClientId} • Permissions {status.linkedBinding.permissionsMask}
                      </div>
                    </div>
                  )}
                </div>

                {/* Bot Invite & Permissions Builder */}
                <div className="pr-card p-5 space-y-4">
                  <div>
                    <h2 className="text-base font-semibold text-white">2. Bot Application &amp; Invite URL</h2>
                    <p className="text-xs text-zinc-400 mt-1">
                      Enter your Discord Application Client ID (Snowflake) and choose bot permissions to invite ProjectR-Bot to your server.
                    </p>
                  </div>

                  <div className="space-y-1.5">
                    <label htmlFor="bot-client-id" className="block text-xs font-medium text-zinc-300">
                      Discord Application Client ID
                    </label>
                    <input
                      id="bot-client-id"
                      type="text"
                      inputMode="numeric"
                      value={botClientId}
                      onChange={(e) => setBotClientId(e.target.value)}
                      placeholder="1290000000000000000"
                      className="pr-input w-full font-mono tabular-nums"
                    />
                  </div>

                  <div className="space-y-2">
                    <div className="flex items-center justify-between text-xs">
                      <span className="font-medium text-zinc-300 flex items-center gap-1.5">
                        <SlidersHorizontal className="w-3.5 h-3.5 text-zinc-400" />
                        Server Permissions
                      </span>
                      <span className="font-mono tabular-nums text-zinc-400">Mask: {permissionsMask}</span>
                    </div>
                    <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                      {BOT_PERMISSIONS.map((perm) => {
                        const checked = selectedPermIds.includes(perm.id);
                        return (
                          <label
                            key={perm.id}
                            className="pr-card-soft flex items-center gap-2 px-2.5 py-1.5 text-xs text-zinc-200 cursor-pointer"
                          >
                            <input
                              type="checkbox"
                              checked={checked}
                              onChange={() => togglePermission(perm.id)}
                              className="accent-white"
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
                          className="pr-btn pr-btn-primary"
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
                            className="pr-btn pr-btn-primary"
                          >
                            <ExternalLink className="w-3.5 h-3.5" />
                            {selectedGuild ? `Direct Invite (${selectedGuild.name})` : 'Direct Bot Invite'}
                          </a>
                          <button
                            type="button"
                            onClick={() => void copyText('invite', inviteUrl)}
                            className="pr-btn pr-btn-ghost"
                          >
                            {copiedKey === 'invite' ? <Check className="w-3.5 h-3.5 text-white" /> : <Copy className="w-3.5 h-3.5" />}
                            {copiedKey === 'invite' ? 'Copied Invite URL' : 'Copy Invite Link'}
                          </button>
                        </>
                      )}
                    </div>
                    <p className="text-[11px] text-zinc-400 leading-relaxed">
                      If Discord says <span className="text-zinc-200 font-medium">&quot;Integration requires code grant&quot;</span>: either use <span className="text-zinc-200 font-medium">Add Bot via Code Grant</span> above, or open the Discord Developer Portal &rarr; <span className="text-zinc-200">Bot &rarr; Authorization Flow</span> and turn <span className="text-zinc-200 font-medium">Requires OAuth2 Code Grant</span> OFF for Direct Invite links.
                    </p>
                  </div>
                </div>
              </section>

              {/* Server Table */}
              <section className="pr-card overflow-hidden">
                <div className="px-5 py-4 border-b border-white/[0.06] flex flex-col sm:flex-row sm:items-center justify-between gap-3">
                  <div>
                    <h2 className="text-base font-semibold text-white">3. Choose a Discord Server</h2>
                    <p className="text-xs text-zinc-400 mt-0.5">
                      Pick which server you want pre-selected for bot installation and saved to your session binding.
                    </p>
                  </div>
                  <div className="relative w-full sm:w-64">
                    <Search className="w-3.5 h-3.5 text-zinc-500 absolute left-3 top-1/2 -translate-y-1/2" />
                    <input
                      type="text"
                      value={guildSearch}
                      onChange={(e) => setGuildSearch(e.target.value)}
                      placeholder="Filter servers..."
                      className="pr-input pr-search w-full pr-3 text-xs"
                    />
                  </div>
                </div>

                {!status?.connected ? (
                  <div className="p-8 text-center space-y-2">
                    <Server className="w-6 h-6 text-zinc-500 mx-auto" />
                    <div className="text-sm font-medium text-zinc-200">No Discord account linked</div>
                    <p className="text-xs text-zinc-400 max-w-md mx-auto">
                      Connect your Discord account above to load your servers here, or enter your Bot Client ID and click Add Bot to Discord Server to pick a server directly on Discord.
                    </p>
                  </div>
                ) : filteredGuilds.length === 0 ? (
                  <div className="p-8 text-center text-xs text-zinc-400">
                    No matching servers found for this Discord account.
                  </div>
                ) : (
                  <div className="overflow-x-auto">
                    <table className="w-full text-left border-collapse">
                      <thead>
                        <tr className="pr-table-head border-b border-white/[0.06]">
                          <th className="py-2.5 px-5 font-medium">Server</th>
                          <th className="py-2.5 px-4 font-medium">Server ID</th>
                          <th className="py-2.5 px-4 font-medium">Access</th>
                          <th className="py-2.5 px-5 font-medium text-right">Action</th>
                        </tr>
                      </thead>
                      <tbody className="divide-y divide-white/[0.06] text-xs">
                        {filteredGuilds.map((guild) => {
                          const isSelected = selectedGuildId === guild.id;
                          return (
                            <tr key={guild.id} className="pr-row">
                              <td className="py-2.5 px-5">
                                <div className="flex items-center gap-2.5">
                                  {guild.iconUrl ? (
                                    <img
                                      src={guild.iconUrl}
                                      alt={guild.name}
                                      className="pr-avatar-sm object-cover shrink-0"
                                    />
                                  ) : (
                                    <div className="pr-avatar-sm text-[11px] font-semibold text-zinc-300 shrink-0">
                                      {guild.name.slice(0, 2).toUpperCase()}
                                    </div>
                                  )}
                                  <span className="font-medium text-white truncate max-w-xs">{guild.name}</span>
                                </div>
                              </td>
                              <td className="py-2.5 px-4 font-mono tabular-nums text-zinc-400">{guild.id}</td>
                              <td className="py-2.5 px-4">
                                <span
                                  className={
                                    guild.owner
                                      ? 'text-zinc-200 font-medium'
                                      : guild.canManage
                                        ? 'text-white font-medium'
                                        : 'text-zinc-500'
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
                                  className={`pr-chip whitespace-nowrap ${isSelected ? 'pr-chip-active' : 'disabled:opacity-40'}`}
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
                <div className="pr-card p-5 space-y-3">
                  <div className="flex items-center justify-between gap-2">
                    <h3 className="text-sm font-semibold text-white">Local ProjectR.toml [discord] Block</h3>
                    <button
                      type="button"
                      onClick={() => void copyText('toml', tomlSnippet)}
                      className="pr-chip"
                    >
                      {copiedKey === 'toml' ? <Check className="w-3.5 h-3.5 text-white" /> : <Copy className="w-3.5 h-3.5" />}
                      {copiedKey === 'toml' ? 'Copied' : 'Copy'}
                    </button>
                  </div>
                  <p className="text-xs text-zinc-400">
                    Paste this into <span className="font-mono text-zinc-200">ProjectR.toml</span> next to <span className="font-mono text-zinc-200">ProjectR-Bot.exe</span> so Gateway Slash Commands target your linked server immediately.
                  </p>
                  <pre className="pr-code text-xs overflow-x-auto">
                    {tomlSnippet}
                  </pre>
                </div>

                <div className="pr-card p-5 space-y-3">
                  <div className="flex items-center justify-between gap-2">
                    <h3 className="text-sm font-semibold text-white">Bring Bot Online on Windows</h3>
                    <button
                      type="button"
                      onClick={() => void copyText('ps', powershellRunSnippet)}
                      className="pr-chip"
                    >
                      {copiedKey === 'ps' ? <Check className="w-3.5 h-3.5 text-white" /> : <Copy className="w-3.5 h-3.5" />}
                      {copiedKey === 'ps' ? 'Copied' : 'Copy PowerShell'}
                    </button>
                  </div>
                  <p className="text-xs text-zinc-400">
                    Discord bots go online automatically on launch or from this portal. With <span className="font-mono text-zinc-200">DISCORD_BOT_TOKEN</span> active, all {slashCommands.length || 20} commands run live and update Locker &amp; Stats even without Fortnite launched.
                  </p>
                  <pre className="pr-code text-xs overflow-x-auto">
                    {powershellRunSnippet}
                  </pre>
                  <div className="pt-1 flex items-center justify-between gap-2 text-[11px] text-zinc-400">
                    <span className="truncate font-mono text-zinc-200/90">
                      Callback: {status?.redirectUri || `${window.location.origin}/auth/callback`}
                    </span>
                    {status?.redirectUri && (
                      <button
                        type="button"
                        onClick={() => void copyText('redirect', status.redirectUri)}
                        className="shrink-0 text-zinc-300 hover:text-white underline"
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
              <div className="pr-card p-5 flex flex-col md:flex-row md:items-center justify-between gap-4">
                <div className="space-y-1">
                  <h2 className="text-base font-semibold text-white">
                    Launcher &amp; Game Slash Commands ({slashCommands.length || 20})
                  </h2>
                  <p className="text-xs text-zinc-400 max-w-2xl">
                    All commands execute 24/7 against the Project R Locker &amp; Stats vault even when Fortnite is not launched, and automatically clear duplicate per-server command entries.
                  </p>
                </div>
                <div className="flex flex-wrap items-center gap-2 shrink-0">
                  <button
                    type="button"
                    disabled={!status?.connected || !status?.hasBotToken || syncingCommands}
                    onClick={() => void handleRegisterCommands(true)}
                    className="pr-btn pr-btn-primary whitespace-nowrap"
                  >
                    <RefreshCw className={`w-3.5 h-3.5 ${syncingCommands ? 'animate-spin' : ''}`} />
                    {syncingCommands ? 'Syncing Commands...' : 'Sync Commands & Remove Duplicates'}
                  </button>
                </div>
              </div>

              {!status?.hasBotToken && (
                <div className="pr-card-soft px-4 py-3 text-xs text-zinc-300 leading-relaxed">
                  <span className="font-semibold text-white">Auto-sync on Launch:</span> Whenever you launch <span className="font-mono text-zinc-200">ProjectR-Bot</span> with <span className="font-mono text-zinc-200">DISCORD_BOT_TOKEN</span> set, it connects to Discord Gateway (marking the bot online) and registers all {slashCommands.length || 20} commands globally without duplicates.
                </div>
              )}

              <div className="pr-card overflow-hidden">
                <div className="px-5 py-3 border-b border-white/[0.06] flex flex-wrap items-center gap-4">
                  {(['All', 'Launcher', 'Game & Locker', 'Shop & STW', 'Diagnostics'] as CommandCategoryFilter[]).map(
                    (cat) => (
                      <button
                        key={cat}
                        type="button"
                        onClick={() => setCommandCategory(cat)}
                        className={`pr-tab ${commandCategory === cat ? 'pr-tab-active' : ''}`}
                      >
                        {cat}
                      </button>
                    ),
                  )}
                </div>

                <div className="overflow-x-auto">
                  <table className="w-full text-left border-collapse">
                    <thead>
                      <tr className="pr-table-head border-b border-white/[0.06]">
                        <th className="py-2.5 px-5 font-medium">Command</th>
                        <th className="py-2.5 px-4 font-medium">Area</th>
                        <th className="py-2.5 px-4 font-medium">Action in Launcher / Fortnite</th>
                        <th className="py-2.5 px-5 font-medium">Example Usage</th>
                      </tr>
                    </thead>
                    <tbody className="divide-y divide-white/[0.06] text-xs">
                      {filteredCommands.map((cmd) => (
                        <tr key={cmd.name} className="pr-row align-top">
                          <td className="py-3 px-5 whitespace-nowrap">
                            <span className="font-mono font-semibold text-zinc-200">/{cmd.name}</span>
                            {cmd.options && cmd.options.length > 0 && (
                              <div className="text-[11px] font-mono text-zinc-400 mt-1">
                                {cmd.options.map((o) => (o.required ? `<${o.name}>` : `[${o.name}]`)).join(' ')}
                              </div>
                            )}
                          </td>
                          <td className="py-3 px-4 text-zinc-300 whitespace-nowrap">{cmd.category}</td>
                          <td className="py-3 px-4 text-zinc-300">{cmd.description}</td>
                          <td className="py-3 px-5 font-mono text-[11px] text-zinc-400">
                            <div className="flex items-center justify-between gap-2">
                              <span className="truncate max-w-xs">{cmd.example}</span>
                              <button
                                type="button"
                                onClick={() => void copyText(`cmd-${cmd.name}`, cmd.example)}
                                className="pr-chip shrink-0 p-1 text-zinc-300"
                                title="Copy command example"
                              >
                                {copiedKey === `cmd-${cmd.name}` ? (
                                  <Check className="w-3 h-3 text-white" />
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
              <div className="pr-card p-5 space-y-4">
                <div className="flex flex-col md:flex-row md:items-center justify-between gap-4">
                  <div>
                    <h2 className="text-base font-semibold text-white">Supported Hardware &amp; Setup Tutorials</h2>
                    <p className="text-xs text-zinc-400 mt-1">
                      Select any device below for its complete step-by-step install tutorial, LAN Bridge settings, and generated <span className="font-mono text-zinc-200">DefaultEngine.ini</span>.
                    </p>
                  </div>
                  <div className="flex items-center gap-2 shrink-0">
                    <label htmlFor="lan-host-ip" className="text-xs text-zinc-400 whitespace-nowrap">
                      Host LAN IP
                    </label>
                    <input
                      id="lan-host-ip"
                      type="text"
                      value={lanHostIp}
                      onChange={(e) => setLanHostIp(e.target.value)}
                      placeholder="192.168.1.50"
                      className="pr-input w-36 font-mono tabular-nums"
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
                        className={`pr-device-tile text-left p-3.5 ${active ? 'pr-device-tile-active' : ''}`}
                      >
                        <div className="pr-eyebrow">
                          {dev.family}
                        </div>
                        <div className="text-sm font-semibold text-white mt-0.5">{dev.label}</div>
                        <div className="text-[11px] text-zinc-200 font-mono mt-1">{dev.artifact}</div>
                      </button>
                    );
                  })}
                </div>
              </div>

              {/* Full Step-by-Step Tutorial Card for Selected Hardware */}
              <div className="pr-card p-5 space-y-4">
                <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-2">
                  <div>
                    <h3 className="text-sm font-semibold text-white">
                      Step-by-Step Tutorial: {activeDevice.label}
                    </h3>
                    <p className="text-xs text-zinc-400 mt-0.5">
                      Required release download: <span className="font-mono text-zinc-200">{activeDevice.artifact}</span>
                    </p>
                  </div>
                  {activeDevice.terminalSnippet && (
                    <button
                      type="button"
                      onClick={() => void copyText('tutorial-cmd', activeDevice.terminalSnippet || '')}
                      className="pr-chip self-start"
                    >
                      {copiedKey === 'tutorial-cmd' ? (
                        <Check className="w-3.5 h-3.5 text-white" />
                      ) : (
                        <Copy className="w-3.5 h-3.5" />
                      )}
                      {copiedKey === 'tutorial-cmd' ? 'Copied Commands' : 'Copy Commands / Flags'}
                    </button>
                  )}
                </div>

                <ol className="space-y-2 text-xs text-zinc-200 list-decimal pl-5 leading-relaxed">
                  {activeDevice.tutorialSteps.map((step) => (
                    <li key={step}>{step}</li>
                  ))}
                </ol>

                {activeDevice.terminalSnippet && (
                  <pre className="pr-code text-xs overflow-x-auto">
                    {activeDevice.terminalSnippet}
                  </pre>
                )}
              </div>

              <div className="grid grid-cols-1 lg:grid-cols-2 gap-5">
                <div className="pr-card p-5 space-y-3">
                  <div className="flex items-center justify-between gap-2">
                    <h3 className="text-sm font-semibold text-white">
                      {activeDevice.label} — Setup Notes
                    </h3>
                    <button
                      type="button"
                      onClick={() => void copyText('platform-toml', devicePlatformToml)}
                      className="pr-chip"
                    >
                      {copiedKey === 'platform-toml' ? <Check className="w-3.5 h-3.5 text-white" /> : <Copy className="w-3.5 h-3.5" />}
                      {copiedKey === 'platform-toml' ? 'Copied' : 'Copy [platform]'}
                    </button>
                  </div>
                  <ul className="space-y-2 text-xs text-zinc-300 list-disc pl-4">
                    {activeDevice.notes.map((line) => (
                      <li key={line}>{line}</li>
                    ))}
                  </ul>
                  <pre className="pr-code text-xs overflow-x-auto">
                    {devicePlatformToml}
                  </pre>
                </div>

                <div className="pr-card p-5 space-y-3">
                  <div className="flex items-center justify-between gap-2">
                    <h3 className="text-sm font-semibold text-white">Generated DefaultEngine.ini Override</h3>
                    <button
                      type="button"
                      onClick={() => void copyText('engine-ini', deviceEngineIni)}
                      className="pr-chip"
                    >
                      {copiedKey === 'engine-ini' ? <Check className="w-3.5 h-3.5 text-white" /> : <Copy className="w-3.5 h-3.5" />}
                      {copiedKey === 'engine-ini' ? 'Copied INI' : 'Copy INI'}
                    </button>
                  </div>
                  <p className="text-xs text-zinc-400">
                    {activeDevice.requiresLanBridge
                      ? `Points ${activeDevice.label} directly at your host LAN bridge (${effectiveLanIp}:3551 HTTP & :3552 XMPP).`
                      : `Runs locally on 127.0.0.1 loopback for ${activeDevice.label}. Or run /platform inside Discord to update live.`}
                  </p>
                  <pre className="pr-code text-xs overflow-x-auto">
                    {deviceEngineIni}
                  </pre>
                </div>
              </div>

              {activeDevice.id === 'ps4_jailbroken' && (
                <div className="pr-card p-5 space-y-4">
                  <div>
                    <h3 className="text-sm font-semibold text-zinc-200">
                      PS4 fPKG (GoldHEN) — Build, Install, Launch
                    </h3>
                    <p className="text-xs text-zinc-400 mt-0.5">
                      PS4, PS4 Slim, and PS4 Pro use a PS4 Fake PKG (fPKG) instead of a PS5 loose folder. The console needs GoldHEN active.
                    </p>
                  </div>
                  <ol className="text-xs text-zinc-300 space-y-2 list-decimal pl-4">
                    <li>
                      Enable the GoldHEN FTP server on the PS4, or prepare a FAT32 / exFAT USB drive.
                    </li>
                    <li>
                      Put <span className="font-mono text-zinc-200">DefaultEngine.ini</span> in{' '}
                      <span className="font-mono text-zinc-200">Image0/FortniteGame/Config/</span> inside your unpacked PS4 build.
                    </li>
                    <li>
                      Build the fPKG with <span className="font-mono text-zinc-200">orbis-pub-gen</span> and Fake PKG Tools, or copy an unpacked GoldHEN build over FTP.
                    </li>
                    <li>
                      Install the fPKG on the PS4 and launch it while <span className="font-mono text-zinc-200">Play Offline Session</span> runs on the host (LAN Bridge on <span className="font-mono text-zinc-200">:3551</span> and <span className="font-mono text-zinc-200">:3552</span>).
                    </li>
                  </ol>
                </div>
              )}

              {activeDevice.id === 'switch_jailbroken' && (
                <div className="pr-card p-5 space-y-4">
                  <div>
                    <h3 className="text-sm font-semibold text-zinc-200">
                      Switch Homebrew (Atmosphere + LayeredFS)
                    </h3>
                    <p className="text-xs text-zinc-400 mt-0.5">
                      Homebrew works on unpatched Switch 1 consoles and on Switch Lite / Switch OLED with a modchip. Switch 2 has no public homebrew yet; this profile is ready for when one exists.
                    </p>
                  </div>
                  <ol className="text-xs text-zinc-300 space-y-2 list-decimal pl-4">
                    <li>
                      Copy your Switch Fortnite build to the SD card, for example under <span className="font-mono text-zinc-200">/switch/ProjectR/</span>.
                    </li>
                    <li>
                      Place <span className="font-mono text-zinc-200">DefaultEngine.ini</span> in <span className="font-mono text-zinc-200">FortniteGame/Config/</span> so the build points at your host LAN IP.
                    </li>
                    <li>
                      Boot Atmosphere with LayeredFS and launch the game while <span className="font-mono text-zinc-200">Play Offline Session</span> runs on the host.
                    </li>
                    <li>
                      Confirm the Switch can reach the host on <span className="font-mono text-zinc-200">:3551</span> (HTTP) and <span className="font-mono text-zinc-200">:3552</span> (XMPP).
                    </li>
                  </ol>
                </div>
              )}

              {activeDevice.id === 'ps5_jailbroken' && (
                <div className="pr-card p-5 space-y-4">
                  <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-2">
                    <div>
                      <h3 className="text-sm font-semibold text-zinc-200">
                        PS5 .pkg Error Fix — Run Unpacked via Itemzflow + etaHEN / kstuff
                      </h3>
                      <p className="text-xs text-zinc-400 mt-0.5">
                        Repacking native PS5 Fortnite builds into a retail <span className="font-mono text-zinc-200">.pkg</span> fails with <span className="font-mono text-red-300">CE-100028-1</span> / keystone / encryption errors. Skip <span className="font-mono text-zinc-200">.pkg</span> and launch the unpacked decrypted folder directly:
                      </p>
                    </div>
                  </div>
                  <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
                    <ol className="text-xs text-zinc-300 space-y-2 list-decimal pl-4">
                      <li>
                        Enable <span className="font-mono text-white">etaHEN</span> + <span className="font-mono text-white">kstuff</span> in PS5 <span className="font-mono text-zinc-200">etaHEN Toolbox</span> so decrypted <span className="font-mono text-zinc-200">eboot.bin</span> runs without a retail `.pkg`.
                      </li>
                      <li>
                        Copy the unpacked folder (<span className="font-mono text-zinc-200">eboot.bin, sce_sys/, FortniteGame/, Engine/</span>) over FTP (port <span className="font-mono text-zinc-200">1337/2121</span>) to <span className="font-mono text-zinc-200">/data/games/ProjectR/</span> or exFAT USB <span className="font-mono text-zinc-200">/mnt/usb0/ProjectR/</span>.
                      </li>
                      <li>
                        Place the generated <span className="font-mono text-zinc-200">DefaultEngine.ini</span> into <span className="font-mono text-zinc-200">FortniteGame/Saved/Config/PS5/</span> and <span className="font-mono text-zinc-200">FortniteGame/Config/</span>.
                      </li>
                      <li>
                        Open <span className="font-mono text-white">Itemzflow</span> &rarr; <span className="font-mono text-zinc-200">Scan / Add Path</span> &rarr; <span className="font-mono text-zinc-200">Change App Type: PS5 App</span> (or <span className="font-mono text-zinc-200">PS4 App</span> for older PS4-compat dumps) &rarr; <span className="font-mono text-zinc-200">Launch</span>.
                      </li>
                    </ol>
                    <div className="space-y-2">
                      <div className="flex items-center justify-between">
                        <span className="text-xs font-medium text-zinc-300">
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
                          className="pr-chip"
                        >
                          {copiedKey === 'ps5-param' ? (
                            <Check className="w-3.5 h-3.5 text-white" />
                          ) : (
                            <Copy className="w-3.5 h-3.5" />
                          )}
                          {copiedKey === 'ps5-param' ? 'Copied JSON' : 'Copy param.json'}
                        </button>
                      </div>
                      <pre className="pr-code text-[11px] overflow-x-auto">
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

              {activeDevice.id === 'ios_ch1_s3' && (
                <div className="pr-card p-5 space-y-4">
                  <div>
                    <h3 className="text-sm font-semibold text-zinc-200">
                      iOS Chapter 1 Season 3 (v3.5) — Patch, Redirect, Install
                    </h3>
                    <p className="text-xs text-zinc-400 mt-0.5">
                      The launcher Export writes <span className="font-mono text-zinc-200">ue4commandline.txt</span>,{' '}
                      <span className="font-mono text-zinc-200">manifest.plist</span>,{' '}
                      <span className="font-mono text-zinc-200">DefaultEngine.ini</span>, and{' '}
                      <span className="font-mono text-zinc-200">patch_ios_ipa.py</span> into{' '}
                      <span className="font-mono text-zinc-200">ProjectR_Data/Devices/ios_ch1_s3/</span>.
                    </p>
                  </div>
                  <ol className="text-xs text-zinc-300 space-y-2 list-decimal pl-4">
                    <li>
                      Verify the <span className="font-mono text-zinc-200">.ipa</span> binary is decrypted (FairPlay DRM removed). Encrypted App Store files crash at launch.
                    </li>
                    <li>
                      Patch <span className="font-mono text-zinc-200">Payload/FortniteClient.app/ue4commandline.txt</span>: append{' '}
                      <span className="font-mono text-zinc-200">-skippatchcheck -epicapp=Fortnite -epicenv=Prod -epicportal -nossl -NOSSLPINNING</span>, then re-sign and re-zip the Payload folder. Or run{' '}
                      <span className="font-mono text-zinc-200">python3 patch_ios_ipa.py Fortnite-3.5-decrypted.ipa ProjectR-3.5.ipa</span>.
                    </li>
                    <li>
                      Redirect Epic HTTPS/WebSocket traffic to your host ({effectiveLanIp}:3551 HTTP, :3552 XMPP) with an on-device HTTP proxy or DNS rule, and disable certificate checks by trusting your Root CA. v3.5 predates v14.00 pinning, so no dylib patch is needed.
                    </li>
                    <li>
                      Install and trust <span className="font-mono text-zinc-200">projectr-root-ca.crt</span> in Settings → General → VPN &amp; Device Management, then enable it in Settings → General → About → Certificate Trust Settings.
                    </li>
                    <li>
                      Host the signed <span className="font-mono text-zinc-200">.ipa</span> and Root CA in the portal <span className="font-mono text-zinc-200">ios-dist/</span> folder over HTTPS. Install via OTA manifest or sideload with Sideloadly / AltStore / SideStore / <span className="font-mono text-zinc-200">ideviceinstaller -i ProjectR-3.5.ipa</span>.
                    </li>
                  </ol>
                  <div className="flex flex-wrap gap-2">
                    {iosStatus?.ipaAvailable && (
                      <>
                        <a
                          href={iosStatus.otaInstallUrl}
                          className="pr-btn pr-btn-primary"
                        >
                          <Download className="w-3.5 h-3.5" />
                          Install on iOS (OTA)
                        </a>
                        <a
                          href={iosStatus.ipaUrl}
                          download
                          className="pr-btn pr-btn-ghost"
                        >
                          <Download className="w-3.5 h-3.5" />
                          ProjectR-3.5.ipa
                        </a>
                      </>
                    )}
                    {iosStatus?.rootCaAvailable && (
                      <a
                        href={iosStatus.rootCaUrl}
                        download
                        className="pr-btn pr-btn-ghost"
                      >
                        <ShieldCheck className="w-3.5 h-3.5" />
                        Root CA (.crt)
                      </a>
                    )}
                    <a
                      href={iosStatus?.patchScriptUrl || '/api/downloads/patch_ios_ipa.py'}
                      download
                      className="pr-btn pr-btn-ghost"
                    >
                      <Terminal className="w-3.5 h-3.5" />
                      patch_ios_ipa.py
                    </a>
                  </div>
                </div>
              )}

              {activeDevice.id === 'android' && (
                <div className="pr-card p-5 space-y-4">
                  <div>
                    <h3 className="text-sm font-semibold text-zinc-200">
                      Android (APK) — Patch, Re-sign, Install
                    </h3>
                    <p className="text-xs text-zinc-400 mt-0.5">
                      The launcher Export writes <span className="font-mono text-zinc-200">UE4CommandLine.txt</span>,{' '}
                      <span className="font-mono text-zinc-200">DefaultEngine.ini</span>,{' '}
                      <span className="font-mono text-zinc-200">GameUserSettings.ini</span>, and{' '}
                      <span className="font-mono text-zinc-200">patch_android_apk.py</span> into{' '}
                      <span className="font-mono text-zinc-200">ProjectR_Data/Devices/android/</span>.
                    </p>
                  </div>
                  <ol className="text-xs text-zinc-300 space-y-2 list-decimal pl-4">
                    <li>
                      Use a Fortnite Android <span className="font-mono text-zinc-200">.apk</span> for a supported version (for example{' '}
                      <span className="font-mono text-zinc-200">v5.41</span>, <span className="font-mono text-zinc-200">v7.40</span>,{' '}
                      <span className="font-mono text-zinc-200">v8.51</span>, <span className="font-mono text-zinc-200">v10.40</span>,{' '}
                      <span className="font-mono text-zinc-200">v12.61</span>, <span className="font-mono text-zinc-200">v14.60</span>, or{' '}
                      <span className="font-mono text-zinc-200">v17.50</span>).
                    </li>
                    <li>
                      Patch the APK: <span className="font-mono text-zinc-200">python3 patch_android_apk.py Fortnite-android.apk ProjectR-Fortnite.apk 5.41</span>.
                      The script writes <span className="font-mono text-zinc-200">assets/UE4CommandLine.txt</span> with the offline launch flags and removes old signatures.
                    </li>
                    <li>
                      Align and sign the output with your own key:{' '}
                      <span className="font-mono text-zinc-200">zipalign -f 4 ProjectR-Fortnite.apk aligned.apk</span>, then{' '}
                      <span className="font-mono text-zinc-200">apksigner sign --ks my-key.jks --out ProjectR-Fortnite-signed.apk aligned.apk</span>.
                    </li>
                    <li>
                      Uninstall any old Fortnite app (the signing key changes), install the signed APK, and keep the phone on the same Wi-Fi as this host or on a private Tailscale network.
                    </li>
                    <li>
                      Start Play Offline Session on the host so the LAN Bridge listens on{' '}
                      <span className="font-mono text-zinc-200">{effectiveLanIp}:3551</span> (HTTP) and{' '}
                      <span className="font-mono text-zinc-200">:3552</span> (XMPP), then open Fortnite.
                    </li>
                  </ol>
                  <div className="flex flex-wrap gap-2">
                    <a
                      href="/api/downloads/patch_android_apk.py"
                      download
                      className="pr-btn pr-btn-ghost"
                    >
                      <Terminal className="w-3.5 h-3.5" />
                      patch_android_apk.py
                    </a>
                  </div>
                </div>
              )}
            </section>
          ) : (
            <section className="pr-card overflow-hidden">
              <div className="px-5 py-4 border-b border-white/[0.06]">
                <h2 className="text-base font-semibold text-white">Project R Suite Architecture (OT1 – v44.10)</h2>
                <p className="text-xs text-zinc-400 mt-0.5">
                  Strict loopback bindings across Rust, C++20 MSVC, and .NET 10 components supporting Online Test Alpha builds (OT1) through Current Season (v44.10).
                </p>
              </div>
              <div className="overflow-x-auto">
                <table className="w-full text-left border-collapse">
                  <thead>
                    <tr className="pr-table-head border-b border-white/[0.06]">
                      <th className="py-2.5 px-5 font-medium">Module</th>
                      <th className="py-2.5 px-4 font-medium">Artifact</th>
                      <th className="py-2.5 px-4 font-medium">Loopback / Host</th>
                      <th className="py-2.5 px-5 font-medium">Capabilities</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-white/[0.06] text-xs">
                    {SUITE_MODULES.map((mod) => (
                      <tr key={mod.name} className="pr-row">
                        <td className="py-3 px-5 font-mono font-medium text-white whitespace-nowrap">{mod.name}</td>
                        <td className="py-3 px-4 font-mono text-zinc-200 whitespace-nowrap">{mod.output}</td>
                        <td className="py-3 px-4 font-mono tabular-nums text-zinc-300 whitespace-nowrap">{mod.endpoint}</td>
                        <td className="py-3 px-5 text-zinc-400">{mod.scope}</td>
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
