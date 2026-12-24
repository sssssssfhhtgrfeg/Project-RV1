const COMMANDS = [
  { name: 'help', group: 'Start', desc: 'Show every command, its category, and quick tips.', usage: '/help' },
  { name: 'status', group: 'Start', desc: 'Bot, vault, season, playlist, and V-Bucks at a glance.', usage: '/status' },
  { name: 'play', group: 'Launcher', desc: 'Queue an offline session with playlist, bot fill, and build version.', usage: '/play playlist:Playlist_DefaultSolo bots:99 version:44.10' },
  { name: 'launcher', group: 'Launcher', desc: 'Check status, prepare the build folder, start, or stop ProjectR-Launcher.', usage: '/launcher action:status' },
  { name: 'platform', group: 'Launcher', desc: 'Switch target hardware and get the matching DefaultEngine.ini.', usage: '/platform device:ios_ch1_s3' },
  { name: 'season', group: 'Launcher', desc: 'Switch the active Fortnite build version (OT1 - 44.10; Chapter 1 last is 10.40).', usage: '/season version:10.40' },
  { name: 'seasons', group: 'Launcher', desc: 'List supported build versions and mark the active season.', usage: '/seasons' },
  { name: 'stats', group: 'Locker', desc: 'View or edit career wins, eliminations, and Battle Pass level.', usage: '/stats wins:12 eliminations:140 level:85' },
  { name: 'vbucks', group: 'Locker', desc: 'Set your offline V-Bucks balance (0 - 1,000,000).', usage: '/vbucks amount:2800' },
  { name: 'locker', group: 'Locker', desc: 'Switch locker mode. With no options, generate a locker image.', usage: '/locker mode:unlock_all' },
  { name: 'search', group: 'Locker', desc: 'Search the cosmetic index to find template IDs.', usage: '/search query:Battle Hound category:outfits limit:5' },
  { name: 'grant', group: 'Locker', desc: 'Add a cosmetic or item template ID to your offline locker.', usage: '/grant template_id:AthenaCharacter:CID_029_Athena_Commando_F_Halloween' },
  { name: 'revoke', group: 'Locker', desc: 'Remove a granted cosmetic template ID from your locker.', usage: '/revoke template_id:AthenaCharacter:CID_029_Athena_Commando_F_Halloween' },
  { name: 'loadout', group: 'Locker', desc: 'View equipped items, or equip a cosmetic in a slot.', usage: '/loadout slot:outfit template_id:AthenaCharacter:CID_703_Athena_Commando_M_Cyclone' },
  { name: 'peely', group: 'Locker', desc: 'Set Solid Gold Peely or Scratched 8-Ball completion percent.', usage: '/peely skin:peely percent:100' },
  { name: 'shop', group: 'Shop', desc: "View or rotate today's shop (changes daily at 8 PM).", usage: '/shop rotate:True' },
  { name: 'news', group: 'Diagnostics', desc: 'Preview or post the holiday / 12.41 Multiplayer teaser to the news channel.', usage: '/news post:True' },
  { name: 'buy', group: 'Shop', desc: 'Buy an offer from the current shop with offline V-Bucks.', usage: '/buy item:Star Wand' },
  { name: 'stw', group: 'Shop', desc: 'List playable Save the World missions from Stonewood to Twine Peaks.', usage: '/stw' },
  { name: 'shield', group: 'Diagnostics', desc: 'Check anti-cheat status, loopback isolation, and port bindings.', usage: '/shield' },
  { name: 'ping', group: 'Diagnostics', desc: 'Check bot gateway, vault speed, and backend reachability.', usage: '/ping' },
  { name: 'link', group: 'Account', desc: 'Link your Discord account to a Project R account (creates one if omitted).', usage: '/link account_id:PlayerOne' },
  { name: 'profile', group: 'Account', desc: 'Show your linked account display name, role, V-Bucks, and claimed packs.', usage: '/profile' },
  { name: 'pack', group: 'Account', desc: 'Grant a Special Pack to your linked account with GiftBox delivery.', usage: '/pack pack_id:first_time_join' },
  { name: 'devname', group: 'Account', desc: 'Set your linked account custom display name (3–32 ASCII letters, digits, spaces, _ - .; regular accounts cannot use brackets).', usage: '/devname name:Carmiela Custom' },
  { name: 'offline', group: 'Account', desc: 'Switch this account to Offline Unlock-All mode (no HMAC rewards).', usage: '/offline' },
  { name: 'online', group: 'Account', desc: 'Switch this account to Online Progression mode with signed match rewards.', usage: '/online' },
  { name: 'multiplayer', group: 'Launcher', desc: 'Show the separate Multiplayer edition details or queue a multiplayer session.', usage: '/multiplayer action:status' },
];

