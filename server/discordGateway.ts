import fs from 'node:fs';
import {
  STW_MISSIONS,
  applyUnlockAllMax,
  buyVaultShopOffer,
  equipVaultItem,
  getVault,
  grantVaultItem,
  isPrivateLanIpv4,
  isSupportedBuildVersion,
  normalizeDeviceId,
  prettifyTemplateName,
  resolveVaultPath,
  revokeVaultItem,
  rotateVaultShop,
  updateVault,
  type EquippedLoadout,
} from './vaultStore.ts';
import {
  getCosmeticCacheStats,
  getCosmeticIndex,
  renderLockerCollage,
  type LockerCategoryFilter,
  type LockerSortMode,
  type LockerSource,
  type LockerTheme,
} from './lockerChecker.ts';

const DISCORD_GATEWAY_URL = 'wss://gateway.discord.gg/?v=10&encoding=json';
const DISCORD_API_BASE = 'https://discord.com/api/v10';

export interface BotGatewayStatus {
  enabled: boolean;
  connected: boolean;
  botTag: string | null;
  lastError: string | null;
  connectedAt: string | null;
  handledInteractions: number;
}

const gatewayStatus: BotGatewayStatus = {
  enabled: false,
  connected: false,
  botTag: null,
  lastError: null,
  connectedAt: null,
  handledInteractions: 0,
};

export function getBotGatewayStatus(): BotGatewayStatus {
  return { ...gatewayStatus };
}

// Keep this equal to the number of entries in DISCORD_SLASH_COMMANDS (server.ts).
const SLASH_COMMAND_COUNT = 20;
const COLOR_ERROR = 0xdc2626;

function portalOrigin(): string {
  const port = (process.env['PORT'] || '3000').trim() || '3000';
  return `http://127.0.0.1:${port}`;
}

function portalLinkComponents() {
  return [
    {
      type: 1,
      components: [{ type: 2, style: 5, label: 'Open Web Portal', url: portalOrigin() }],
    },
  ];
}

const EMBED_FOOTER = { text: `Project R • /help lists all ${SLASH_COMMAND_COUNT} commands` };

const LOADOUT_SLOT_ALIASES: Record<string, keyof EquippedLoadout> = {
  outfit: 'character',
  character: 'character',
  back_bling: 'backpack',
  backpack: 'backpack',
  pickaxe: 'pickaxe',
  glider: 'glider',
  emote: 'emote',
  wrap: 'wrap',
  shoes: 'shoes',
  kicks: 'shoes',
  vehicle: 'vehicle',
};

const LOADOUT_SLOT_LABELS: Record<keyof EquippedLoadout, string> = {
  character: 'Outfit',
  backpack: 'Back Bling',
  pickaxe: 'Pickaxe',
  glider: 'Glider',
  emote: 'Emote',
  wrap: 'Wrap',
  shoes: 'Kicks',
  vehicle: 'Vehicle',
};

const SEASON_MILESTONES: { version: string; label: string }[] = [
  { version: '44.10', label: 'v44.10 — Current Season (Fortnite Infinite S1 / Winterfest)' },
  { version: '31.40', label: 'v31.40 — Chapter 5 Season 4 (Absolute Doom)' },
  { version: '27.00', label: 'v27.00 — Fortnite OG' },
  { version: '17.50', label: 'v17.50 — Chapter 2 Season 7 (Invasion)' },
  { version: '12.61', label: 'v12.61 — Chapter 2 Season 2 (Golden Peely)' },
  { version: '8.51', label: 'v8.51 — Chapter 1 Season 8' },
  { version: '3.50', label: 'v3.50 — Chapter 1 Season 3 (iOS v3.5 target)' },
  { version: 'OT6.5', label: 'OT6.5 — Online Test 6.5 (Alpha)' },
  { version: 'OT1', label: 'OT1 — Online Test 1 (Earliest Alpha)' },
];

interface InteractionOption {
  name: string;
  value?: string | number | boolean;
}

function optStr(options: InteractionOption[], name: string): string | undefined {
  const found = options.find((o) => o.name === name);
  return typeof found?.value === 'string' ? found.value : undefined;
}

function optNum(options: InteractionOption[], name: string): number | undefined {
  const found = options.find((o) => o.name === name);
  return typeof found?.value === 'number' ? found.value : undefined;
}

function optBool(options: InteractionOption[], name: string): boolean | undefined {
  const found = options.find((o) => o.name === name);
  return typeof found?.value === 'boolean' ? found.value : undefined;
}

function formatBuildLabel(version: string): string {
  const clean = version.trim();
  return /^ot/i.test(clean) ? clean.toUpperCase() : `v${clean}`;
}

function formatLockerCountLabel(v: ReturnType<typeof getVault>): string {
  if (v.progressionMode === 'unlock_all') {
    const cache = getCosmeticCacheStats();
    if (cache.releasedCount > 100) {
      return `${cache.releasedCount.toLocaleString()} Released Cosmetics (${cache.unreleasedExcluded.toLocaleString()} unreleased excluded)`;
    }
    return 'All Released OT1–v44.10 Cosmetics (syncing index…)';
  }
  return `${v.grantedItems.length.toLocaleString()} Locker Items`;
}

async function syncBackendEquip(slot: string, templateId: string): Promise<boolean> {
  const base = (
    process.env['PROJECTR_BACKEND_URL'] ||
    `http://127.0.0.1:${process.env['PROJECTR_HTTP_PORT'] || '3551'}`
  ).replace(/\/+$/, '');
  try {
    const adminToken = (process.env['PROJECTR_ADMIN_TOKEN'] || process.env['PROJECTR_ADMIN_API_KEY'] || '').trim();
    const headers: Record<string, string> = { 'Content-Type': 'application/json' };
    if (adminToken) headers['Authorization'] = `Bearer ${adminToken}`;
    const resp = await fetch(`${base}/api/projectr/equip`, {
      method: 'POST',
      headers,
      body: JSON.stringify({ slot, templateId }),
      signal: AbortSignal.timeout(2500),
    });
    return resp.ok;
  } catch {
    return false;
  }
}

