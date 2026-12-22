import fs from 'node:fs';
import {
  STW_MISSIONS,
  applyUnlockAllMax,
  getVault,
  grantVaultItem,
  isPrivateLanIpv4,
  isSupportedBuildVersion,
  normalizeDeviceId,
  resolveVaultPath,
  rotateVaultShop,
  updateVault,
} from './vaultStore.ts';
import {
  getCosmeticCacheStats,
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

function runCommandAgainstVault(
  commandName: string,
  options: InteractionOption[],
  invoker: string,
): { title: string; description: string; color: number } {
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
          `**Playlist / Bots:** \`${v.playlistId}\` (\`${v.botCount}\` AI bots)`,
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
            `**Playlist:** \`${v.playlistId}\` | **AI Bots:** \`${v.botCount}\``,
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
        description: `Queued \`${action}\` (Season \`${formatBuildLabel(updated.buildVersion)}\`, Playlist \`${updated.playlistId}\`, AI Bots \`${updated.botCount}\`). Saved cleanly even with game closed.`,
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
        title: rotate ? 'ProjectR-ShopAI Rotated' : 'ProjectR-ShopAI 24h Item Shop',
        description: `${lines.join('\n')}\n\nOpen the web **Locker & Stats** tab to buy items with your **${v.vbucks.toLocaleString()}** offline V-Bucks.`,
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
        description: `Twine Peaks & 144 Schematics Unlocked:\n\n${lines.join('\n')}`,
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
            const embed = runCommandAgainstVault(cmdData.name || '', options, invoker);
            gatewayStatus.handledInteractions += 1;

            void fetch(`${DISCORD_API_BASE}/interactions/${interactionId}/${interactionToken}/callback`, {
              method: 'POST',
              headers: { 'Content-Type': 'application/json' },
              body: JSON.stringify({
                type: 4,
                data: {
                  embeds: [embed],
                },
              }),
            }).catch((err) => {
              console.warn('Interaction callback error:', err instanceof Error ? err.message : err);
            });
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
