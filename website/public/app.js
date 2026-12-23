const COMMANDS = [
  { name: 'help', group: 'Start', desc: 'Show every command, its category, and quick tips.', usage: '/help' },
  { name: 'status', group: 'Start', desc: 'Bot, vault, season, playlist, and V-Bucks at a glance.', usage: '/status' },
  { name: 'play', group: 'Launcher', desc: 'Queue an offline session with playlist, bot fill, and build version.', usage: '/play playlist:Playlist_DefaultSolo bots:99 version:44.10' },
  { name: 'launcher', group: 'Launcher', desc: 'Check status, prepare the build folder, start, or stop ProjectR-Launcher.', usage: '/launcher action:status' },
  { name: 'platform', group: 'Launcher', desc: 'Switch target hardware and get the matching DefaultEngine.ini.', usage: '/platform device:ios_ch1_s3' },
  { name: 'season', group: 'Launcher', desc: 'Switch the active Fortnite build version (OT1 - 44.10).', usage: '/season version:12.61' },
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
];

const GROUPS = ['All', 'Start', 'Locker', 'Launcher', 'Shop', 'Diagnostics'];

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

const year = document.querySelector('[data-year]');
if (year) year.textContent = String(new Date().getFullYear());

initSeasonalTheme();
initNav();
initCopyButtons();
initCommands();
window.addEventListener('hashchange', openGuideFromHash);
openGuideFromHash();
