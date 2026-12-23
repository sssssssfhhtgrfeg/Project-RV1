# Project R — Xbox Dev Mode Guide (Xbox One / Xbox Series X|S)

This guide connects an Xbox console in Developer Mode to a Project R backend on
your private LAN. It covers DNS redirection and the local Root CA. Project R
uses cross-platform anti-cheat that never blocks Xbox hardware or Dev Mode. It
does not include a UWP game package; the console still runs its own UWP/GDK
client.

## What you need

- Xbox One or Xbox Series X|S with Developer Mode active, on the same LAN as the
  Project R host PC.
- The Project R host PC with `ProjectR-Backend.exe`, `ProjectR.toml`, and this
  bundle's `bridge-config.toml`.
- File contents of this bundle: `ProjectR_RootCA.crt`, `hosts.txt`,
  `connection-plan.json`, `DEV-MODE-GUIDE.md`.

## 1. Start the backend with the LAN bridge

1. Set `lan_ip` in `bridge-config.toml` to the LAN IPv4 address of the host PC
   (for example `192.168.1.50`). The packaging script already fills this in when
   `PROJECTR_LAN_IP` was set.
2. Merge the `[bridge]` section from `bridge-config.toml` into `ProjectR.toml`
   (or keep it in the config the backend reads).
3. On the host, build the Rust backend and run it (`ProjectR-Backend.exe`).
   The bridge listens on:
   - UDP 53 — DNS (Epic hostnames go to the LAN IP, all other queries go to
     `upstream_dns`).
   - TCP 80 — plain HTTP proxy/forwarder to the backend.
   - TCP 443 — TLS termination with a leaf certificate signed by
     `ProjectR_RootCA.crt`.
   Binding ports 53/80/443 needs Administrator rights on Windows. If another
   DNS service uses port 53, change `dns_port` and redirect port 53 on the
   router or host firewall instead.
4. Allow the following through Windows Firewall on the private network:
   UDP 53, TCP 80, TCP 443, TCP 3551, TCP 3552, UDP 7777 and up.

## 2. Install the Root CA on the Xbox

1. Copy `ProjectR_RootCA.crt` to the console (Dev Mode file explorer or
   Windows Device Portal).
2. Install and trust it as a trusted root certificate authority in the Dev Mode
   environment / certificate store used by the UWP client.
   The exact menu name changes between Dev Mode builds; look for
   "Certificates" or "Trusted Root CAs" in the Device Portal or in the Dev Mode
   tools.
3. If the certificate is not trusted, HTTPS requests to the bridge fail. The
   bridge still sees the TLS ClientHello but the console rejects the leaf
   certificate.

Keep `ProjectR_RootCA.key` only on the host. It is never included in bundles.

## 3. Point the console DNS at the host

1. Open the Xbox network settings.
2. Change DNS settings to Manual.
3. Set the Primary IPv4 DNS to the host IP (`lan_ip`). Keep the gateway and
   subnet mask from DHCP.
4. Run the Xbox network test. The console should still reach the internet,
   because the bridge forwards non-Epic DNS queries to `upstream_dns`.

Epic hostnames redirected to the host (see `hosts.txt` and
`connection-plan.json`): `*.ol.epicgames.com`, `*.epicgames.dev`,
`*.epicgames.com`, `*.fortnite.com`, `*.unrealengine.com`.

## 4. Verify from a PC on the same LAN

```sh
# DNS override check (replace 192.168.1.50 with your host IP)
dig @192.168.1.50 fortnite-public-service-prod11.ol.epicgames.com

# HTTPS through the bridge, trusting the local Root CA, backend on the host
curl --cacert ProjectR_RootCA.crt \
  --resolve fortnite-public-service-prod11.ol.epicgames.com:443:192.168.1.50 \
  https://fortnite-public-service-prod11.ol.epicgames.com/health
```

A `200` response with the backend health JSON means the DNS and TLS bridge is
working.

## 5. Anti-cheat on Xbox

Project R has cross-platform anti-cheat enabled by default. Xbox User-Agents
(`Xbox`, `UWP`, `GDK`, `Xbox One`, `Xbox Series`) are never blocked for being
Xbox or Dev Mode. Consoles use heartbeat mode:

- Signed session tokens (HMAC-SHA256) plus server-side movement, fire-rate,
  packet, and inventory checks. No PE module scan or module list is required.
- No automatic block for hardware, firmware, Dev Mode, or Microsoft libraries.
- Manual moderation bans, crash reports, heartbeats, and suspicion scores are
  visible in the admin dashboard at `http://127.0.0.1:3553/admin` (token from
  `PROJECTR_ADMIN_TOKEN`).
- Rules live in `projectr_anticheat.toml`; disable with `enabled = false` or
  `PROJECTR_ANTICHEAT_ENABLED=0`. Live enforcement on a physical Xbox is not
  tested yet.

## Limits

- This bundle contains network configuration, the Root CA, and instructions. It
  does not include a compiled UWP package or any Xbox system files.
- Real console testing was not possible in the build environment. Validate DNS,
  TLS, and Dev Mode certificate trust on your own console before reporting bugs.
- The bridge handles HTTP/1.1 API traffic. WebSocket XMPP traffic uses port 3552
  and is not terminated by the HTTPS bridge.