const GROUPS = ['All', 'Start', 'Locker', 'Launcher', 'Shop', 'Account', 'Diagnostics'];

function escapeHtml(value) {
  return String(value)
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;');
}

function initNav() {
  const toggle = document.querySelector('[data-nav-toggle]');
  const links = document.querySelector('[data-nav-links]');
  if (!toggle || !links) return;
  toggle.addEventListener('click', () => {
    const open = links.classList.toggle('is-open');
    toggle.setAttribute('aria-expanded', String(open));
  });
  links.addEventListener('click', (event) => {
    if (event.target instanceof HTMLAnchorElement) {
      links.classList.remove('is-open');
      toggle.setAttribute('aria-expanded', 'false');
    }
  });
}

function initCommands() {
  const list = document.querySelector('[data-command-list]');
  const tabs = document.querySelector('[data-command-tabs]');
  const count = document.querySelector('[data-command-count]');
  const search = document.querySelector('[data-command-search]');
  if (!list || !tabs) return;

  let active = 'All';
  let query = '';

  const render = () => {
    const needle = query.trim().toLowerCase();
    const items = COMMANDS.filter((cmd) => {
      if (active !== 'All' && cmd.group !== active) return false;
      if (!needle) return true;
      return `${cmd.name} ${cmd.desc} ${cmd.group} ${cmd.usage}`.toLowerCase().includes(needle);
    });
    if (count) {
      count.textContent = `${items.length} of ${COMMANDS.length} commands shown`;
    }
    if (items.length === 0) {
      list.innerHTML = '<p class="muted">No commands match that filter.</p>';
      return;
    }
    list.innerHTML = items
      .map(
        (cmd) => `
      <article class="cmd-card" data-group="${escapeHtml(cmd.group)}">
        <div class="cmd-head">
          <code class="cmd-name">/${escapeHtml(cmd.name)}</code>
          <span class="cmd-group">${escapeHtml(cmd.group)}</span>
        </div>
        <p class="cmd-desc">${escapeHtml(cmd.desc)}</p>
        <div class="cmd-usage">
          <code>${escapeHtml(cmd.usage)}</code>
          <button class="copy-btn" type="button" data-copy="${escapeHtml(cmd.usage)}" aria-label="Copy /${escapeHtml(cmd.name)} example">Copy</button>
        </div>
      </article>`,
      )
      .join('');
  };

  tabs.innerHTML = GROUPS.map(
    (group) =>
      `<button class="tab-btn${group === 'All' ? ' is-active' : ''}" type="button" role="tab" aria-selected="${group === 'All'}" data-group="${group}">${group}</button>`,
  ).join('');

  tabs.addEventListener('click', (event) => {
    const btn = event.target instanceof HTMLElement ? event.target.closest('button[data-group]') : null;
    if (!btn) return;
    active = btn.dataset.group || 'All';
    tabs.querySelectorAll('button').forEach((button) => {
      const on = button === btn;
      button.classList.toggle('is-active', on);
      button.setAttribute('aria-selected', String(on));
    });
    render();
  });

  if (search instanceof HTMLInputElement) {
    search.addEventListener('input', () => {
      query = search.value;
      render();
    });
  }

  render();
}

