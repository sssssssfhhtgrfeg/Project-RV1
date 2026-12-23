# Third-Party Notices & Open-Source Attribution

This document lists the direct open-source dependencies declared in this repository's manifests (`package.json`, `Cargo.toml` workspace members, and `project-r-backporter/project-r-backporter.csproj`) along with their SPDX license identifiers as published by their upstream maintainers.

> **Note:** Full transitive dependency license texts and exact resolved versions can be generated automatically in CI using:
> - **Node.js:** `npx license-checker --summary`
> - **Rust:** `cargo metadata --format-version 1` or `cargo deny check licenses`
> - **.NET:** `dotnet list package --include-transitive`
>
> All third-party libraries remain the property of their respective copyright holders and are governed by their original upstream licenses. This project makes no claim of ownership over any third-party package.

---

## 1. Node.js / Web Portal (`package.json`)

### Runtime Dependencies

| Package | Version | SPDX License | Upstream |
| :--- | :--- | :--- | :--- |
| `@tailwindcss/vite` | `^4.3.3` | `MIT` | Tailwind Labs, Inc. |
| `@types/cookie-parser` | `^1.4.10` | `MIT` | DefinitelyTyped contributors |
| `@vitejs/plugin-react` | `^6.1.1` | `MIT` | Vite / Evan You & contributors |
| `cookie-parser` | `^1.4.7` | `MIT` | Expressjs / Douglas Christopher Wilson |
| `dotenv` | `^17.2.3` | `BSD-2-Clause` | Scott Motte & contributors |
| `express` | `^4.21.2` | `MIT` | OpenJS Foundation / Expressjs contributors |
| `lucide-react` | `^0.546.0` | `ISC` | Lucide Contributors |
| `react` | `^19.0.1` | `MIT` | Meta Platforms, Inc. and affiliates |
| `react-dom` | `^19.0.1` | `MIT` | Meta Platforms, Inc. and affiliates |
| `sharp` | `^0.35.6` | `Apache-2.0` | Lovell Fuller & contributors (`libvips` LGPL-3.0-or-later dynamically/bundled per upstream notice) |
| `vite` | `^8.3.0` | `MIT` | VoidZero / Evan You & Vite contributors |

### Development Dependencies

| Package | Version | SPDX License | Upstream |
| :--- | :--- | :--- | :--- |
| `@types/express` | `^4.17.21` | `MIT` | DefinitelyTyped contributors |
| `@types/node` | `^22.14.0` | `MIT` | DefinitelyTyped contributors |
| `@types/react` | `^19.3.0` | `MIT` | DefinitelyTyped contributors |
| `@types/react-dom` | `^19.3.0` | `MIT` | DefinitelyTyped contributors |
| `autoprefixer` | `^10.4.21` | `MIT` | Andrey Sitnik & contributors |
| `esbuild` | `^0.25.0` | `MIT` | Evan Wallace & contributors |
| `tailwindcss` | `^4.3.3` | `MIT` | Tailwind Labs, Inc. |
| `tsx` | `^4.21.0` | `MIT` | Hiroki Osame & contributors |
| `typescript` | `^7.0.2` | `Apache-2.0` | Microsoft Corporation |

### Bundled Fonts

| Font | File | SPDX License | Upstream |
| :--- | :--- | :--- | :--- |
| Hack Regular | `assets/fonts/Hack-Regular.ttf` | `MIT` | Source Foundry Authors (license text in `assets/fonts/Hack-Regular-LICENSE.txt`) |

---

## 2. Rust Workspace (`Cargo.toml` & member manifests)