async function runCommandAgainstVault(
  commandName: string,
  options: InteractionOption[],
  invoker: string,
): Promise<{ title: string; description: string; color: number }> {
  const COLOR_GOLD = 0xf59e0b;
  const COLOR_GREEN = 0x16a34a;
  const COLOR_RED = 0xdc2626;
  const actor = `Discord (@${invoker})`;

  switch (commandName) {
    case 'status': {
      const v = getVault();
      return {
        title: `Project R Cloud & Vault — ${formatBuildLabel(v.buildVersion)}`,
        description: [
          `**Mode:** \`${v.progressionMode}\` (${formatLockerCountLabel(v)})`,
          `**V-Bucks:** \`${v.vbucks.toLocaleString()}\` | **BP Level:** \`${v.battlePassLevel.toLocaleString()}\` (\`${v.xp.toLocaleString()} XP\`)`,
          `**Refunds:** \`${v.returnTickets}/3\` | **STW:** \`PL ${v.stwPowerLevel}\``,
          `**Target Device:** \`${v.targetDevice}\` (LAN Host: \`${v.lanHostIp}\`)`,
          `**Playlist / Bots:** \`${v.playlistId}\` (\`${v.botCount}\` Bot Fill)`,
          `**Game Launch Required:** \`No\` — edits sync live to Portal & Game Vault`,
        ].join('\n'),
        color: COLOR_GREEN,
      };
    }

    case 'stats': {
      const v = getVault();
      const setWins = optNum(options, 'wins');
      const setElims = optNum(options, 'eliminations');
      const setLevel = optNum(options, 'level');
      if (setWins !== undefined || setElims !== undefined || setLevel !== undefined) {
        const updated = updateVault((draft) => {
          if (setWins !== undefined) draft.stats.wins = Math.max(0, Math.min(100000, Math.trunc(setWins)));
          if (setElims !== undefined) draft.stats.eliminations = Math.max(0, Math.min(1000000, Math.trunc(setElims)));
          if (setLevel !== undefined) {
            draft.battlePassLevel = Math.max(1, Math.min(1000, Math.trunc(setLevel)));
            draft.xp = draft.battlePassLevel * 80000;
          }
        }, actor);
        return {
          title: `Updated Locker & Career Stats — ${updated.displayName}`,
          description: [
            `**Battle Pass Level:** \`${updated.battlePassLevel.toLocaleString()}\` (\`${updated.xp.toLocaleString()} XP\`)`,
            `**Wins:** \`${updated.stats.wins.toLocaleString()}\` | **Eliminations:** \`${updated.stats.eliminations.toLocaleString()}\` | **Matches:** \`${updated.stats.matchesPlayed.toLocaleString()}\``,
            `**V-Bucks:** \`${updated.vbucks.toLocaleString()}\` | **Refund Tickets:** \`${updated.returnTickets}/3\``,
            `**Locker:** ${formatLockerCountLabel(updated)} | **STW Power Level:** \`PL ${updated.stwPowerLevel}\``,
          ].join('\n'),
          color: COLOR_GREEN,
        };
      }
      return {
        title: `Locker & Career Stats — ${v.displayName}`,
        description: [
          `**Active Season:** \`${formatBuildLabel(v.buildVersion)}\` | **Locker Mode:** \`${v.progressionMode}\``,
          `**Locker:** ${formatLockerCountLabel(v)}`,
          `**V-Bucks:** \`${v.vbucks.toLocaleString()}\` | **Refunds:** \`${v.returnTickets}/3\` | **BP Level:** \`${v.battlePassLevel.toLocaleString()}\` (\`${v.xp.toLocaleString()} XP\`)`,
          `**Wins:** \`${v.stats.wins.toLocaleString()}\` | **Eliminations:** \`${v.stats.eliminations.toLocaleString()}\` | **Matches:** \`${v.stats.matchesPlayed.toLocaleString()}\``,
          `**Solid Gold Peely:** \`${v.solidGoldPeelyPercent}%\` | **Scratched 8-Ball:** \`${v.scratched8BallPercent}%\``,
          `**Equipped Outfit:** \`${v.equipped.character}\``,
          `**STW Power Level:** \`PL ${v.stwPowerLevel}\` (Twine Peaks: \`${v.stwTwinePeaksUnlocked ? 'Unlocked' : 'Locked'}\`)`,
        ].join('\n'),
        color: COLOR_GOLD,
      };
    }

    case 'season': {
      const version = (optStr(options, 'version') || '44.10').trim().replace(/^v/i, '');
      if (!isSupportedBuildVersion(version)) {
        return {
          title: 'Unsupported Build Version',
          description: `Version \`${version}\` is outside supported range \`OT1 – 44.10\`.`,
          color: COLOR_RED,
        };
      }
      const updated = updateVault((v) => {
        v.buildVersion = version;
      }, actor);
      return {
        title: `Switched Active Season to ${formatBuildLabel(updated.buildVersion)}`,
        description: 'Updated without needing the game launched. View live in the **Locker & Stats** web dashboard.',
        color: COLOR_GREEN,
      };
    }

    case 'launcher': {
      const action = optStr(options, 'action') || 'status';
      if (action === 'status') {
        const v = getVault();
        return {
          title: 'ProjectR-Launcher Queue Status',
          description: [
            `**Version:** \`${formatBuildLabel(v.buildVersion)}\``,
            `**Target Device:** \`${v.targetDevice}\``,
            `**Playlist:** \`${v.playlistId}\` | **Bot Fill:** \`${v.botCount}\``,
            `**Queued Action:** \`${v.launcherPendingAction || 'none'}\``,
          ].join('\n'),
          color: COLOR_GOLD,
        };
      }
      const playlist = optStr(options, 'playlist');
      const bots = optNum(options, 'bots');
      const ver = optStr(options, 'version')?.trim().replace(/^v/i, '');
      if (ver && !isSupportedBuildVersion(ver)) {
        return {
          title: 'Unsupported Build Version',
          description: `Version \`${ver}\` is outside supported range \`OT1 – 44.10\`.`,
          color: COLOR_RED,
        };
      }
      const updated = updateVault((v) => {
        v.launcherPendingAction = action;
        if (playlist) v.playlistId = playlist;
        if (bots !== undefined) v.botCount = Math.max(0, Math.min(99, Math.trunc(bots)));
        if (ver) v.buildVersion = ver;
        if (action === 'launch') v.sessionActive = true;
        if (action === 'stop') v.sessionActive = false;
      }, actor);
      return {
        title: `Launcher Preset Updated: ${action}`,
        description: `Queued \`${action}\` (Season \`${formatBuildLabel(updated.buildVersion)}\`, Playlist \`${updated.playlistId}\`, Bot Fill \`${updated.botCount}\`). Saved cleanly even with game closed.\nUse \`/play\` for a one-step session launch.`,
        color: COLOR_GREEN,
      };
    }

    case 'locker': {
      const modeRaw = optStr(options, 'mode') === 'progression' ? 'progression' : 'unlock_all';
      const updated = updateVault((v) => {
        if (modeRaw === 'unlock_all') {
          applyUnlockAllMax(v);
        } else {
          v.progressionMode = 'progression';
        }
      }, actor);
      return {
        title: `Locker Mode Updated: ${updated.progressionMode}`,
        description:
          modeRaw === 'unlock_all'
            ? `**Maxed Everything (OT1–v44.10, Unreleased Excluded):**\n• **Locker:** ${formatLockerCountLabel(updated)}\n• **V-Bucks:** \`1,000,000\` | **BP Level:** \`1,000\` (\`80M XP\`)\n• **STW:** \`PL 145\` (Twine Peaks + 144s) | **Refunds:** \`3/3\`\n• **Golden Peely & 8-Ball:** \`100%\``
            : `Progression mode saved without launching Fortnite (**${updated.grantedItems.length}** tracked items).`,
        color: COLOR_GREEN,
      };
    }

    case 'grant': {
      const tid = (optStr(options, 'template_id') || '').trim();
      if (!tid || tid.length > 160) {
        return {
          title: 'Invalid Template ID',
          description: 'Provide a valid ID such as `AthenaCharacter:CID_028_Athena_Commando_F_RenegadeRaider`.',
          color: COLOR_RED,
        };
      }
      const { vault, item } = grantVaultItem(tid, actor);
      return {
        title: `Granted Cosmetic: ${item.name}`,
        description: `Added \`${item.templateId}\` (**${item.category}**) to your Locker (**${vault.grantedItems.length}** items total). Saved immediately without needing the game open.`,
        color: COLOR_GREEN,
      };
    }

    case 'vbucks': {
      const rawAmount = optNum(options, 'amount') ?? 13500;
      const amount = Math.max(0, Math.min(1000000, Math.trunc(rawAmount)));
      const updated = updateVault((v) => {
        v.vbucks = amount;
      }, actor);
      return {
        title: 'V-Bucks Balance Updated',
        description: `Balance set to **${updated.vbucks.toLocaleString()} V-Bucks** without launching the game.`,
        color: COLOR_GREEN,
      };
    }

    case 'peely': {
      const skin = optStr(options, 'skin') === '8ball' ? '8ball' : 'peely';
      const pct = Math.max(0, Math.min(100, Math.trunc(optNum(options, 'percent') ?? 100)));
      const updated = updateVault((v) => {
        if (skin === '8ball') {
          v.scratched8BallPercent = pct;
        } else {
          v.solidGoldPeelyPercent = pct;
        }
      }, actor);
      const label = skin === '8ball' ? 'Scratched 8-Ball' : 'Solid Gold Peely';
      const levelNote = skin === 'peely' ? ` (Level \`${Math.trunc((pct * 350) / 100)}/350\`)` : '';
      return {
        title: `${label} Updated`,
        description: `Set **${label}** to **${pct}%**${levelNote}. Current V-Bucks: \`${updated.vbucks.toLocaleString()}\`.`,
        color: COLOR_GREEN,
      };
    }

    case 'shop': {
      const rotate = optBool(options, 'rotate') ?? false;
      const v = rotate ? rotateVaultShop(actor) : getVault();
      const lines = v.shopOffers.map(
        (o) => `• **${o.title}** (${o.section}) — \`${o.priceVbucks} V-Bucks\``,
      );
      return {
        title: rotate ? 'ProjectR-ShopAI Rotated' : 'ProjectR-ShopAI Daily Item Shop (8 PM)',
        description: `${lines.join('\n')}\n\n**Your balance:** \`${v.vbucks.toLocaleString()} V-Bucks\`\nBuy with \`/buy item:<title>\` • Rotate with \`/shop rotate:True\` • Full shop with PNG tiles and custom shops in the web **Shop** tab.`,
        color: COLOR_GOLD,
      };
    }

    case 'stw': {
      const v = getVault();
      const lines = STW_MISSIONS.map(
        (m) => `• **${m.zone}**: ${m.missionName} (\`+${m.vbucksReward} V-Bucks\`)`,
      );
      return {
        title: `Save the World — Power Level ${v.stwPowerLevel}`,
        description: `Twine Peaks & 144 Schematics Unlocked:\n\n${lines.join('\n')}\n\nStart Twine Peaks with \`/play playlist:Save the World (Twine Peaks)\`.`,
        color: COLOR_GOLD,
      };
    }

    case 'shield': {
      const v = getVault();
      return {
        title: 'ProjectR-Shield Isolation Status',
        description: [
          '**Loopback Isolation:** `true` (Admin API locked to `127.0.0.1:3553`)',
          `**Active Device:** \`${v.targetDevice}\` (LAN Host: \`${v.lanHostIp}\`)`,
          '**Anti-Cheat:** None (removed from Project R)',
          '**Cloud Locker Sync:** Active without launching Fortnite client',
        ].join('\n'),
        color: COLOR_GREEN,
      };
    }

    case 'platform': {
      const rawDev = optStr(options, 'device') || 'windows_desktop';
      const device = normalizeDeviceId(rawDev);
      if (!device) {
        return {
          title: 'Unsupported Platform',
          description: `Unknown target device \`${rawDev}\`.`,
          color: COLOR_RED,
        };
      }
      const hostIp = (optStr(options, 'host_ip') || '').trim();
      if (hostIp && !isPrivateLanIpv4(hostIp)) {
        return {
          title: 'Invalid LAN Host IP',
          description: 'Use a private IPv4 LAN address (`192.168.x.x`, `10.x.x.x`, `172.16–31.x.x`, or `127.0.0.1`).',
          color: COLOR_RED,
        };
      }
      const updated = updateVault((v) => {
        v.targetDevice = device;
        if (hostIp) v.lanHostIp = hostIp;
      }, actor);
      const effectiveIp = updated.lanHostIp || '127.0.0.1';
      const consoleNote =
        device === 'ps5_jailbroken'
          ? '\n**PS5 (PS5 / Slim / Pro):** Launch the unpacked decrypted folder via **Itemzflow + etaHEN/kstuff** (no `.pkg`).'
          : device === 'ps4_jailbroken'
            ? '\n**PS4 (PS4 / Slim / Pro):** Build a PS4 Fake PKG with `orbis-pub-gen` (put `DefaultEngine.ini` in `Image0/FortniteGame/Config/` first), install it with **GoldHEN**, and connect over the LAN Bridge.'
            : device === 'switch_jailbroken'
              ? '\n**Nintendo Switch:** Switch 1 / Lite / OLED with Atmosphere homebrew only. Switch 2 has no public homebrew yet.'
              : '';
      const iosNote =
        device === 'ios_ch1_s3'
          ? '\n**iOS (Chapter 1 Season 3, v3.5):** Patch `ue4commandline.txt` (`-skippatchcheck ...`) in a decrypted `.ipa`, point the iPhone HTTP Proxy at this host, trust `projectr-root-ca.crt`, then install from `/api/ios/manifest.plist` or sideload with Sideloadly / AltStore.'
          : '';
      const androidNote =
        device === 'android'
          ? '\n**Android (APK):** Patch a Fortnite Android APK with `patch_android_apk.py` (adds `assets/UE4CommandLine.txt`), re-sign it with `zipalign` + `apksigner`, install it, and keep the phone on the same Wi-Fi or a private Tailscale network.'
          : '';
      return {
        title: `Target Hardware Updated: ${updated.targetDevice}`,
        description: [
          `**Bridge Host:** \`${effectiveIp}:3551\` / \`ws://${effectiveIp}:3552\``,
          consoleNote,
          iosNote,
          androidNote,
          '```ini',
          '[OnlineSubsystemMcp]',
          `McpUrl="http://${effectiveIp}:3551"`,
          `XmppServerUrl="ws://${effectiveIp}:3552"`,
          '```',
        ]
          .filter(Boolean)
          .join('\n'),
        color: COLOR_GREEN,
      };
    }

    case 'help': {
      const v = getVault();
      return {
        title: 'Project R Bot — Command Guide',
        description: [
          '**Start here**',
          '• `/status` — bot, vault, season, and playlist at a glance',
          '• `/play playlist:… bots:…` — set a preset and queue a game session in one step',
          '',
          '**Locker & Loadout**',
          '• `/stats [wins] [eliminations] [level]` — view or edit career stats',
          '• `/vbucks amount:<n>` — set V-Bucks (0 – 1,000,000)',
          '• `/locker mode:<unlock_all|progression>` — switch locker mode (no options = generate a locker image)',
          '• `/search query:<name>` — find template IDs for cosmetics',
          '• `/grant template_id:<id>` — add a cosmetic to your locker',
          '• `/revoke template_id:<id>` — remove a granted cosmetic',
          '• `/loadout [slot] [template_id]` — view or change your equipped items',
          '• `/peely skin:<peely|8ball> percent:<0–100>` — set progressive skin level',
          '',
          '**Launcher & Hardware**',
          '• `/launcher action:<status|prepare|launch|stop>` — control the launcher queue',
          '• `/platform device:<id> [host_ip]` — switch target hardware and get `DefaultEngine.ini`',
          '• `/season version:<ver>` and `/seasons` — switch or list build versions',
          '',
          '**Shop & Save the World**',
          '• `/shop [rotate]` — view or rotate the Item Shop (changes daily at 8 PM)',
          '• `/buy item:<title or offer ID>` — buy a shop offer with offline V-Bucks',
          '• `/stw` — list Save the World missions',
          '',
          '**Diagnostics**',
          '• `/shield` — loopback isolation status',
          '• `/ping` — bot gateway, vault speed, and portal address',
          '',
          `\`${SLASH_COMMAND_COUNT}\` commands • Active season \`${formatBuildLabel(v.buildVersion)}\` • Errors are visible only to you.`,
        ].join('\n'),
        color: COLOR_GOLD,
      };
    }

    case 'play': {
      const playlist = optStr(options, 'playlist');
      const bots = optNum(options, 'bots');
      const verRaw = optStr(options, 'version')?.trim().replace(/^v/i, '');
      if (verRaw && !isSupportedBuildVersion(verRaw)) {
        return {
          title: 'Unsupported Build Version',
          description: `Version \`${verRaw}\` is outside supported range \`OT1 – 44.10\`.`,
          color: COLOR_RED,
        };
      }
      if (bots !== undefined && (bots < 0 || bots > 99)) {
        return {
          title: 'Invalid Bot Count',
          description: 'Bot fill must be between `0` and `99`.',
          color: COLOR_RED,
        };
      }
      const updated = updateVault((v) => {
        v.launcherPendingAction = 'launch';
        v.sessionActive = true;
        if (playlist) v.playlistId = playlist;
        if (bots !== undefined) v.botCount = Math.max(0, Math.min(99, Math.trunc(bots)));
        if (verRaw) v.buildVersion = verRaw;
      }, actor);
      return {
        title: 'Session Queued to Launch',
        description: [
          `**Season:** \`${formatBuildLabel(updated.buildVersion)}\` | **Playlist:** \`${updated.playlistId}\` | **Bot Fill:** \`${updated.botCount}\``,
          `**Target Device:** \`${updated.targetDevice}\` | **LAN Host:** \`${updated.lanHostIp}\``,
          'Open **ProjectR-Launcher** on the same machine to run the queued session.',
          'Change device with `/platform`, or stop with `/launcher action:stop`.',
        ].join('\n'),
        color: COLOR_GREEN,
      };
    }

    case 'seasons': {
      const v = getVault();
      const current = v.buildVersion.trim().toLowerCase();
      const lines = SEASON_MILESTONES.map((s) => {
        const active = s.version.toLowerCase() === current || s.version.replace(/^v/i, '').toLowerCase() === current;
        return active ? `**▶ ${s.label} — current**` : `• ${s.label}`;
      });
      return {
        title: 'Supported Seasons — OT1 through v44.10',
        description: [`**Active Season:** \`${formatBuildLabel(v.buildVersion)}\``, '', ...lines, '', 'Switch with `/season version:<version>`.'].join('\n'),
        color: COLOR_GOLD,
      };
    }

    case 'ping': {
      const started = Date.now();
      const v = getVault();
      const elapsed = Math.max(0, Date.now() - started);
      const connectedAtMs = gatewayStatus.connectedAt ? new Date(gatewayStatus.connectedAt).getTime() : 0;
      const uptimeMin = connectedAtMs > 0 ? Math.max(0, Math.round((Date.now() - connectedAtMs) / 60000)) : 0;
      return {
        title: 'Pong — Project R Bot Health',
        description: [
          `**Vault Read:** \`${elapsed} ms\` | **Season:** \`${formatBuildLabel(v.buildVersion)}\``,
          `**Bot Gateway:** \`${gatewayStatus.connected ? 'Online' : 'Standby'}\`${gatewayStatus.botTag ? ` (@${gatewayStatus.botTag})` : ''}`,
          `**Connected For:** \`${uptimeMin} min\` | **Commands Handled:** \`${gatewayStatus.handledInteractions}\``,
          `**Web Portal:** \`${portalOrigin()}\` (loopback only)`,
        ].join('\n'),
        color: COLOR_GREEN,
      };
    }

    case 'loadout': {
      const rawSlot = (optStr(options, 'slot') || '').trim().toLowerCase();
      const tid = (optStr(options, 'template_id') || '').trim();
      const slot = rawSlot ? LOADOUT_SLOT_ALIASES[rawSlot] : undefined;
      if (rawSlot && !slot) {
        return {
          title: 'Unknown Loadout Slot',
          description: 'Use one of: outfit, back_bling, pickaxe, glider, emote, wrap, shoes, kicks, vehicle.',
          color: COLOR_RED,
        };
      }
      if (tid && tid.length > 160) {
        return {
          title: 'Invalid Template ID',
          description: 'Template IDs are 1 - 160 characters long. Find IDs with `/search`.',
          color: COLOR_RED,
        };
      }
      const labelFor = (templateId: string, vault: ReturnType<typeof getVault>) =>
        vault.grantedItems.find((item) => item.templateId.toLowerCase() === templateId.toLowerCase())?.name ||
        prettifyTemplateName(templateId);
      let vault = getVault();
      if (slot && tid) {
        vault = equipVaultItem(slot, tid, actor);
        await syncBackendEquip(slot, tid);
        return {
          title: `Equipped ${LOADOUT_SLOT_LABELS[slot]}: ${labelFor(tid, vault)}`,
          description: [
            `**Slot:** ${LOADOUT_SLOT_LABELS[slot]}`,
            `**Template ID:** \`${tid}\``,
            `**Locker Mode:** \`${vault.progressionMode}\``,
            'View the full loadout with `/loadout`, or find more items with `/search`.',
          ].join('\n'),
          color: COLOR_GREEN,
        };
      }
      const slots = slot
        ? [slot]
        : (Object.keys(LOADOUT_SLOT_LABELS) as Array<keyof EquippedLoadout>);
      const lines = slots.map((key) => {
        const templateId = vault.equipped[key];
        return templateId
          ? `• **${LOADOUT_SLOT_LABELS[key]}:** ${labelFor(templateId, vault)} (\`${templateId}\`)`
          : `• **${LOADOUT_SLOT_LABELS[key]}:** \`empty\``;
      });
      return {
        title: slot ? `Equipped ${LOADOUT_SLOT_LABELS[slot]}` : `Equipped Loadout — ${vault.displayName}`,
        description: [
          ...lines,
          '',
          'Change a slot with `/loadout slot:<outfit|back_bling|pickaxe|glider|emote|wrap|shoes|vehicle> template_id:<id>`.',
          'Find template IDs with `/search`.',
        ].join('\n'),
        color: COLOR_GOLD,
      };
    }

    case 'search': {
      const query = (optStr(options, 'query') || '').trim();
      if (query.length < 2) {
        return {
          title: 'Search Query Too Short',
          description: 'Type at least 2 characters to search cosmetics.',
          color: COLOR_RED,
        };
      }
      const rawCat = (optStr(options, 'category') || 'all').toLowerCase();
      const categoryMap: Record<string, string> = {
        outfits: 'Outfits',
        back_blings: 'Back Blings',
        pickaxes: 'Pickaxes',
        gliders: 'Gliders',
        emotes: 'Emotes',
        wraps: 'Wraps',
        kicks: 'Kicks',
        vehicles: 'Vehicles',
        jam_tracks: 'Jam Tracks',
        extras: 'Extras',
        exclusives: 'Exclusives',
      };
      const wantedCat = rawCat === 'all' || rawCat === 'exclusives' ? null : categoryMap[rawCat];
      if (rawCat !== 'all' && rawCat !== 'exclusives' && !wantedCat) {
        return {
          title: 'Unknown Category',
          description: 'Use a category from the `/search` choices, or leave it out for all items.',
          color: COLOR_RED,
        };
      }
      const limit = Math.max(1, Math.min(15, Math.trunc(optNum(options, 'limit') ?? 8)));
      let index: Awaited<ReturnType<typeof getCosmeticIndex>> | null = null;
      try {
        index = await getCosmeticIndex();
      } catch {
        index = null;
      }
      const all = index ? Object.values(index.itemsById) : [];
      if (all.length === 0) {
        return {
          title: 'Cosmetic Index Not Ready',
          description: 'The cosmetic index is empty. Run `/locker` once or open the portal to sync it, then try `/search` again.',
          color: COLOR_RED,
        };
      }
      const q = query.toLowerCase();
      const matches = all
        .filter((item) => {
          if (wantedCat && item.category !== wantedCat) return false;
          if (rawCat === 'exclusives' && !item.exclusive) return false;
          return (
            item.name.toLowerCase().includes(q) ||
            item.id.toLowerCase().includes(q) ||
            (item.templateId || '').toLowerCase().includes(q)
          );
        })
        .sort((a, b) => {
          const aStarts = a.name.toLowerCase().startsWith(q) ? 0 : 1;
          const bStarts = b.name.toLowerCase().startsWith(q) ? 0 : 1;
          if (aStarts !== bStarts) return aStarts - bStarts;
          const aRel = a.isReleased === false ? 1 : 0;
          const bRel = b.isReleased === false ? 1 : 0;
          if (aRel !== bRel) return aRel - bRel;
          return a.name.localeCompare(b.name);
        });
      if (matches.length === 0) {
        return {
          title: 'No Cosmetics Found',
          description: `No item matches \`${query}\`${wantedCat ? ` in **${wantedCat}**` : ''}. Try a shorter name, or remove the category filter.`,
          color: COLOR_GOLD,
        };
      }
      const shown = matches.slice(0, limit);
      const lines = shown.map(
        (m) =>
          `• **${m.name}** — ${m.category} • ${m.rarity}${m.seasonNum > 0 ? ` • S${m.seasonNum}` : ''}${m.isReleased === false ? ' • *unreleased*' : ''}\n  \`${m.templateId}\``,
      );
      return {
        title: `Cosmetic Search: "${query}" (${matches.length} match${matches.length === 1 ? '' : 'es'})`,
        description: [
          ...lines,
          '',
          `Showing \`${shown.length}\` of \`${matches.length}\`. Grant with \`/grant template_id:<id>\` or equip with \`/loadout slot:<slot> template_id:<id>\`.`,
        ].join('\n'),
        color: COLOR_GOLD,
      };
    }

    case 'revoke': {
      const tid = (optStr(options, 'template_id') || '').trim();
      if (!tid || tid.length > 160) {
        return {
          title: 'Invalid Template ID',
          description: 'Provide a template ID to remove from your granted items. Find IDs with `/search`.',
          color: COLOR_RED,
        };
      }
      const before = getVault();
      const existing = before.grantedItems.find((item) => item.templateId.toLowerCase() === tid.toLowerCase());
      if (!existing) {
        return {
          title: 'Item Not Found in Locker',
          description: `\`${tid}\` is not in your granted items. Use \`/stats\` or the portal to view your locker.`,
          color: COLOR_RED,
        };
      }
      const updated = revokeVaultItem(tid, actor);
      return {
        title: `Removed: ${existing.name}`,
        description: `Removed \`${existing.templateId}\` from your locker (**${updated.grantedItems.length}** tracked items remain). In \`unlock_all\` mode, all released items stay unlocked.`,
        color: COLOR_GREEN,
      };
    }

    case 'buy': {
      const raw = (optStr(options, 'item') || '').trim();
      if (!raw) {
        return {
          title: 'Missing Item',
          description: 'Provide an item title or offer ID from `/shop`, for example `/buy item:Star Wand`.',
          color: COLOR_RED,
        };
      }
      const current = getVault();
      const needle = raw.toLowerCase();
      const offer =
        current.shopOffers.find((o) => o.offerId.toLowerCase() === needle) ??
        current.shopOffers.find((o) => o.title.toLowerCase() === needle) ??
        current.shopOffers.find((o) => o.title.toLowerCase().includes(needle) || o.offerId.toLowerCase().includes(needle));
      if (!offer) {
        const list = current.shopOffers
          .map((o) => `• **${o.title}** — \`${o.priceVbucks.toLocaleString()} V-Bucks\` (\`${o.offerId}\`)`)
          .join('\n');
        return {
          title: 'Item Not in Current Shop',
          description: `No shop offer matches \`${raw}\`.\n\n**Current rotation:**\n${list}\n\nRotate with \`/shop rotate:True\`.`,
          color: COLOR_RED,
        };
      }
      const alreadyOwned = current.grantedItems.some((item) => item.templateId.toLowerCase() === offer.templateId.toLowerCase());
      const result = buyVaultShopOffer(offer.offerId, actor);
      if (!result.ok) {
        return {
          title: 'Purchase Failed',
          description: `${result.error || 'Purchase failed.'}\n**Your balance:** \`${result.vault.vbucks.toLocaleString()} V-Bucks\` | **Price:** \`${offer.priceVbucks.toLocaleString()} V-Bucks\`.`,
          color: COLOR_RED,
        };
      }
      return {
        title: `Purchased ${result.boughtTitle || offer.title}`,
        description: [
          `**Price:** \`-${offer.priceVbucks.toLocaleString()} V-Bucks\` | **New Balance:** \`${result.vault.vbucks.toLocaleString()} V-Bucks\``,
          `**Item:** \`${offer.templateId}\` (${offer.category} • ${offer.rarity})`,
          alreadyOwned ? 'This item was already in your locker (one entry kept).' : 'Added to your offline locker.',
          'Rotate with `/shop rotate:True`, or view it in the web **Locker & Stats** tab.',
        ].join('\n'),
        color: COLOR_GREEN,
      };
    }

    default:
      return {
        title: 'Unknown Command',
        description: `Unrecognized slash command \`/${commandName}\`.`,
        color: COLOR_RED,
      };
  }
}