function initCopyButtons() {
  const timers = new WeakMap();
  document.addEventListener('click', async (event) => {
    const btn = event.target instanceof HTMLElement ? event.target.closest('[data-copy]') : null;
    if (!btn) return;
    const text = btn.getAttribute('data-copy') || '';
    const previous = timers.get(btn);
    if (previous) window.clearTimeout(previous);
    let copied = false;
    try {
      await navigator.clipboard.writeText(text);
      copied = true;
    } catch {
      try {
        const area = document.createElement('textarea');
        area.value = text;
        area.style.position = 'fixed';
        area.style.opacity = '0';
        document.body.appendChild(area);
        area.select();
        copied = document.execCommand('copy');
        document.body.removeChild(area);
      } catch {
        copied = false;
      }
    }
    btn.textContent = copied ? 'Copied' : 'Copy failed';
    btn.classList.toggle('is-copied', copied);
    timers.set(
      btn,
      window.setTimeout(() => {
        btn.textContent = 'Copy';
        btn.classList.remove('is-copied');
      }, 1400),
    );
  });
}

function openGuideFromHash() {
  const id = window.location.hash.slice(1);
  if (!id) return;
  const guide = document.getElementById(id);
  if (guide instanceof HTMLDetailsElement && !guide.open) {
    guide.open = true;
  }
  if (guide) guide.scrollIntoView({ block: 'start' });
}

function initSeasonalTheme(now = new Date()) {
  // Switch to the New Year theme when January 2027 starts (UTC).
  const newYearStart = Date.UTC(2027, 0, 1, 0, 0, 0);
  if (now.getTime() < newYearStart) return false;
  document.body.classList.add('newyear-theme');
  const themeColor = document.querySelector('meta[name="theme-color"]');
  if (themeColor) themeColor.setAttribute('content', '#0b1026');
  const holidayStrip = document.querySelector('[data-holiday-strip]');
  const newYearStrip = document.querySelector('[data-newyear-strip]');
  if (holidayStrip) holidayStrip.hidden = true;
  if (newYearStrip) newYearStrip.hidden = false;
  const holidaySection = document.getElementById('holiday');
  const newYearSection = document.getElementById('newyear');
  if (holidaySection) holidaySection.hidden = true;
  if (newYearSection) newYearSection.hidden = false;
  const seasonLink = document.querySelector('[data-season-link]');
  if (seasonLink) {
    seasonLink.textContent = '🎆 New Year 2027';
    seasonLink.setAttribute('href', '#newyear');
  }
  return true;
}

const STUDIO_STORAGE_KEY = 'project_r_locker_studio_v1';

const STUDIO_SLOTS = [
  { key: 'outfit', label: 'Outfit', selectId: 'studioOutfit' },
  { key: 'backpack', label: 'Back Bling', selectId: 'studioBackpack' },
  { key: 'pickaxe', label: 'Pickaxe', selectId: 'studioPickaxe' },
  { key: 'glider', label: 'Glider', selectId: 'studioGlider' },
  { key: 'emote', label: 'Emote', selectId: 'studioEmote' },
  { key: 'wrap', label: 'Wrap', selectId: 'studioWrap' },
  { key: 'kicks', label: 'Kicks', selectId: 'studioKicks' },
  { key: 'vehicle', label: 'Vehicle', selectId: 'studioVehicle' },
];

