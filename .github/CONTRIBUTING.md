# Contributing to Project R

Thank you for your interest in contributing! This project is strictly **non-commercial, open-source, and educational**. Please read [`DISCLAIMER.md`](../DISCLAIMER.md) and these rules before submitting a pull request.

---

## 1. Contributor IP Protection & Developer Certificate of Origin (DCO)

Every contributor must certify that their contribution complies with the following **Developer Certificate of Origin (DCO) and MIT License Grant**. By submitting a pull request, commit, or patch, you certify that:

1. **100% Original Work:** The contribution was created in full by you (or you have explicit rights to submit it under an MIT-compatible license) and contains **zero leaked code, decompiled proprietary source, or copyrighted game assets**.
2. **No Proprietary Assets or Secrets:** Your contribution does **not** include binaries (`.exe`, `.dll`, `.pak`, `.utoc`, `.ucas`, `.sig`, `.bin`, `.iso`), cached game icons/images, API keys, OAuth secrets, Discord bot tokens, or private encryption keys.
3. **Non-Commercial & ToS Compliance:** Your contribution does not introduce paywalls, monetization, piracy tooling, or functionality intended to connect to, disrupt, or evade protections on live commercial servers or anti-cheat systems.
4. **MIT License Grant:** You irrevocably agree that your contribution is licensed under the repository's [`MIT License`](../LICENSE).
5. **Public Record:** You understand and agree that this project and your contribution are public and that a record of the contribution (including the sign-off identity) is maintained indefinitely.

### Sign-Off Requirement

Please sign off your commits using `git commit -s` (adding a `Signed-off-by:` trailer):

```text
Signed-off-by: Your Name <your-email@example.com>
```

---

## 2. Code & Hygiene Expectations

- Keep changes minimal, readable, and strictly scoped to the issue or feature.
- Do not commit `node_modules/`, `target/`, `bin/`, `obj/`, `dist/`, `cache/`, `ProjectR_Data/`, or `.env*` files.
- Never hardcode credentials, admin secrets, webhook URLs, Discord tokens, or personal OAuth client IDs in source code; use environment variables and document placeholders in `.env.example`.
- Update [`THIRD_PARTY_NOTICES.md`](../THIRD_PARTY_NOTICES.md) whenever adding, upgrading, or removing a dependency in `package.json`, `Cargo.toml`, or `.csproj`.
- Prefer neutral, generic naming in comments, logs, and UI copy where specific brand trademarks are unnecessary.

---

## 3. Prohibited Contributions

Pull requests containing any of the following will be **closed immediately without merge**:

- Copyrighted game files, asset packs, cosmetic textures, audio, or download links.
- Hardcoded decryption/AES keys or instructions for obtaining pirated software.
- Code targeting live commercial game servers, online matchmaking, or live anti-cheat systems.
- Commercial monetization, ads, telemetry/tracking, or closed-source paywall hooks.

---

## 4. Verification Before Opening a PR

- **Web Portal (TypeScript / Vite):**
  ```bash
  npm run lint
  npm run build
  ```
- **Rust Workspace** *(when Rust toolchain is installed)*:
  ```bash
  cargo check --workspace
  ```