export function startDiscordBotGateway(token: string) {
  const trimmed = token.trim();
  if (!trimmed) return;
  gatewayStatus.enabled = true;

  const WsCtor = globalThis.WebSocket;
  if (typeof WsCtor !== 'function') {
    gatewayStatus.lastError = 'Node global WebSocket unavailable.';
    return;
  }

  let heartbeatTimer: ReturnType<typeof setInterval> | null = null;
  let lastSeq: number | null = null;
  let stopped = false;

  const connect = () => {
    if (stopped) return;
    const ws = new WsCtor(DISCORD_GATEWAY_URL);

    const cleanupTimers = () => {
      if (heartbeatTimer) {
        clearInterval(heartbeatTimer);
        heartbeatTimer = null;
      }
    };

    ws.addEventListener('message', (event) => {
      let payload: Record<string, unknown>;
      try {
        payload = JSON.parse(String(event.data)) as Record<string, unknown>;
      } catch {
        return;
      }

      if (typeof payload['s'] === 'number') {
        lastSeq = payload['s'];
      }

      const op = payload['op'];
      if (op === 10) {
        const d = (payload['d'] || {}) as { heartbeat_interval?: number };
        const intervalMs = Math.max(5000, d.heartbeat_interval || 41250);
        cleanupTimers();
        heartbeatTimer = setInterval(() => {
          if (ws.readyState === WsCtor.OPEN) {
            ws.send(JSON.stringify({ op: 1, d: lastSeq }));
          }
        }, intervalMs);

        ws.send(
          JSON.stringify({
            op: 2,
            d: {
              token: trimmed,
              intents: 0,
              properties: {
                os: 'linux',
                browser: 'projectr-portal-bot',
                device: 'projectr-portal-bot',
              },
              presence: {
                status: 'online',
                afk: false,
                activities: [
                  {
                    name: `Project R Vault (${formatBuildLabel(getVault().buildVersion)})`,
                    type: 0,
                  },
                ],
              },
            },
          }),
        );
      } else if (op === 1) {
        if (ws.readyState === WsCtor.OPEN) {
          ws.send(JSON.stringify({ op: 1, d: lastSeq }));
        }
      } else if (op === 7 || op === 9) {
        ws.close();
      } else if (op === 0) {
        const eventType = payload['t'];
        const data = (payload['d'] || {}) as Record<string, unknown>;
        if (eventType === 'READY') {
          const userObj = (data['user'] || {}) as { username?: string };
          gatewayStatus.connected = true;
          gatewayStatus.lastError = null;
          gatewayStatus.connectedAt = new Date().toISOString();
          gatewayStatus.botTag = userObj.username || 'ProjectR-Bot';
          console.log(`Discord Gateway connected online as ${gatewayStatus.botTag}.`);
        } else if (eventType === 'INTERACTION_CREATE' && data['type'] === 2) {
          const interactionId = String(data['id'] || '');
          const interactionToken = String(data['token'] || '');
          const applicationId = String(data['application_id'] || '');
          const cmdData = (data['data'] || {}) as {
            name?: string;
            options?: InteractionOption[];
          };
          const options = Array.isArray(cmdData.options) ? cmdData.options : [];
          const memberUser = ((data['member'] as Record<string, unknown> | undefined)?.['user'] ||
            data['user'] ||
            {}) as { username?: string };
          const invoker = memberUser.username || 'DiscordUser';

          const isLockerImageCmd =
            cmdData.name === 'locker' &&
            !optStr(options, 'mode');

          if (isLockerImageCmd) {
            gatewayStatus.handledInteractions += 1;
            void (async () => {
              // Defer immediately so Discord's 3-second interaction window never times out
              const deferResp = await fetch(`${DISCORD_API_BASE}/interactions/${interactionId}/${interactionToken}/callback`, {
                method: 'POST',
                headers: { 'Content-Type': 'application/json' },
                body: JSON.stringify({ type: 5 }),
              });
              if (!deferResp.ok) {
                console.warn(`Discord /locker defer failed (${deferResp.status})`);
              }

              const rawSource = (optStr(options, 'source') || 'account').toLowerCase();
              const source: LockerSource =
                rawSource === 'fortnite_gg'
                  ? 'fortnite_gg'
                  : rawSource === 'athena_json' || rawSource === 'athena'
                    ? 'athena_json'
                    : 'account';
              const rawTarget = optStr(options, 'target');
              let athenaJson: unknown = undefined;
              if (source === 'athena_json') {
                const resolved = (cmdData as { resolved?: { attachments?: Record<string, { url?: string }> } }).resolved;
                const firstAttachment = resolved?.attachments ? Object.values(resolved.attachments)[0] : undefined;
                if (firstAttachment?.url) {
                  const attResp = await fetch(firstAttachment.url, { signal: AbortSignal.timeout(10000) });
                  if (attResp.ok) {
                    athenaJson = await attResp.text();
                  }
                } else if (rawTarget && rawTarget.trim()) {
                  const trimmed = rawTarget.trim();
                  if (trimmed.startsWith('{')) {
                    athenaJson = trimmed;
                  } else {
                    try {
                      const resolvedTarget = resolveVaultPath(trimmed);
                      if (!fs.existsSync(resolvedTarget)) {
                        throw new Error('File not found');
                      }
                      athenaJson = fs.readFileSync(resolvedTarget, 'utf8');
                    } catch {
                      throw new Error('Target must be a file inside ProjectR_Data.');
                    }
                }
              }
              }

              const theme: LockerTheme = optStr(options, 'theme') === 'fortnite_gg' ? 'fortnite_gg' : 'ak47';
              const category = (optStr(options, 'category') || 'all') as LockerCategoryFilter;
              const sort = (optStr(options, 'sort') || 'rarity') as LockerSortMode;
              const exclusivesOnly = Boolean(optBool(options, 'exclusives_only'));

              const { buffer, summary } = await renderLockerCollage({
                source,
                target: rawTarget,
                athenaJson,
                theme,
                category,
                sort,
                exclusivesOnly,
              });

              const v = getVault();
              const isVaultBacked = source === 'account' || (source === 'athena_json' && !athenaJson);
              const statsLines = isVaultBacked
                ? [
                    `**Season:** \`${formatBuildLabel(v.buildVersion)}\` | **Mode:** \`${v.progressionMode}\` | **V-Bucks Bal:** \`${v.vbucks.toLocaleString()}\` | **Refunds:** \`${v.returnTickets}/3\``,
                    `**BP Level:** \`${v.battlePassLevel.toLocaleString()}\` (\`${v.xp.toLocaleString()} XP\`) | **Wins:** \`${v.stats.wins.toLocaleString()}\` | **Elims:** \`${v.stats.eliminations.toLocaleString()}\` | **Matches:** \`${v.stats.matchesPlayed.toLocaleString()}\``,
                    `**Peely:** \`${v.solidGoldPeelyPercent}%\` | **8-Ball:** \`${v.scratched8BallPercent}%\` | **STW:** \`PL ${v.stwPowerLevel}\``,
                  ]
                : [];

              const form = new FormData();
              form.append(
                'payload_json',
                JSON.stringify({
                  embeds: [
                    {
                      title: `${summary.displayName} — Locker & Stats (${theme === 'ak47' ? 'AK47 1:1' : 'Fortnite.gg'})`,
                      color: 0xf5c542,
                      description: [
                        `**Source:** \`${summary.sourceLabel}\` | **Account Level:** \`${summary.accountLevel.toLocaleString()}\``,
                        `**Locker Value:** \`${summary.totalValueVbucks.toLocaleString()} V-Bucks\` | **Battle Stars:** \`${summary.battleStars.toLocaleString()}\``,
                        ...statsLines,
                        `**Counts:** Outfits \`${summary.counts.outfits.toLocaleString()}\` • Back Blings \`${summary.counts.backBlings.toLocaleString()}\` • Pickaxes \`${summary.counts.pickaxes.toLocaleString()}\` • Gliders \`${summary.counts.gliders.toLocaleString()}\` • Emotes \`${summary.counts.emotes.toLocaleString()}\` • Wraps \`${summary.counts.wraps.toLocaleString()}\` • Kicks \`${summary.counts.kicks.toLocaleString()}\` • Vehicles \`${summary.counts.vehicles.toLocaleString()}\` • Jam Tracks \`${summary.counts.jamTracks.toLocaleString()}\` • Extras \`${summary.counts.extras.toLocaleString()}\` • Exclusives \`${summary.counts.exclusives.toLocaleString()}\``,
                        summary.unreleasedExcluded > 0
                          ? `**Released Only:** Showing top \`${summary.displayedItems}\` of \`${summary.totalItems.toLocaleString()}\` owned (\`${summary.unreleasedExcluded.toLocaleString()}\` unreleased excluded).`
                          : `**Total:** Showing \`${summary.displayedItems}\` of \`${summary.totalItems.toLocaleString()}\` owned.`,
                      ]
                        .filter(Boolean)
                        .join('\n'),
                      image: { url: `attachment://${summary.filename}` },
                      footer: {
                        text: `Generated by Project R • AK47 × Fortnite.gg • ${summary.elapsedMs}ms (${summary.cacheHits} cached)`,
                      },
                    },
                  ],
                  attachments: [{ id: 0, filename: summary.filename }],
                  components: portalLinkComponents(),
                }),
              );
              const blob = new Blob([new Uint8Array(buffer)], { type: summary.mimeType });
              form.append('files[0]', blob, summary.filename);

              const patchResp = await fetch(
                `${DISCORD_API_BASE}/webhooks/${applicationId}/${interactionToken}/messages/@original`,
                {
                  method: 'PATCH',
                  body: form,
                },
              );
              if (!patchResp.ok) {
                const errText = await patchResp.text().catch(() => '');
                console.warn(`Discord /locker PATCH failed (${patchResp.status}): ${errText.slice(0, 300)}`);
                await fetch(
                  `${DISCORD_API_BASE}/webhooks/${applicationId}/${interactionToken}/messages/@original`,
                  {
                    method: 'PATCH',
                    headers: { 'Content-Type': 'application/json' },
                    body: JSON.stringify({
                      embeds: [
                        {
                          title: 'Locker Upload Error',
                          description: `Discord rejected the locker image upload (HTTP ${patchResp.status}). Try filtering a single category (e.g. Outfits or Exclusives).`,
                          color: 0xdc2626,
                        },
                      ],
                    }),
                  },
                ).catch(() => {});
              }
            })().catch(async (err) => {
              const message = err instanceof Error ? err.message : 'Failed to render locker image.';
              await fetch(
                `${DISCORD_API_BASE}/webhooks/${applicationId}/${interactionToken}/messages/@original`,
                {
                  method: 'PATCH',
                  headers: { 'Content-Type': 'application/json' },
                  body: JSON.stringify({
                    embeds: [
                      {
                        title: 'Locker Image Error',
                        description: message,
                        color: 0xdc2626,
                      },
                    ],
                  }),
                },
              ).catch(() => {});
            });
          } else {
            const commandName = cmdData.name || '';
            gatewayStatus.handledInteractions += 1;

            void (async () => {
              let deferred = false;
              try {
                // /search can build the cosmetic index on first use, so defer it first.
                if (commandName === 'search') {
                  const deferResp = await fetch(`${DISCORD_API_BASE}/interactions/${interactionId}/${interactionToken}/callback`, {
                    method: 'POST',
                    headers: { 'Content-Type': 'application/json' },
                    body: JSON.stringify({ type: 5, data: { flags: 64 } }),
                  });
                  if (deferResp.ok) {
                    deferred = true;
                  } else {
                    console.warn(`Discord /${commandName} defer failed (${deferResp.status})`);
                  }
                }

                const result = await runCommandAgainstVault(commandName, options, invoker);
                const isError = result.color === COLOR_ERROR;
                const embed = { ...result, footer: EMBED_FOOTER };
                const components = portalLinkComponents();

                if (deferred) {
                  const patchResp = await fetch(`${DISCORD_API_BASE}/webhooks/${applicationId}/${interactionToken}/messages/@original`, {
                    method: 'PATCH',
                    headers: { 'Content-Type': 'application/json' },
                    body: JSON.stringify({ embeds: [embed], components }),
                  });
                  if (!patchResp.ok) console.warn(`Deferred edit failed for /${commandName} (${patchResp.status})`);
                  return;
                }

                const resp = await fetch(`${DISCORD_API_BASE}/interactions/${interactionId}/${interactionToken}/callback`, {
                  method: 'POST',
                  headers: { 'Content-Type': 'application/json' },
                  body: JSON.stringify({
                    type: 4,
                    data: {
                      embeds: [embed],
                      components,
                      ...(isError ? { flags: 64 } : {}),
                    },
                  }),
                });
                if (!resp.ok) {
                  console.warn(`Interaction callback error for /${commandName} (${resp.status})`);
                }
              } catch (err) {
                const message = err instanceof Error ? err.message : 'Command failed.';
                const data = {
                  embeds: [{ title: 'Command Error', description: message, color: COLOR_ERROR, footer: EMBED_FOOTER }],
                  components: portalLinkComponents(),
                  ...(deferred ? {} : { flags: 64 }),
                };
                const url = deferred
                  ? `${DISCORD_API_BASE}/webhooks/${applicationId}/${interactionToken}/messages/@original`
                  : `${DISCORD_API_BASE}/interactions/${interactionId}/${interactionToken}/callback`;
                const payload = deferred ? data : { type: 4, data };
                await fetch(url, {
                  method: deferred ? 'PATCH' : 'POST',
                  headers: { 'Content-Type': 'application/json' },
                  body: JSON.stringify(payload),
                }).catch(() => {});
              }
            })();
          }
        }
      }
    });

    ws.addEventListener('close', (ev) => {
      cleanupTimers();
      gatewayStatus.connected = false;
      if (ev.code === 4004) {
        gatewayStatus.lastError = 'Invalid Discord Bot Token (Gateway 4004).';
        stopped = true;
        return;
      }
      gatewayStatus.lastError = `Disconnected (${ev.code}), reconnecting...`;
      setTimeout(connect, 5000);
    });

    ws.addEventListener('error', () => {
      gatewayStatus.lastError = 'Gateway WebSocket error; retrying...';
    });
  };

  connect();
}