const STUDIO_ITEMS = {
  outfit: [
    { id: 'AthenaCharacter:CID_028_Athena_Commando_F', name: 'Renegade Raider', art: '/shop/renegade-raider.png' },
    { id: 'AthenaCharacter:CID_035_Athena_Commando_M_Medieval', name: 'Black Knight', art: '/shop/black-knight.png' },
    { id: 'AthenaCharacter:Character_BananaAdventure', name: 'Adventure Peely', art: '/shop/peely.png' },
    { id: 'AthenaCharacter:Character_AuraCop_Bullet', name: 'Outlaw Midas', art: '/shop/golden-midas-bundle.png' },
    { id: 'AthenaCharacter:Character_CritterBran', name: 'Storm-Wild Raven', art: '/shop/raven.png' },
    { id: 'AthenaCharacter:Character_FearlessFlightHero', name: 'Spider-Man (Miles Morales)' },
    { id: 'AthenaCharacter:CID_971_Athena_Commando_M_Jupiter_S0Z6M', name: 'Master Chief', art: '/shop/master-chief.png' },
    { id: 'AthenaCharacter:CID_703_Athena_Commando_M_Cyclone', name: 'Travis Scott', art: '/shop/travis-scott.png' },
    { id: 'AthenaCharacter:Character_PillowMill_Mastery', name: 'Gwenpool' },
    { id: 'AthenaCharacter:Character_BuffCatCruise', name: 'Purradise Meowscles' },
    { id: 'AthenaCharacter:Character_GrimeHold', name: 'Blinky Fishstick' },
    { id: 'AthenaCharacter:CID_030_Athena_Commando_M_Halloween', name: 'Skull Trooper' },
    { id: 'AthenaCharacter:Character_TreasureHunterFashionsFNCS', name: 'Championship Aura' },
    { id: 'AthenaCharacter:Character_GnocchiTea', name: 'Lara Croft (2000s)' },
    { id: 'AthenaCharacter:CID_964_Athena_Commando_M_Historian_869BC', name: 'Kratos' },
    { id: 'AthenaCharacter:CID_A_256_Athena_Commando_F_UproarBraids_8IOZW', name: 'Arcane Jinx' },
  ],
  backpack: [
    { id: 'AthenaBackpack:BID_004_BlackKnight', name: 'Black Shield' },
    { id: 'AthenaBackpack:BID_029_RetroGrey', name: 'Backup Plan' },
    { id: 'AthenaBackpack:Backpack_ComicPop_Bass', name: 'Pop Squid' },
    { id: 'AthenaBackpack:BID_147_LilKev', name: "Lil' Kev" },
    { id: 'AthenaBackpack:Backpack_GnatGala', name: 'Crystal Lake Life Preserver' },
    { id: 'AthenaBackpack:Backpack_PuffinSmile', name: "Spider-Man Noir's Satchel" },
    { id: 'AthenaBackpack:Backpack_AnglePatch_Lodge_Cape', name: "Doom's Cloak" },
    { id: 'AthenaBackpack:Backpack_PillowMill', name: "Gwenpool's Katanas" },
  ],
  pickaxe: [
    { id: 'AthenaPickaxe:DefaultPickaxe', name: 'Default Pickaxe' },
    { id: 'AthenaPickaxe:Pickaxe_ID_179_StarWand', name: 'Star Wand' },
    { id: 'AthenaPickaxe:Pickaxe_ID_565_DarkMinionMale1H', name: 'Razor Wing' },
    { id: 'AthenaPickaxe:Pickaxe_ID_508_HistorianMale_6BQSW', name: 'Leviathan Axe' },
    { id: 'AthenaPickaxe:Pickaxe_ID_769_JourneyMentorFemale', name: 'Handaxes of the Raven Clan' },
  ],
  glider: [
    { id: 'AthenaGlider:FounderUmbrella', name: "Founder's Umbrella" },
    { id: 'AthenaGlider:Glider_Warthog', name: 'Mako' },
    { id: 'AthenaGlider:Glider_ID_058_Shark', name: 'Laser Chomp' },
    { id: 'AthenaGlider:Glider_ID_068_GarageBand', name: 'Hot Ride' },
  ],
  emote: [
    { id: 'AthenaDance:EID_Floss', name: 'Floss' },
    { id: 'AthenaDance:EID_TakeTheL', name: 'Take The L' },
    { id: 'AthenaDance:EID_ElectroShuffle', name: 'Electro Shuffle' },
    { id: 'AthenaDance:EID_DanceMoves', name: 'Dance Moves' },
    { id: 'AthenaDance:EID_BestMates', name: 'Best Mates' },
    { id: 'AthenaDance:EID_KeplerFemale_C98JD', name: 'Burst Case Scenario' },
    { id: 'AthenaDance:EID_GoodVibes', name: 'Orange Justice' },
    { id: 'AthenaDance:EID_Fresh', name: 'Fresh' },
  ],
  wrap: [
    { id: 'AthenaItemWrap:Wrap_012_DragonMask', name: 'Golden Clouds' },
    { id: 'AthenaItemWrap:Wrap_372_ButterflyWings', name: 'Crystal Wings' },
    { id: 'AthenaItemWrap:Wrap_349_Cranium', name: 'Doomed Echo' },
    { id: 'AthenaItemWrap:ChillyFabric', name: 'Aurora Royale' },
    { id: 'AthenaItemWrap:Wrap_001_ArcticCamo', name: 'Arctic Camo' },
    { id: 'AthenaItemWrap:Wrap_002_HolidayGreen', name: 'Festive Paper' },
    { id: 'AthenaItemWrap:Wrap_003_AnodizedRed', name: 'Ultra Red' },
    { id: 'AthenaItemWrap:Wrap_004_DurrBurgerPJs', name: 'Durrr Burger' },
    { id: 'AthenaItemWrap:Wrap_005_CarbonFiber', name: 'Carbon & Gold' },
    { id: 'AthenaItemWrap:Wrap_006_Ice', name: 'Indigo Ice' },
    { id: 'AthenaItemWrap:Wrap_007_CandyCane', name: 'Candy Cane' },
  ],
  kicks: [
    { id: 'CosmeticShoes:Shoes_AbyssBlot', name: 'Squiddy Steppers' },
    { id: 'CosmeticShoes:Shoes_Acidwhale', name: "Alastor's Smile Slippers" },
    { id: 'CosmeticShoes:Shoes_AlignLapelLump', name: "adidas XLG Squid 'Ink'" },
    { id: 'CosmeticShoes:Shoes_AlignLapelThought', name: "adidas XLG Squid 'Solar Orange'" },
    { id: 'CosmeticShoes:Shoes_AloofAtomPond', name: "Nike Air Max 95 OG 'Neon'" },
    { id: 'CosmeticShoes:Shoes_AloofAtomPuddle', name: "Air Jordan 6 'Carmine'" },
    { id: 'CosmeticShoes:Shoes_AmberVine', name: 'Patch Patrollers' },
    { id: 'CosmeticShoes:Shoes_AmbleSpudGrill', name: "Crocs Classic Cozzzy Slipper 'Buffalo Check'" },
    { id: 'CosmeticShoes:Shoes_AmbleSpudSear', name: "Crocs Classic Clog 'Varsity Red'" },
  ],
  vehicle: [
    { id: 'VehicleCosmetics_Body:CarBody_O2', name: 'Octane ZSR' },
    { id: 'VehicleCosmetics_Body:CarBody_Keanu', name: 'Mako' },
    { id: 'VehicleCosmetics_Skin:CarSkin_CatnapAltoLivery01', name: 'Beast' },
    { id: 'VehicleCosmetics_Body:Body_Akuma', name: 'Nissan Fairlady Z' },
    { id: 'VehicleCosmetics_Body:CarBody_Alokin', name: 'Ford Mustang GTD' },
    { id: 'VehicleCosmetics_Body:CarBody_Amber', name: "007's Aston Martin DB5" },
    { id: 'VehicleCosmetics_Body:CarBody_Arrow', name: 'McLaren P1' },
    { id: 'VehicleCosmetics_Body:CarBody_Backfire', name: 'Backfire' },
    { id: 'VehicleCosmetics_Body:CarBody_BB', name: 'Battle Bus' },
  ],
};

