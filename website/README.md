# Project R website

Static public landing site for Project R. It has no backend, no accounts, and no trackers.

- **Site ID:** `9e65f9d5-129a-48d1-b3a3-e0b8f3bfcb26`
- **Production URL:** https://project-r-b6qqdc.freebuff.site
- **Preview URL:** https://project-r-b6qqdc-preview.freebuff.site

## Files

- `public/index.html` — single landing page (hero, v1.1 launch-readiness features, shop/Mega-Shop, features, platform tutorials for Windows PC/handheld, Linux/Steam Deck, macOS, VM, Xbox, PS4/PS5, iOS, Android/Chromebook, friends guide, in-game guide, commands, hardware, setup, limits).
- `public/styles.css` — purple/indigo/violet theme with soft radial glows, matching the local portal accent.
- `public/app.js` — command explorer (28 slash commands, category tabs, copy buttons), seasonal theme switch, locker studio, mobile menu, and deep-link opening for platform guides.
- `public/favicon.svg` — site icon.
- `worker.js` — Cloudflare Worker that serves static files through `env.ASSETS.fetch(request)`.
- `../deploy.json` — Sites deploy manifest at the repo root (`entrypoint: worker.js`, `assetsDirectory: website/public`).

## Local check

```bash
python3 -m http.server 8088 --directory website/public
# open http://127.0.0.1:8088
```

## Deploy with Sites

Deploy from the repo root with `deploy.json` as the manifest. Deploy to `preview` first, check it, then deploy to `production` and publish it.
