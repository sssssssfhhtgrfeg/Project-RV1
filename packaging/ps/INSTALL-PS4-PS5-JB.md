# Project R — PS4 (Orbis) / PS5 (Prospero) Jailbroken Setup

This bundle connects a jailbroken PS4 or PS5 on your LAN to a Project R backend.
It ships a Root CA, DNS/proxy configuration, and a URL redirector payload.

## Bundle contents

- `ProjectR_RootCA.crt` — local Root CA used by the LAN bridge.
- `ps-proxy.json` — LAN IP, DNS port, HTTP/HTTPS ports, and the Epic DNS
  override list.
- `hosts.txt` — same Epic hostnames as hosts-file lines.
- `payload/url_redirector.elf` — payload binary.
- `payload/url_redirector.c` — payload source.
- `payload/build_payload.sh` — build script.
- `connection-plan.json` — full connection plan.
- `INSTALL-PS4-PS5-JB.md` — this file.

## Important: what the payload is

Read this before running `payload/url_redirector.elf`.

- The redirector is a **reference implementation** of the URL rewrite logic
  (`redirect_url`). It contains no exploit code and no firmware offsets.
- On this build host there is no Orbis/Prospero SDK, so
  `build_payload.sh` compiles a **host/reference ELF**. It runs on a PC and
  passes `--selftest`. It is not a PS4/PS5 executable.
- To build a real console payload, run `payload/build_payload.sh` on a machine
  with a matching homebrew toolchain (`PS4_PAYLOAD_TOOLCHAIN` /
  `PS5_PAYLOAD_TOOLCHAIN`, `orbis-clang`, or `prospero-clang`). Device-specific
  DNS/TLS hooks depend on your firmware and existing homebrew loader.
- Real console testing was not possible in this repository's build environment.

## 1. Host side (PC or Mac on the same LAN)

1. Set the host LAN IP, for example `192.168.1.50`.
2. Start `ProjectR-Backend` with the LAN bridge enabled. Bridge settings:
   - DNS: UDP 53
   - HTTP: TCP 80
   - HTTPS: TCP 443 (TLS terminated with a leaf signed by `ProjectR_RootCA.crt`)
   - Upstream DNS: `1.1.1.1:53`
   See `connection-plan.json` for the exact ports and overrides.
3. Allow UDP 53 and TCP 80/443 through the host firewall on the private network.
4. Keep `ProjectR_RootCA.key` on the host only.

## 2. Console network settings

Choose one of these paths:

**DNS redirect**
1. Set the console DNS to Manual and enter the host IP as Primary DNS.
2. The bridge answers Epic hostnames with the host IP and forwards all other
   queries upstream, so PSN/network tests still work.

**HTTP proxy**
1. Set the console HTTP proxy to `<host-ip>:80`.
2. HTTPS requests sent through `CONNECT` are terminated by the bridge with a
   certificate signed by `ProjectR_RootCA.crt`.

## 3. Trust the Root CA

1. Install `ProjectR_RootCA.crt` in the trust store used by the redirector
   payload or the console network stack.
2. Without a trusted Root CA, TLS requests to the bridge fail certificate
   validation.

## 4. Run the URL redirector

1. Copy `payload/url_redirector.cfg` (create it) with one line:
   `backend=192.168.1.50:3551`
2. Load `payload/url_redirector.elf` with your homebrew payload loader. Use a
   build made for your console if the bundled ELF is the host reference build.
3. The redirector rewrites Epic URLs (`*.ol.epicgames.com`, `*.epicgames.dev`,
   `*.epicgames.com`, `*.fortnite.com`) to `http://192.168.1.50:3551/...`.
4. Validate the rewrite logic on a PC at any time:

```sh
gcc -O2 -Wall -Wextra -o url_redirector.elf payload/url_redirector.c
./url_redirector.elf --selftest
./url_redirector.elf --rewrite "https://fortnite-public-service-prod11.ol.epicgames.com/fortnite/api/versioncheck" 192.168.1.50:3551
```

## 5. Anti-cheat on PS4/PS5

Project R has cross-platform anti-cheat enabled by default. PlayStation
User-Agents (`PlayStation`, `PS4`, `PS5`, `Orbis`, `Prospero`, `libhttp`) are
never blocked for being PlayStation or jailbroken. Consoles use heartbeat mode:

- Signed session tokens (HMAC-SHA256) plus server-side movement, fire-rate,
  packet, and inventory checks. No PE module scan or module list is required.
- No automatic block for hardware, firmware, jailbreak, or Sony libraries.
- PS4/PS5 players use the same matchmaking, party, and custom match services
  as PC, Mac, Linux, and Xbox players. Manual moderation bans, crash reports,
  heartbeats, and suspicion scores are in the admin dashboard.
- Rules live in `projectr_anticheat.toml`; disable with `enabled = false` or
  `PROJECTR_ANTICHEAT_ENABLED=0`. Live enforcement on a physical PS4/PS5 is not
  tested yet.

## Limits

- PSN account sign-in and Epic online services are not bypassed here; this
  stack serves local/private-LAN sessions only.
- Firmware-specific payloads, TLS patch offsets, and trust-store internals
  change between PS4 and PS5 firmware versions. Always match the payload to
  your firmware and SDK.