const STUDIO_DEFAULT = {
  name: 'My Locker',
  slots: {
    outfit: 'AthenaCharacter:CID_028_Athena_Commando_F',
    backpack: 'AthenaBackpack:BID_004_BlackKnight',
    pickaxe: 'AthenaPickaxe:Pickaxe_ID_179_StarWand',
    glider: 'AthenaGlider:FounderUmbrella',
    emote: 'AthenaDance:EID_Floss',
    wrap: 'AthenaItemWrap:Wrap_012_DragonMask',
    kicks: 'CosmeticShoes:Shoes_AloofAtomPond',
    vehicle: 'VehicleCosmetics_Body:CarBody_O2',
  },
  style: 'default',
  level: 100,
  wins: 12,
};

const STUDIO_STYLES = ['default', 'gold', 'shadow', 'ice', 'neon', 'ember'];

function studioItem(slot, id) {
  const pool = STUDIO_ITEMS[slot] || [];
  return pool.find((item) => item.id === id) || pool[0] || { id: '', name: 'None' };
}

function cloneStudio(value) {
  return JSON.parse(JSON.stringify(value));
}

function normalizeStudio(raw) {
  const base = cloneStudio(STUDIO_DEFAULT);
  if (!raw || typeof raw !== 'object') return base;
  if (typeof raw.name === 'string' && raw.name.trim()) base.name = raw.name.trim().slice(0, 32);
  for (const slot of STUDIO_SLOTS) {
    const id = raw.slots && typeof raw.slots[slot.key] === 'string' ? raw.slots[slot.key] : '';
    base.slots[slot.key] = studioItem(slot.key, id).id;
  }
  if (STUDIO_STYLES.includes(raw.style)) base.style = raw.style;
  const level = Number(raw.level);
  if (Number.isFinite(level)) base.level = Math.max(1, Math.min(1000, Math.trunc(level)));
  const wins = Number(raw.wins);
  if (Number.isFinite(wins)) base.wins = Math.max(0, Math.min(100000, Math.trunc(wins)));
  return base;
}

