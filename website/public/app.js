const COMMANDS = [
  { name: "help", group: "Start", desc: "Show every command, its category, and quick tips.", usage: "/help" },
  { name: "status", group: "Start", desc: "Bot, vault, season, playlist, and V-Bucks at a glance.", usage: "/status" },
  { name: "play", group: "Launcher", desc: "Queue an offline session with playlist, bot fill, and build version in one step.", usage: "/play playlist:Playlist_DefaultSolo bots:99 version:44.10" },
  { name: "launcher", group: "Launcher", desc: "Check status, prepare the build folder, start, or stop ProjectR-Launcher.", usage: "/launcher action:status" },
  { name: "platform", group: "Launcher", desc: "Switch target hardware (PC, handheld, Linux, Mac, console, iOS, Android) and get the matching DefaultEngine.ini.", usage: "/platform device:ios_ch1_s3" },
  { name: "season", group: "Launcher", desc: "Switch the active Fortnite build version (OT1 - 44.10).", usage: "/season version:12.61" },
  { name: "seasons", group: "Launcher", desc: "List supported build versions and mark the active season.", usage: "/seasons" },
  { name: "stats", group: "Locker", desc: "View or edit career wins, eliminations, and Battle Pass level.", usage: "/stats wins:12 eliminations:140 level:85" },
  { name: "vbucks", group: "Locker", desc: "Set your offline V-Bucks balance (0 - 1,000,000).", usage: "/vbucks amount:2800" },
  { name: "locker", group: "Locker", desc: "Switch locker mode. With no options, generate a locker image.", usage: "/locker mode:unlock_all" },
  { name: "search", group: "Locker", desc: "Search the cosmetic index to find template IDs for grant and loadout.", usage: "/search query:Battle Hound category:outfits limit:5" },
  { name: "grant", group: "Locker", desc: "Add a cosmetic or item template ID to your offline locker.", usage: "/grant template_id:AthenaCharacter:CID_029_Athena_Commando_F_Halloween" },
  { name: "revoke", group: "Locker", desc: "Remove a granted cosmetic template ID from your locker.", usage: "/revoke template_id:AthenaCharacter:CID_029_Athena_Commando_F_Halloween" },
  { name: "loadout", group: "Locker", desc: "View equipped items, or equip a cosmetic in a slot.", usage: "/loadout slot:outfit template_id:AthenaCharacter:CID_703_Athena_Commando_M_Cyclone" },
  { name: "peely", group: "Locker", desc: "Set Solid Gold Peely or Scratched 8-Ball completion percent.", usage: "/peely skin:peely percent:100" },
  { name: "shop", group: "Shop", desc: "View or rotate today's 24h ProjectR-ShopAI rotation.", usage: "/shop rotate:True" },
  { name: "buy", group: "Shop", desc: "Buy an offer from the current shop with offline V-Bucks.", usage: "/buy item:Star Wand" },
  { name: "stw", group: "Shop", desc: "List playable Save the World missions from Stonewood to Twine Peaks.", usage: "/stw" },
  { name: "shield", group: "Diagnostics", desc: "Check loopback isolation status and port bindings.", usage: "/shield" },
  { name: "ping", group: "Diagnostics", desc: "Check bot gateway, vault speed, and backend reachability.", usage: "/ping" },
];

const GROUPS = ["All", "Start", "Locker", "Launcher", "Shop", "Diagnostics"];

function initNav() {
  const toggle = document.querySelector("[data-nav-toggle]");
  const links = document.querySelector("[data-nav-links]");
  if (!toggle || !links) return;
  toggle.addEventListener("click", () => {
    const open = links.classList.toggle("is-open");
    toggle.setAttribute("aria-expanded", String(open));
  });
  links.addEventListener("click", (event) => {
    if (event.target instanceof HTMLAnchorElement) {
      links.classList.remove("is-open");
      toggle.setAttribute("aria-expanded", "false");
    }
  });
}

function initCommands() {
  const list = document.querySelector("[data-command-list]");
  const tabs = document.querySelector("[data-command-tabs]");
  const count = document.querySelector("[data-command-count]");
  if (!list || !tabs) return;

  let active = "All";

  const render = () => {
    const items = COMMANDS.filter((c) => active === "All" || c.group === active);
    if (count) count.textContent = `${items.length} of ${COMMANDS.length} commands`;
    list.innerHTML = items
      .map(
        (c) => `
      <article class="cmd-card" data-group="${c.group}">
        <div class="cmd-head">
          <code class="cmd-name">/${c.name}</code>
          <span class="cmd-group">${c.group}</span>
        </div>
        <p class="cmd-desc">${c.desc}</p>
        <div class="cmd-usage">
          <code>${escapeHtml(c.usage)}</code>
          <button class="copy-btn" type="button" data-copy="${escapeHtml(c.usage)}" aria-label="Copy /${c.name} example">Copy</button>
        </div>
      </article>`,
      )
      .join("");
  };

  tabs.innerHTML = GROUPS.map(
    (g) =>
      `<button class="tab-btn${g === "All" ? " is-active" : ""}" type="button" role="tab" aria-selected="${g === "All"}" data-group="${g}">${g}</button>`,
  ).join("");

  tabs.addEventListener("click", (event) => {
    const btn = event.target instanceof HTMLElement ? event.target.closest("button[data-group]") : null;
    if (!btn) return;
    active = btn.dataset.group || "All";
    tabs.querySelectorAll("button").forEach((b) => {
      const on = b === btn;
      b.classList.toggle("is-active", on);
      b.setAttribute("aria-selected", String(on));
    });
    render();
  });

  document.addEventListener("click", async (event) => {
    const btn = event.target instanceof HTMLElement ? event.target.closest("[data-copy]") : null;
    if (!btn) return;
    const text = btn.getAttribute("data-copy") || "";
    const reset = () => {
      btn.textContent = "Copy";
      btn.classList.remove("is-copied");
    };
    try {
      await navigator.clipboard.writeText(text);
      btn.textContent = "Copied";
      btn.classList.add("is-copied");
      setTimeout(reset, 1400);
    } catch {
      btn.textContent = "Select and copy";
      setTimeout(reset, 1400);
    }
  });

  render();
}

function escapeHtml(value) {
  return value
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}

const year = document.querySelector("[data-year]");
if (year) year.textContent = String(new Date().getFullYear());

initNav();
initCommands();