| Crate | Version | SPDX License | Workspace Member(s) |
| :--- | :--- | :--- | :--- |
| `ab_glyph` | `0.2` | `Apache-2.0` | `project-r-discord` |
| `axum` | `0.7` | `MIT` | `project-r-backend` |
| `base64` | `0.22` | `MIT OR Apache-2.0` | `project-r-backend` |
| `chrono` | `0.4` | `MIT OR Apache-2.0` | `project-r-shared`, `project-r-backend`, `project-r-launcher` |
| `hmac` | `0.12` | `MIT OR Apache-2.0` | `project-r-backend` |
| `dashmap` | `6.1` | `MIT` | `project-r-backend` |
| `eframe` | `0.29` | `MIT OR Apache-2.0` | `project-r-launcher` |
| `futures-util` | `0.3` | `MIT OR Apache-2.0` | `project-r-backend`, `project-r-discord` |
| `image` | `0.25` | `MIT OR Apache-2.0` | `project-r-discord` |
| `imageproc` | `0.25` | `MIT` | `project-r-discord` |
| `quick-xml` | `0.36` | `MIT` | `project-r-backend` |
| `redb` | `2.1` | `MIT OR Apache-2.0` | `project-r-backend` |
| `reqwest` | `0.12` | `MIT OR Apache-2.0` | `project-r-discord` |
| `retour` | `0.3` | `MIT` | `project-r-hook` (Windows target) |
| `scraper` | `0.20` | `ISC` | `project-r-discord` |
| `serde` | `1.0` | `MIT OR Apache-2.0` | All Rust members |
| `serde_json` | `1.0` | `MIT OR Apache-2.0` | All Rust members |
| `tokio` | `1.40` | `MIT` | `project-r-backend`, `project-r-discord` |
| `tokio-tungstenite` | `0.24` | `MIT` | `project-r-backend`, `project-r-discord` |
| `toml` | `0.8` | `MIT OR Apache-2.0` | `project-r-shared` |
| `tower-http` | `0.5` | `MIT` | `project-r-backend` |
| `ureq` | `2.12` | `MIT OR Apache-2.0` | `project-r-backend`, `project-r-launcher` |
| `tracing` | `0.1` | `MIT` | `project-r-backend` |
| `tracing-subscriber` | `0.3` | `MIT` | `project-r-backend` |
| `uuid` | `1.10` | `Apache-2.0 OR MIT` | `project-r-shared`, `project-r-backend` |
| `windows` | `0.58` | `MIT OR Apache-2.0` | `project-r-hook`, `project-r-launcher` (Windows target) |

> **License Metadata Notice:** Root `Cargo.toml` currently declares `license = "Apache-2.0"`, whereas the repository `LICENSE` file is **MIT**. Maintainers should align `Cargo.toml` (`license = "MIT"`) or document dual licensing (`MIT OR Apache-2.0`) prior to publishing crate artifacts.

---

## 3. .NET Backporter (`project-r-backporter/project-r-backporter.csproj`)

| Package | Version | SPDX License | Upstream |
| :--- | :--- | :--- | :--- |
| `CUE4Parse` | `1.2.*` | `Apache-2.0` | FabianFG & CUE4Parse contributors |
| `UAssetAPI` | `1.1.0` | `MIT` | atenfyr & UAssetAPI contributors |

---

## 4. C++ Module (`project-r-gameserver/project-r-gameserver.vcxproj`)

No third-party external libraries are declared; only standard Windows SDK libraries (`winhttp.lib`, `ws2_32.lib`) and standard C++20 headers are linked at build time.

---

## 5. External Metadata Services (Runtime Only, Not Bundled)

- **`fortnite-api.com`** (runtime cosmetic metadata, variants/styles, LEGO/Fall Guys channels, instruments, Jam Tracks, vehicles and icons cached locally in gitignored `./cache/cosmetics/`; subject to the provider's own terms and rate limits).
- **`fortnite.gg`** (runtime public `/api/items.json` and `/api/bundles.json` metadata, item IDs, sprites and item images for sprite fallback; subject to the provider's own terms and rate limits).
- **`fortforge.co.uk`** (runtime read-only build catalog API via `FORTFORGE_API_BASE`; optional partner endpoints use a user-supplied `FORTFORGE_API_KEY` that is never committed or embedded; see https://fortforge.co.uk).
- **`discord.com`** (optional OAuth2 & Discord Bot Gateway integration via user-supplied credentials stored in environment variables).
- **Google Fonts** (`fonts.googleapis.com` / `fonts.gstatic.com`, webfont delivery in `index.html`; fonts remain under their respective SIL OFL / Apache licenses).