function encodeStudio(value) {
  const payload = JSON.stringify({
    n: value.name,
    o: value.slots,
    s: value.style,
    l: value.level,
    w: value.wins,
  });
  const bytes = new TextEncoder().encode(payload);
  let binary = '';
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return btoa(binary);
}

function decodeStudio(code) {
  const binary = atob(String(code || '').trim());
  const bytes = Uint8Array.from(binary, (char) => char.charCodeAt(0));
  const parsed = JSON.parse(new TextDecoder().decode(bytes));
  return normalizeStudio({
    name: parsed.n,
    slots: parsed.o,
    style: parsed.s,
    level: parsed.l,
    wins: parsed.w,
  });
}

function initStudio() {
  const preview = document.getElementById('studioPreview');
  const nameInput = document.getElementById('studioName');
  const styleSelect = document.getElementById('studioStyle');
  const levelInput = document.getElementById('studioLevel');
  const winsInput = document.getElementById('studioWins');
  const shareInput = document.getElementById('studioShare');
  const status = document.getElementById('studioStatus');
  const presetsSelect = document.getElementById('studioPresets');
  if (!preview || !nameInput || !styleSelect || !levelInput || !winsInput || !shareInput) return;

  const options = {};
  for (const slot of STUDIO_SLOTS) {
    const select = document.getElementById(slot.selectId);
    if (!select) continue;
    for (const item of STUDIO_ITEMS[slot.key]) {
      const option = document.createElement('option');
      option.value = item.id;
      option.textContent = item.name;
      select.appendChild(option);
    }
    options[slot.key] = select;
  }

  let store = { current: cloneStudio(STUDIO_DEFAULT), presets: {} };
  try {
    const saved = JSON.parse(localStorage.getItem(STUDIO_STORAGE_KEY) || 'null');
    if (saved && typeof saved === 'object') {
      store.current = normalizeStudio(saved.current);
      if (saved.presets && typeof saved.presets === 'object' && !Array.isArray(saved.presets)) {
        for (const [name, preset] of Object.entries(saved.presets)) {
          if (typeof name === 'string' && name.trim()) store.presets[name.slice(0, 32)] = normalizeStudio(preset);
        }
      }
    }
  } catch { /* private browsing */ }

  const persist = () => {
    try {
      localStorage.setItem(STUDIO_STORAGE_KEY, JSON.stringify(store));
    } catch { /* private browsing */ }
  };

  const setStatus = (text) => {
    if (status) status.textContent = text;
  };

  const renderPresets = () => {
    if (!presetsSelect) return;
    presetsSelect.replaceChildren();
    const names = Object.keys(store.presets).sort((a, b) => a.localeCompare(b));
    if (!names.length) {
      const option = document.createElement('option');
      option.value = '';
      option.textContent = '— No saved presets —';
      presetsSelect.appendChild(option);
      return;
    }
    for (const name of names) {
      const option = document.createElement('option');
      option.value = name;
      option.textContent = name;
      presetsSelect.appendChild(option);
    }
  };

  const renderStudio = ({ syncInputs = true } = {}) => {
    const current = store.current;
    if (syncInputs) {
      nameInput.value = current.name;
      styleSelect.value = current.style;
      levelInput.value = String(current.level);
      winsInput.value = String(current.wins);
    }
    for (const slot of STUDIO_SLOTS) {
      if (options[slot.key]) options[slot.key].value = current.slots[slot.key];
    }
    const outfitIndex = Math.max(0, STUDIO_ITEMS.outfit.findIndex((item) => item.id === current.slots.outfit));
    preview.dataset.outfit = String(outfitIndex % 8);
    preview.dataset.style = current.style;
    const outfit = studioItem('outfit', current.slots.outfit);
    const avatar = document.getElementById('studioAvatar');
    const previewName = document.getElementById('studioPreviewName');
    const previewMeta = document.getElementById('studioPreviewMeta');
    const chips = document.getElementById('studioChips');
    const art = document.getElementById('studioArt');
    if (art) {
      if (outfit.art) {
        art.src = outfit.art;
        art.hidden = false;
        preview.dataset.hasArt = 'true';
      } else {
        art.hidden = true;
        art.removeAttribute('src');
        delete preview.dataset.hasArt;
      }
    }
    if (avatar) avatar.textContent = outfit.name.replace(/[^A-Za-z0-9]/g, '').slice(0, 2).toUpperCase() || 'PR';
    if (previewName) previewName.textContent = outfit.name;
    if (previewMeta) previewMeta.textContent = `${current.name} · Level ${current.level} · ${current.wins} wins`;
    if (chips) {
      chips.replaceChildren();
      for (const slot of STUDIO_SLOTS.slice(1)) {
        const chip = document.createElement('span');
        chip.className = 'studio-chip';
        chip.textContent = `${slot.label}: ${studioItem(slot.key, current.slots[slot.key]).name}`;
        chips.appendChild(chip);
      }
    }
    shareInput.value = encodeStudio(current);
    persist();
  };

  const syncFromControls = ({ syncInputs = false } = {}) => {
    const current = store.current;
    current.name = nameInput.value.trim().slice(0, 32) || 'My Locker';
    for (const slot of STUDIO_SLOTS) {
      if (options[slot.key]) current.slots[slot.key] = studioItem(slot.key, options[slot.key].value).id;
    }
    current.style = STUDIO_STYLES.includes(styleSelect.value) ? styleSelect.value : 'default';
    const rawLevel = levelInput.value.trim();
    if (rawLevel !== '') {
      const level = Number(rawLevel);
      if (Number.isFinite(level)) current.level = Math.max(1, Math.min(1000, Math.trunc(level)));
    }
    const rawWins = winsInput.value.trim();
    if (rawWins !== '') {
      const wins = Number(rawWins);
      if (Number.isFinite(wins)) current.wins = Math.max(0, Math.min(100000, Math.trunc(wins)));
    }
    setStatus('Saved in this browser.');
    renderStudio({ syncInputs });
  };

  const commitControls = () => syncFromControls({ syncInputs: true });
  const syncTyping = () => syncFromControls({ syncInputs: false });

  nameInput.addEventListener('input', syncTyping);
  nameInput.addEventListener('change', commitControls);
  nameInput.addEventListener('blur', commitControls);
  styleSelect.addEventListener('change', commitControls);
  levelInput.addEventListener('input', syncTyping);
  levelInput.addEventListener('change', commitControls);
  levelInput.addEventListener('blur', commitControls);
  winsInput.addEventListener('input', syncTyping);
  winsInput.addEventListener('change', commitControls);
  winsInput.addEventListener('blur', commitControls);
  for (const slot of STUDIO_SLOTS) {
    if (options[slot.key]) options[slot.key].addEventListener('change', commitControls);
  }

  const randomButton = document.getElementById('btnStudioRandom');
  if (randomButton) {
    randomButton.addEventListener('click', () => {
      for (const slot of STUDIO_SLOTS) {
        const pool = STUDIO_ITEMS[slot.key];
        store.current.slots[slot.key] = pool[Math.floor(Math.random() * pool.length)].id;
      }
      store.current.style = STUDIO_STYLES[Math.floor(Math.random() * STUDIO_STYLES.length)];
      setStatus('Randomized a fresh locker.');
      renderStudio();
    });
  }

  const resetButton = document.getElementById('btnStudioReset');
  if (resetButton) {
    resetButton.addEventListener('click', () => {
      store.current = cloneStudio(STUDIO_DEFAULT);
      setStatus('Reset to the default locker.');
      renderStudio();
    });
  }

  const copyButton = document.getElementById('btnStudioCopy');
  if (copyButton) {
    copyButton.addEventListener('click', async () => {
      const code = encodeStudio(store.current);
      shareInput.value = code;
      let copied = false;
      try {
        await navigator.clipboard.writeText(code);
        copied = true;
      } catch {
        shareInput.select();
        copied = document.execCommand('copy');
      }
      setStatus(copied ? 'Share code copied.' : 'Select the share code and copy it.');
    });
  }

  const importButton = document.getElementById('btnStudioImport');
  if (importButton) {
    importButton.addEventListener('click', () => {
      try {
        store.current = decodeStudio(shareInput.value);
        setStatus('Share code imported.');
        renderStudio();
      } catch {
        setStatus('That share code is not valid.');
      }
    });
  }

  const saveButton = document.getElementById('btnStudioSave');
  if (saveButton) {
    saveButton.addEventListener('click', () => {
      const name = (store.current.name || 'My Locker').trim().slice(0, 32) || 'My Locker';
      store.presets[name] = cloneStudio(store.current);
      persist();
      renderPresets();
      if (presetsSelect) presetsSelect.value = name;
      setStatus(`Saved preset \"${name}\".`);
    });
  }

  const loadButton = document.getElementById('btnStudioLoad');
  if (loadButton) {
    loadButton.addEventListener('click', () => {
      const name = presetsSelect ? presetsSelect.value : '';
      const preset = store.presets[name];
      if (!preset) {
        setStatus('Choose a saved preset first.');
        return;
      }
      store.current = normalizeStudio(preset);
      setStatus(`Loaded preset \"${name}\".`);
      renderStudio();
    });
  }

  const deleteButton = document.getElementById('btnStudioDelete');
  if (deleteButton) {
    deleteButton.addEventListener('click', () => {
      const name = presetsSelect ? presetsSelect.value : '';
      if (!name || !store.presets[name]) {
        setStatus('Choose a saved preset first.');
        return;
      }
      delete store.presets[name];
      persist();
      renderPresets();
      setStatus(`Deleted preset \"${name}\".`);
    });
  }

  renderPresets();
  renderStudio();
}

const year = document.querySelector('[data-year]');
if (year) year.textContent = String(new Date().getFullYear());

initSeasonalTheme();
initNav();
initCopyButtons();
initCommands();
initStudio();
window.addEventListener('hashchange', openGuideFromHash);
openGuideFromHash();
