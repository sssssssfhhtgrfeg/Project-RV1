# Project R Multiplayer site

Separate static site for the multiplayer edition. It shares no scripts, cookies,
or data with the offline site in `website/`.

- Manifest: `website-multiplayer/deploy.json` (paths relative to `website-multiplayer/`)
- Assets: `website-multiplayer/public/`
- Worker: `website-multiplayer/worker.js` (adds CSP, HSTS, no-referrer, frame-deny, GET/HEAD only)

- Preview: https://project-r-multiplayer-42pxnu-preview.freebuff.site
- Production: https://project-r-multiplayer-42pxnu.freebuff.site
