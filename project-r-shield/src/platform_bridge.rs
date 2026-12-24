//! Multi-platform connection and routing layer.
//!
//! * Builds per-platform connection plans (PC/handhelds, virtual machines,
//!   Linux/Steam Deck, Apple Silicon CrossOver/GPTK, Xbox Dev Mode, PS4/PS5 JB,
//!   iOS, Android).
//! * Generates and serves a local Root CA (`ProjectR_RootCA.crt`) and leaf certs.
//! * Runs a DNS override server for `*.ol.epicgames.com` / `*.epicgames.dev`
//!   and a plain HTTP + TLS-terminating reverse proxy that forwards Epic API
//!   traffic to the local Rust backend.

use crate::platform::Platform;
use rcgen::{
    BasicConstraints, CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, IsCa,
    KeyPair, KeyUsagePurpose,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::server::{ClientHello, ResolvesServerCert};
use rustls::sign::CertifiedKey;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::task::JoinHandle;
use tokio_rustls::LazyConfigAcceptor;

/// Concrete Epic host names written into hosts files. DNS matches the whole
/// suffix list below, so subdomains not listed here still resolve locally.
pub const EPIC_HOSTS: &[&str] = &[
    "ol.epicgames.com",
    "epicgames.dev",
    "epicgames.com",
    "fortnite.com",
    "lightswitch.ol.epicgames.com",
    "account-public-service-prod03.ol.epicgames.com",
    "fortnite-public-service-prod11.ol.epicgames.com",
    "friends-public-service-prod06.ol.epicgames.com",
    "party-public-service-prod02.ol.epicgames.com",
    "matchmaking-public-service-prod19.ol.epicgames.com",
    "dataservice-public-service-live.ol.epicgames.com",
    "content-service-live.ol.epicgames.com",
    "launcher-public-service-prod06.ol.epicgames.com",
    "presence-public-service-prod06.ol.epicgames.com",
    "stats-public-service-prod03.ol.epicgames.com",
    "xmpp-service-prod.ol.epicgames.com",
];

pub const ROOT_CA_FILE: &str = "ProjectR_RootCA.crt";
const ROOT_CA_KEY_FILE: &str = "ProjectR_RootCA.key";

/// True for Epic domains that the DNS/HTTPS bridge intercepts.
pub fn is_epic_host(host: &str) -> bool {
    let h = host.trim().trim_end_matches('.').to_ascii_lowercase();
    const SUFFIXES: &[&str] = &[
        "ol.epicgames.com",
        "epicgames.dev",
        "epicgames.com",
        "epicgames.net",
        "fortnite.com",
        "unrealengine.com",
    ];
    SUFFIXES
        .iter()
        .any(|suffix| h == *suffix || h.ends_with(&format!(".{suffix}")))
}

pub fn hosts_file_lines(ip: &str) -> Vec<String> {
    EPIC_HOSTS
        .iter()
        .map(|host| format!("{ip}\t{host}"))
        .collect()
}

// ---------------------------------------------------------------------------
// Connection plans
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DnsOverride {
    pub host: String,
    pub ip: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionPlan {
    pub target: String,
    pub title: String,
    pub platform: String,
    pub mode: String,
    pub transport: String,
    pub backend_base: String,
    pub xmpp_ws: String,
    pub admin_url: String,
    pub game_server_udp: String,
    pub dns_overrides: Vec<DnsOverride>,
    pub hosts_lines: Vec<String>,
    pub root_ca_file: String,
    pub environment: BTreeMap<String, String>,
    pub launch_args: Vec<String>,
    pub steps: Vec<String>,
}

/// Normalize user-facing platform keys to the bridge targets.
pub fn normalize_target(raw: &str) -> Result<&'static str, String> {
    let s = raw.trim().to_ascii_lowercase().replace(['-', ' '], "_");
    match s.as_str() {
        "windows" | "windows_pc" | "pc" | "handheld" | "windows_handheld" | "windows_pc_handheld"
        | "rog_ally" | "legion_go" | "msi_claw" => Ok("windows_pc_handheld"),
        "vm" | "virtual_machine" | "virtualmachine" | "virtual" | "vmware" | "virtualbox"
        | "hyperv" | "hyper_v" | "qemu" | "kvm" | "proxmox" | "parallels" | "cloud_vm"
        | "guest_vm" => Ok("virtual_machine"),
        "linux" | "linux_steam_deck" | "steam_deck" | "steamdeck" | "proton" | "wine" => Ok("linux_steam_deck"),
        "mac" | "macos" | "apple_silicon" | "mac_apple_silicon" | "mac_intel" | "apple_intel"
        | "intel" | "m6" | "crossover" | "gptk" => Ok("mac_apple_silicon"),
        "xbox" | "xbox_dev_mode" | "xbox_one" | "xbox_series" => Ok("xbox_dev_mode"),
        "ps4" | "ps5" | "ps4_ps5" | "ps4_ps5_jb" | "playstation" | "orbis" | "prospero" => Ok("ps4_ps5_jb"),
        "ios" | "ios_ipa" | "ios_s3" | "ios_ch1_s3" | "ios_chapter1_s3" | "iphone" | "ipad" => Ok("ios"),
        "android" | "android_apk" | "apk" => Ok("android"),
        _ => Err(format!(
            "Unknown platform '{raw}'. Use windows_pc_handheld, virtual_machine, linux_steam_deck, mac_apple_silicon, xbox_dev_mode, ps4_ps5_jb, ios, or android."
        )),
    }
}

/// Build a complete connection plan for one target platform.
pub fn build_connection_plan(
    target: &str,
    backend_host: &str,
    http_port: u16,
    xmpp_port: u16,
    admin_port: u16,
    udp_port: u16,
    lan_ip: &str,
) -> Result<ConnectionPlan, String> {
    let normalized = normalize_target(target)?;
    let host = backend_host.trim();
    if host.is_empty() {
        return Err("backend_host must not be empty.".to_string());
    }
    let lan = if lan_ip.trim().is_empty() {
        "127.0.0.1"
    } else {
        lan_ip.trim()
    };
    let backend_base = format!("http://{host}:{http_port}");
    let xmpp_ws = format!("ws://{host}:{xmpp_port}");
    let admin_url = format!("http://{host}:{admin_port}");
    let game_server_udp = format!("{host}:{udp_port}");
    let mut env = BTreeMap::new();
    let mut launch_args = vec![
        "-epicapp=Fortnite".to_string(),
        "-epicenv=Prod".to_string(),
        "-epicportal".to_string(),
        "-skippatchcheck".to_string(),
        "-NOSSLPINNING".to_string(),
        "-saveddirsuffix=ProjectR".to_string(),
        format!("-projectr-backend={backend_base}"),
    ];
    let dns_overrides: Vec<DnsOverride> = if matches!(
        normalized,
        "xbox_dev_mode" | "ps4_ps5_jb" | "ios" | "android"
    ) {
        EPIC_HOSTS
            .iter()
            .map(|h| DnsOverride {
                host: (*h).to_string(),
                ip: lan.to_string(),
            })
            .collect()
    } else {
        Vec::new()
    };
    let hosts_lines = if dns_overrides.is_empty() {
        Vec::new()
    } else {
        hosts_file_lines(lan)
    };

    let (title, platform, mode, transport, steps) = match normalized {
        "windows_pc_handheld" => {
            env.insert("PROJECTR_PLATFORM".into(), "windows_pc".into());
            env.insert("PROJECTR_BACKEND_URL".into(), backend_base.clone());
            (
                "Project R — Windows PC & Handheld".to_string(),
                Platform::WindowsPc.id().to_string(),
                "pc".to_string(),
                "native_dll".to_string(),
                vec![
                    "Extract the bundle and run ProjectR-Launcher.exe.".to_string(),
                    "The launcher starts ProjectR-Backend, injects ProjectR_Hook.dll and ProjectR_GS.dll.".to_string(),
                    "Keep port 3551 (HTTP), 3552 (XMPP), 3553 (admin) and UDP 7777 on loopback or private LAN.".to_string(),
                ],
            )
        }
        "virtual_machine" => {
            env.insert("PROJECTR_PLATFORM".into(), "virtual_machine".into());
            env.insert("PROJECTR_BACKEND_URL".into(), backend_base.clone());
            env.insert("PROJECTR_PERF_PROFILE".into(), "vm".into());
            (
                "Project R — Virtual Machine (VMware / VirtualBox / Hyper-V / KVM / QEMU / Proxmox / Parallels)".to_string(),
                Platform::VirtualMachine.id().to_string(),
                "pc".to_string(),
                "native_dll_vm".to_string(),
                vec![
                    "Extract the bundle inside the VM and run ProjectR-Launcher.exe.".to_string(),
                    "Select Virtual Machine as the target device, then click Prepare & Clone Client. The VM profile uses DX11, 720p, dynamic resolution and a 45 Hz server tick.".to_string(),
                    "Keep ports 3551/3552/3553 and UDP 7777 on loopback. For host-to-VM play, use a bridged or host-only adapter with a private LAN IP.".to_string(),
                    "Anti-cheat never blocks a VM or hypervisor; only cheat signals are flagged. Give the VM 3D acceleration and at least 4 GB RAM.".to_string(),
                ],
            )
        }
        "linux_steam_deck" => {
            env.insert(
                "WINEDLLOVERRIDES".into(),
                "ProjectR_Hook,ProjectR_GS=n,b;d3d11,dxgi=n,b;winegstreamer=n,b".to_string(),
            );
            env.insert("PROJECTR_PLATFORM".into(), "linux_steam_deck".to_string());
            env.insert("PROJECTR_BACKEND_URL".into(), backend_base.clone());
            env.insert("PROTON_LOG".into(), "0".to_string());
            (
                "Project R — Linux & Steam Deck (Proton/Wine)".to_string(),
                Platform::Linux.id().to_string(),
                "pc".to_string(),
                "proton_wine".to_string(),
                vec![
                    "Extract the bundle and run ./launch-steamdeck.sh.".to_string(),
                    "For Steam: add launch option WINEDLLOVERRIDES=\"ProjectR_Hook,ProjectR_GS=n,b;d3d11,dxgi=n,b\" %command%.".to_string(),
                    "Anti-cheat never blocks Linux, Proton, Wine, DXVK, VKD3D or gamescope; only cheat signals are flagged.".to_string(),
                ],
            )
        }
        "mac_apple_silicon" => {
            env.insert(
                "WINEDLLOVERRIDES".into(),
                "ProjectR_Hook,ProjectR_GS=n,b;d3d11,dxgi=n,b".to_string(),
            );
            env.insert("PROJECTR_PLATFORM".into(), "mac_apple_silicon".to_string());
            env.insert("PROJECTR_BACKEND_URL".into(), backend_base.clone());
            env.insert("CX_BOTTLE".into(), "ProjectR".to_string());
            (
                "Project R — Mac, Apple Silicon M1–M6+ and Intel (CrossOver / GPTK / Rosetta 2)"
                    .to_string(),
                Platform::MacAppleSilicon.id().to_string(),
                "pc".to_string(),
                "crossover_gptk".to_string(),
                vec![
                    "Extract the bundle and run ./patch-crossover-bottle.sh to set bottle env and trust the Root CA.".to_string(),
                    "Launch through ./launch-crossover.sh (uses CrossOver, GPTK or Rosetta 2 game binary).".to_string(),
                    "Anti-cheat never blocks macOS, CrossOver, GPTK, libMoltenVK, D3DMetal, wine64-preloader or Rosetta; only cheat signals are flagged.".to_string(),
                ],
            )
        }
        "xbox_dev_mode" => {
            env.insert("PROJECTR_BRIDGE_MODE".into(), "console".to_string());
            env.insert("PROJECTR_BRIDGE_DNS".into(), format!("{lan}:53"));
            launch_args.push(format!("-projectr-bridge={lan}"));
            (
                "Project R — Xbox One / Series X|S (Dev Mode UWP/GDK)".to_string(),
                Platform::XboxSeries.id().to_string(),
                "console".to_string(),
                "dns_https_bridge".to_string(),
                vec![
                    "Enable Xbox Dev Mode and pair the console in Windows Device Portal.".to_string(),
                    "Install ProjectR_RootCA.crt in the Dev Mode certificate store or the console browser/trust store.".to_string(),
                    format!("Set the console DNS to {lan} and keep the LAN gateway unchanged."),
                    "Start the LAN/HTTPS bridge (backend bridge.enabled=true or ProjectR-Shield bridge) so *.ol.epicgames.com and *.epicgames.dev resolve to the backend.".to_string(),
                    "Use the Dev Mode guide in DEV-MODE-GUIDE.md to deploy the UWP package. Anti-cheat never blocks Xbox/UWP/GDK clients; only cheat signals are flagged.".to_string(),
                ],
            )
        }
        "ps4_ps5_jb" => {
            env.insert("PROJECTR_BRIDGE_MODE".into(), "console".to_string());
            launch_args.push(format!("-projectr-bridge={lan}"));
            (
                "Project R — PS4 (Orbis) / PS5 (Prospero) Jailbroken".to_string(),
                Platform::Ps5.id().to_string(),
                "console".to_string(),
                "proxy_dns_payload".to_string(),
                vec![
                    "Run the Orbis/Prospero URL redirector payload (payload/url_redirector.elf) with the backend host.".to_string(),
                    format!("Set console DNS to {lan} or HTTP proxy to {lan}:{http_port}."),
                    "Install ProjectR_RootCA.crt into the custom trust store used by the redirector payload.".to_string(),
                    "Start the LAN/HTTPS bridge. Anti-cheat never blocks PS4/PS5 clients; only cheat signals are flagged.".to_string(),
                ],
            )
        }
        "ios" => {
            env.insert("PROJECTR_BRIDGE_MODE".into(), "mobile".to_string());
            env.insert("PROJECTR_BRIDGE_DNS".into(), format!("{lan}:53"));
            env.insert("PROJECTR_PLATFORM".into(), "ios".to_string());
            launch_args.push(format!("-projectr-bridge={lan}"));
            (
                "Project R — iOS (iPhone / iPad, any supported build)".to_string(),
                Platform::Ios.id().to_string(),
                "console".to_string(),
                "wifi_proxy_ipa".to_string(),
                vec![
                    "Patch your decrypted .ipa with patch_ios_ipa.py (adds ue4commandline.txt offline flags) and sign it with your own certificate.".to_string(),
                    "Install ProjectR_RootCA.crt on the device (Settings > General > VPN & Device Management, then Certificate Trust Settings).".to_string(),
                    format!("Set the iPhone/iPad Wi-Fi proxy or DNS to {lan} so Epic domains reach the LAN/HTTPS bridge."),
                    "Install with Sideloadly, AltStore, SideStore, the OTA manifest.plist, or ideviceinstaller; see INSTALL-IOS.md.".to_string(),
                    "Anti-cheat never blocks iOS clients; the backend accepts the local session and only cheat signals are flagged.".to_string(),
                ],
            )
        }
        "android" => {
            env.insert("PROJECTR_BRIDGE_MODE".into(), "mobile".to_string());
            env.insert("PROJECTR_BRIDGE_DNS".into(), format!("{lan}:53"));
            env.insert("PROJECTR_PLATFORM".into(), "android".to_string());
            launch_args.push(format!("-projectr-bridge={lan}"));
            (
                "Project R — Android (Phone / Tablet / Chromebook, any supported build)".to_string(),
                Platform::Android.id().to_string(),
                "console".to_string(),
                "wifi_proxy_apk".to_string(),
                vec![
                    "Patch your Fortnite Android .apk with patch_android_apk.py (writes assets/UE4CommandLine.txt) for your build version.".to_string(),
                    "Align and re-sign the APK with your own key (zipalign + apksigner), then uninstall the old app and install the patched one.".to_string(),
                    format!("Install ProjectR_RootCA.crt as a user CA on Android, or use a proxy/DNS app that points Epic domains at {lan} (Wi-Fi or private Tailscale)."),
                    "Start the LAN/HTTPS bridge and open Fortnite while the phone stays on the same Wi-Fi or Tailscale network; see INSTALL-ANDROID.md.".to_string(),
                    "Anti-cheat never blocks Android or Chromebook clients; the backend accepts the local session and only cheat signals are flagged.".to_string(),
                ],
            )
        }
        _ => unreachable!(),
    };

    Ok(ConnectionPlan {
        target: normalized.to_string(),
        title,
        platform,
        mode,
        transport,
        backend_base,
        xmpp_ws,
        admin_url,
        game_server_udp,
        dns_overrides,
        hosts_lines,
        root_ca_file: ROOT_CA_FILE.to_string(),
        environment: env,
        launch_args,
        steps,
    })
}

// ---------------------------------------------------------------------------
// Root CA + leaf certificates (rcgen + rustls ring provider)
// ---------------------------------------------------------------------------

pub struct CertAuthority {
    cert_dir: PathBuf,
    ca_pem: String,
    issuer: Mutex<(rcgen::Certificate, KeyPair)>,
    leaf_cache: Mutex<HashMap<String, Arc<CertifiedKey>>>,
}

impl std::fmt::Debug for CertAuthority {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CertAuthority")
            .field("cert_dir", &self.cert_dir)
            .finish()
    }
}

impl CertAuthority {
    /// Load `ProjectR_RootCA.crt` + key from `cert_dir`, or create them.
    pub fn load_or_create(cert_dir: impl AsRef<Path>) -> Result<Arc<Self>, String> {
        let dir = cert_dir.as_ref().to_path_buf();
        fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
        let cert_path = dir.join(ROOT_CA_FILE);
        let key_path = dir.join(ROOT_CA_KEY_FILE);
        let (ca_pem, cert, key) = if cert_path.exists() && key_path.exists() {
            let pem = fs::read_to_string(&cert_path).map_err(|e| format!("read Root CA: {e}"))?;
            let key_pem =
                fs::read_to_string(&key_path).map_err(|e| format!("read Root CA key: {e}"))?;
            let params = CertificateParams::from_ca_cert_pem(&pem)
                .map_err(|e| format!("parse Root CA: {e}"))?;
            let key = KeyPair::from_pem(&key_pem).map_err(|e| format!("parse Root CA key: {e}"))?;
            let cert = params
                .self_signed(&key)
                .map_err(|e| format!("rebuild Root CA: {e}"))?;
            (pem, cert, key)
        } else {
            let key = KeyPair::generate().map_err(|e| format!("generate Root CA key: {e}"))?;
            let mut params =
                CertificateParams::new(Vec::<String>::new()).map_err(|e| e.to_string())?;
            let mut dn = DistinguishedName::new();
            dn.push(DnType::CommonName, "ProjectR Local Root CA");
            dn.push(DnType::OrganizationName, "Project R");
            params.distinguished_name = dn;
            params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
            params.key_usages = vec![
                KeyUsagePurpose::KeyCertSign,
                KeyUsagePurpose::DigitalSignature,
                KeyUsagePurpose::CrlSign,
            ];
            let cert = params
                .self_signed(&key)
                .map_err(|e| format!("sign Root CA: {e}"))?;
            let pem = cert.pem();
            let key_pem = key.serialize_pem();
            fs::write(&cert_path, &pem)
                .map_err(|e| format!("write {}: {e}", cert_path.display()))?;
            fs::write(&key_path, &key_pem)
                .map_err(|e| format!("write {}: {e}", key_path.display()))?;
            (pem, cert, key)
        };
        Ok(Arc::new(Self {
            cert_dir: dir,
            ca_pem,
            issuer: Mutex::new((cert, key)),
            leaf_cache: Mutex::new(HashMap::new()),
        }))
    }

    pub fn cert_dir(&self) -> &Path {
        &self.cert_dir
    }

    pub fn root_ca_pem(&self) -> &str {
        &self.ca_pem
    }

    /// Issue (and cache) a server certificate for one SNI host name.
    pub fn leaf_for(&self, host: &str) -> Result<Arc<CertifiedKey>, String> {
        let sni = host.trim().trim_end_matches('.').to_ascii_lowercase();
        let sni = if sni.is_empty() {
            "projectr.local".to_string()
        } else {
            sni
        };
        if let Some(found) = self.leaf_cache.lock().unwrap().get(&sni) {
            return Ok(found.clone());
        }
        let key = KeyPair::generate().map_err(|e| format!("leaf key: {e}"))?;
        let mut sans: Vec<String> = vec![
            sni.clone(),
            "localhost".to_string(),
            "*.ol.epicgames.com".to_string(),
            "*.epicgames.dev".to_string(),
            "*.epicgames.com".to_string(),
            "*.fortnite.com".to_string(),
        ];
        if let Some((first, _)) = sni.split_once('.') {
            sans.push(format!("*.{first}"));
        }
        let mut params = CertificateParams::new(sans).map_err(|e| format!("leaf params: {e}"))?;
        let mut dn = DistinguishedName::new();
        dn.push(DnType::CommonName, sni.clone());
        dn.push(DnType::OrganizationName, "Project R");
        params.distinguished_name = dn;
        params.key_usages = vec![
            KeyUsagePurpose::DigitalSignature,
            KeyUsagePurpose::KeyEncipherment,
        ];
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        let cert = {
            let guard = self
                .issuer
                .lock()
                .map_err(|_| "Root CA lock poisoned".to_string())?;
            params
                .signed_by(&key, &guard.0, &guard.1)
                .map_err(|e| format!("leaf sign: {e}"))?
        };
        let cert_der = CertificateDer::from(cert.der().to_vec());
        let key_der = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der()));
        let signing_key = rustls::crypto::ring::sign::any_supported_type(&key_der)
            .map_err(|e| format!("leaf signing key: {e}"))?;
        let certified = Arc::new(CertifiedKey::new(vec![cert_der], signing_key));
        self.leaf_cache
            .lock()
            .unwrap()
            .insert(sni, certified.clone());
        Ok(certified)
    }
}

struct CaCertResolver {
    ca: Arc<CertAuthority>,
}

impl std::fmt::Debug for CaCertResolver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CaCertResolver")
    }
}

impl ResolvesServerCert for CaCertResolver {
    fn resolve(&self, hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        let sni = hello.server_name().unwrap_or("projectr.local");
        match self.ca.leaf_for(sni) {
            Ok(key) => Some(key),
            Err(err) => {
                tracing::warn!("[ProjectR-Bridge] leaf cert for {sni} failed: {err}");
                None
            }
        }
    }
}

#[allow(deprecated)] // rustls ring provider is pinned by the workspace rustls version.
pub fn build_tls_server_config(
    ca: Arc<CertAuthority>,
) -> Result<Arc<rustls::ServerConfig>, String> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("TLS versions: {e}"))?
        .with_no_client_auth()
        .with_cert_resolver(Arc::new(CaCertResolver { ca }));
    Ok(Arc::new(config))
}

// ---------------------------------------------------------------------------
// DNS server helpers
// ---------------------------------------------------------------------------

/// Parse a DNS question: returns (lowercase name, qtype, qclass, offset after question).
pub fn parse_dns_question(packet: &[u8]) -> Option<(String, u16, u16, usize)> {
    if packet.len() < 12 {
        return None;
    }
    let qdcount = u16::from_be_bytes([packet[4], packet[5]]);
    if qdcount == 0 {
        return None;
    }
    let mut cursor = 12usize;
    let mut labels: Vec<String> = Vec::new();
    loop {
        if cursor >= packet.len() {
            return None;
        }
        let len = packet[cursor] as usize;
        cursor += 1;
        if len == 0 {
            break;
        }
        if len & 0xC0 != 0 || cursor + len > packet.len() || labels.len() > 32 {
            return None;
        }
        labels.push(String::from_utf8_lossy(&packet[cursor..cursor + len]).to_ascii_lowercase());
        cursor += len;
    }
    if cursor + 4 > packet.len() {
        return None;
    }
    let qtype = u16::from_be_bytes([packet[cursor], packet[cursor + 1]]);
    let qclass = u16::from_be_bytes([packet[cursor + 2], packet[cursor + 3]]);
    cursor += 4;
    Some((labels.join("."), qtype, qclass, cursor))
}

/// Build an authoritative A-record answer for the first question in `query`.
pub fn build_dns_a_response(query: &[u8], ip: Ipv4Addr, ttl: u32) -> Option<Vec<u8>> {
    let (_, qtype, qclass, q_end) = parse_dns_question(query)?;
    if qtype != 1 || qclass != 1 || query.len() < 12 {
        return None;
    }
    let mut out = Vec::with_capacity(q_end + 16);
    out.extend_from_slice(&query[0..2]); // transaction id
    out.extend_from_slice(&[0x81, 0x80]); // response, recursion available, NOERROR
    out.extend_from_slice(&[0x00, 0x01]); // QDCOUNT
    out.extend_from_slice(&[0x00, 0x01]); // ANCOUNT
    out.extend_from_slice(&[0x00, 0x00]); // NSCOUNT
    out.extend_from_slice(&[0x00, 0x00]); // ARCOUNT
    out.extend_from_slice(&query[12..q_end]);
    out.extend_from_slice(&[0xC0, 0x0C]); // pointer to question name
    out.extend_from_slice(&[0x00, 0x01]); // TYPE A
    out.extend_from_slice(&[0x00, 0x01]); // CLASS IN
    out.extend_from_slice(&ttl.to_be_bytes());
    out.extend_from_slice(&[0x00, 0x04]);
    out.extend_from_slice(&ip.octets());
    Some(out)
}

/// Build an error response (SERVFAIL / REFUSED) that echoes the question.
pub fn build_dns_error(query: &[u8], rcode: u16) -> Vec<u8> {
    let mut out = vec![0u8; 12];
    if query.len() >= 2 {
        out[0..2].copy_from_slice(&query[0..2]);
    }
    out[2] = 0x81;
    out[3] = 0x80 | (rcode as u8 & 0x0F);
    out
}

/// Run the DNS override server. Epic hostnames answer with `lan_ip`; all other
/// queries are forwarded to `upstream` (for example 1.1.1.1:53).
pub async fn spawn_dns_server(
    bind: SocketAddr,
    lan_ip: Ipv4Addr,
    upstream: SocketAddr,
) -> Result<JoinHandle<()>, String> {
    let socket = UdpSocket::bind(bind)
        .await
        .map_err(|e| format!("bind DNS {bind}: {e}"))?;
    Ok(tokio::spawn(async move {
        let mut buf = vec![0u8; 1500];
        loop {
            let Ok((len, peer)) = socket.recv_from(&mut buf).await else {
                break;
            };
            let query = buf[..len].to_vec();
            let Some((name, _, _, _)) = parse_dns_question(&query) else {
                continue;
            };
            if is_epic_host(&name) {
                if let Some(reply) = build_dns_a_response(&query, lan_ip, 60) {
                    let _ = socket.send_to(&reply, peer).await;
                }
                continue;
            }
            // Forward non-Epic queries upstream so console network checks still work.
            let Ok(up) = UdpSocket::bind("0.0.0.0:0").await else {
                continue;
            };
            if up.connect(upstream).await.is_err() {
                let _ = socket.send_to(&build_dns_error(&query, 2), peer).await;
                continue;
            }
            if up.send(&query).await.is_err() {
                let _ = socket.send_to(&build_dns_error(&query, 2), peer).await;
                continue;
            }
            let mut reply = vec![0u8; 1500];
            match tokio::time::timeout(Duration::from_secs(3), up.recv(&mut reply)).await {
                Ok(Ok(n)) => {
                    let _ = socket.send_to(&reply[..n], peer).await;
                }
                _ => {
                    let _ = socket.send_to(&build_dns_error(&query, 2), peer).await;
                }
            }
        }
    }))
}

// ---------------------------------------------------------------------------
// HTTP + HTTPS (TLS terminating) ingress bridge
// ---------------------------------------------------------------------------

/// Rewrite a proxy/absolute-form HTTP request so the local backend sees an
/// origin-form request and closes the connection when done.
pub fn sanitize_request_for_backend(raw: &[u8]) -> Vec<u8> {
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n");
    let (head, body) = match split {
        Some(idx) => (&raw[..idx], &raw[idx + 4..]),
        None => (raw, &[][..]),
    };
    let head_text = String::from_utf8_lossy(head);
    let mut lines = head_text.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let mut target = parts.next().unwrap_or("/").to_string();
    let version = parts.next().unwrap_or("HTTP/1.1");
    for scheme in ["http://", "https://"] {
        if let Some(rest) = target.strip_prefix(scheme) {
            target = match rest.find('/') {
                Some(idx) => rest[idx..].to_string(),
                None => "/".to_string(),
            };
            break;
        }
    }
    if !target.starts_with('/') {
        target = format!("/{target}");
    }
    let mut out = format!("{method} {target} {version}\r\n");
    for line in lines {
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("connection:") || lower.starts_with("proxy-connection:") {
            continue;
        }
        if line.is_empty() {
            continue;
        }
        out.push_str(line);
        out.push_str("\r\n");
    }
    out.push_str("Connection: close\r\n\r\n");
    let mut bytes = out.into_bytes();
    bytes.extend_from_slice(body);
    bytes
}

async fn read_http_request_head<S: AsyncReadExt + Unpin>(stream: &mut S) -> io::Result<Vec<u8>> {
    let mut buf: Vec<u8> = Vec::with_capacity(2048);
    let mut chunk = [0u8; 2048];
    loop {
        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
            return Ok(buf);
        }
        if buf.len() > 64 * 1024 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "HTTP header too large",
            ));
        }
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            return Ok(buf);
        }
        buf.extend_from_slice(&chunk[..n]);
    }
}

/// Read headers plus a Content-Length body (if any) from a request stream.
async fn read_full_request<S: AsyncReadExt + Unpin>(stream: &mut S) -> io::Result<Vec<u8>> {
    let mut buf = read_http_request_head(stream).await?;
    if buf.is_empty() {
        return Ok(buf);
    }
    let split = match buf.windows(4).position(|w| w == b"\r\n\r\n") {
        Some(idx) => idx,
        None => return Ok(buf),
    };
    let head = String::from_utf8_lossy(&buf[..split]).to_ascii_lowercase();
    let mut content_length = 0usize;
    for line in head.split("\r\n") {
        if let Some(value) = line.strip_prefix("content-length:") {
            content_length = value.trim().parse::<usize>().unwrap_or(0);
        }
    }
    let body_start = split + 4;
    let mut remaining = content_length
        .min(8 * 1024 * 1024)
        .saturating_sub(buf.len() - body_start);
    let mut chunk = [0u8; 4096];
    while remaining > 0 {
        let want = remaining.min(chunk.len());
        let n = stream.read(&mut chunk[..want]).await?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        remaining -= n;
    }
    Ok(buf)
}

async fn forward_to_backend(request: &[u8], backend: SocketAddr) -> io::Result<Vec<u8>> {
    let sanitized = sanitize_request_for_backend(request);
    let mut upstream = TcpStream::connect(backend).await?;
    upstream.write_all(&sanitized).await?;
    upstream.flush().await?;
    let mut response = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    loop {
        let n = upstream.read(&mut chunk).await?;
        if n == 0 {
            break;
        }
        response.extend_from_slice(&chunk[..n]);
        if response.len() > 16 * 1024 * 1024 {
            break;
        }
    }
    Ok(response)
}

async fn serve_tls(stream: TcpStream, tls_config: Arc<rustls::ServerConfig>, backend: SocketAddr) {
    let acceptor = LazyConfigAcceptor::new(rustls::server::Acceptor::default(), stream);
    let start = match acceptor.await {
        Ok(start) => start,
        Err(err) => {
            tracing::debug!("[ProjectR-Bridge] TLS accept failed: {err}");
            return;
        }
    };
    let host = start
        .client_hello()
        .server_name()
        .unwrap_or("projectr.local")
        .to_string();
    let mut tls = match start.into_stream(tls_config).await {
        Ok(stream) => stream,
        Err(err) => {
            tracing::debug!("[ProjectR-Bridge] TLS handshake for {host} failed: {err}");
            return;
        }
    };
    let request =
        match tokio::time::timeout(Duration::from_secs(10), read_full_request(&mut tls)).await {
            Ok(Ok(req)) => req,
            _ => return,
        };
    if request.is_empty() {
        return;
    }
    match forward_to_backend(&request, backend).await {
        Ok(response) => {
            let _ = tls.write_all(&response).await;
            let _ = tls.flush().await;
            let _ = tls.shutdown().await;
        }
        Err(err) => {
            tracing::debug!("[ProjectR-Bridge] backend forward failed for {host}: {err}");
            let _ = tls
                .write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Type: text/plain\r\nContent-Length: 20\r\nConnection: close\r\n\r\nProjectR bridge down")
                .await;
            let _ = tls.shutdown().await;
        }
    }
}

async fn serve_plain(stream: &mut TcpStream, head: Vec<u8>, backend: SocketAddr) {
    // Finish reading the body (CONNECT has none).
    let split = match head.windows(4).position(|w| w == b"\r\n\r\n") {
        Some(idx) => idx,
        None => {
            let _ = stream
                .write_all(b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n")
                .await;
            return;
        }
    };
    let head_text = String::from_utf8_lossy(&head[..split]).to_ascii_lowercase();
    let mut content_length = 0usize;
    for line in head_text.split("\r\n") {
        if let Some(v) = line.strip_prefix("content-length:") {
            content_length = v.trim().parse::<usize>().unwrap_or(0);
        }
    }
    let mut request = head;
    let body_have = request.len().saturating_sub(split + 4);
    let mut remaining = content_length
        .min(8 * 1024 * 1024)
        .saturating_sub(body_have);
    let mut chunk = [0u8; 4096];
    while remaining > 0 {
        let want = remaining.min(chunk.len());
        match stream.read(&mut chunk[..want]).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                request.extend_from_slice(&chunk[..n]);
                remaining -= n;
            }
        }
    }
    match forward_to_backend(&request, backend).await {
        Ok(response) => {
            let _ = stream.write_all(&response).await;
            let _ = stream.flush().await;
        }
        Err(_) => {
            let _ = stream
                .write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Type: text/plain\r\nContent-Length: 20\r\nConnection: close\r\n\r\nProjectR bridge down")
                .await;
        }
    }
}

async fn handle_connection(
    stream: TcpStream,
    backend: SocketAddr,
    tls_config: Arc<rustls::ServerConfig>,
) {
    let mut peek = [0u8; 16];
    let n = match tokio::time::timeout(Duration::from_secs(5), stream.peek(&mut peek)).await {
        Ok(Ok(n)) if n > 0 => n,
        _ => return,
    };
    // Direct TLS ClientHello (transparent 443 listener).
    if peek[0] == 0x16 {
        serve_tls(stream, tls_config, backend).await;
        return;
    }
    let mut stream = stream;
    let head =
        match tokio::time::timeout(Duration::from_secs(10), read_http_request_head(&mut stream))
            .await
        {
            Ok(Ok(head)) => head,
            _ => return,
        };
    if head.starts_with(b"CONNECT ") {
        // Explicit proxy tunnel: answer, then terminate TLS inside the tunnel.
        if stream
            .write_all(
                b"HTTP/1.1 200 Connection established\r\nProxy-Agent: ProjectR-Bridge\r\n\r\n",
            )
            .await
            .is_err()
        {
            return;
        }
        serve_tls(stream, tls_config, backend).await;
        return;
    }
    let _ = n;
    serve_plain(&mut stream, head, backend).await;
}

/// Start an ingress listener that accepts plain HTTP proxy requests, CONNECT
/// tunnels, and transparent TLS connections (port 443). TLS is terminated with
/// a leaf certificate signed by the local ProjectR Root CA and forwarded to the
/// Rust backend over loopback HTTP.
pub async fn spawn_ingress_bridge(
    bind: SocketAddr,
    backend: SocketAddr,
    ca: Arc<CertAuthority>,
    label: &'static str,
) -> Result<JoinHandle<()>, String> {
    let listener = TcpListener::bind(bind)
        .await
        .map_err(|e| format!("bind {label} bridge {bind}: {e}"))?;
    let tls_config = build_tls_server_config(ca)?;
    Ok(tokio::spawn(async move {
        loop {
            match listener.accept().await {
                Ok((stream, _peer)) => {
                    let config = tls_config.clone();
                    tokio::spawn(async move {
                        let _ = tokio::time::timeout(
                            Duration::from_secs(30),
                            handle_connection(stream, backend, config),
                        )
                        .await;
                    });
                }
                Err(err) => {
                    tracing::warn!("[ProjectR-Bridge] {label} accept error: {err}");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
        }
    }))
}

/// Convenience helper used by the backend: start DNS + HTTP + HTTPS listeners.
pub struct BridgeHandles {
    pub ca: Arc<CertAuthority>,
    pub tasks: Vec<JoinHandle<()>>,
}

pub async fn start_bridge(
    lan_ip: IpAddr,
    dns_bind: SocketAddr,
    http_bind: SocketAddr,
    https_bind: SocketAddr,
    backend: SocketAddr,
    upstream_dns: SocketAddr,
    cert_dir: impl AsRef<Path>,
) -> Result<BridgeHandles, String> {
    let ca = CertAuthority::load_or_create(cert_dir)?;
    let ipv4 = match lan_ip {
        IpAddr::V4(v4) => v4,
        IpAddr::V6(_) => Ipv4Addr::LOCALHOST,
    };
    let mut tasks = Vec::new();
    if dns_bind.port() != 0 {
        tasks.push(spawn_dns_server(dns_bind, ipv4, upstream_dns).await?);
    }
    tasks.push(spawn_ingress_bridge(http_bind, backend, ca.clone(), "HTTP").await?);
    tasks.push(spawn_ingress_bridge(https_bind, backend, ca.clone(), "HTTPS").await?);
    Ok(BridgeHandles { ca, tasks })
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epic_host_matching() {
        assert!(is_epic_host("ol.epicgames.com"));
        assert!(is_epic_host(
            "fortnite-public-service-prod11.ol.epicgames.com"
        ));
        assert!(is_epic_host("api.epicgames.dev"));
        assert!(is_epic_host("www.fortnite.com."));
        assert!(!is_epic_host("evil-epicgames.com"));
        assert!(!is_epic_host("example.com"));
    }

    #[test]
    fn dns_question_and_a_response_roundtrip() {
        // DNS query for "fortnite.com" type A class IN.
        let mut query = vec![0x12, 0x34, 0x01, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0];
        for label in ["fortnite", "com"] {
            query.push(label.len() as u8);
            query.extend_from_slice(label.as_bytes());
        }
        query.push(0);
        query.extend_from_slice(&[0x00, 0x01, 0x00, 0x01]);
        let (name, qtype, qclass, end) = parse_dns_question(&query).unwrap();
        assert_eq!(name, "fortnite.com");
        assert_eq!(qtype, 1);
        assert_eq!(qclass, 1);
        assert_eq!(end, query.len());
        let reply = build_dns_a_response(&query, Ipv4Addr::new(192, 168, 1, 50), 60).unwrap();
        assert_eq!(&reply[0..2], &[0x12, 0x34]);
        assert_eq!(&reply[2..4], &[0x81, 0x80]);
        assert_eq!(u16::from_be_bytes([reply[6], reply[7]]), 1); // ANCOUNT
        assert_eq!(&reply[reply.len() - 4..], &[192, 168, 1, 50]);
        assert_eq!(
            reply[reply.len() - 16..reply.len() - 4],
            [0xC0, 0x0C, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4]
        );
    }

    #[test]
    fn hosts_lines_cover_epic_domains() {
        let lines = hosts_file_lines("192.168.1.50");
        assert!(lines.iter().any(|l| l.contains("ol.epicgames.com")));
        assert!(lines.iter().any(|l| l.contains("epicgames.dev")));
        assert!(lines.len() >= 10);
    }

    #[test]
    fn plans_cover_all_targets() {
        let win = build_connection_plan(
            "windows_pc",
            "192.168.1.50",
            3551,
            3552,
            3553,
            7777,
            "192.168.1.50",
        )
        .unwrap();
        assert_eq!(win.transport, "native_dll");
        assert!(win
            .launch_args
            .iter()
            .any(|a| a.contains("-saveddirsuffix=ProjectR")));
        assert!(win.environment.contains_key("PROJECTR_PLATFORM"));

        let vm =
            build_connection_plan("vm", "127.0.0.1", 3551, 3552, 3553, 7777, "127.0.0.1").unwrap();
        assert_eq!(vm.target, "virtual_machine");
        assert_eq!(vm.platform, "virtual_machine");
        assert_eq!(vm.transport, "native_dll_vm");
        assert_eq!(
            vm.environment.get("PROJECTR_PLATFORM").unwrap(),
            "virtual_machine"
        );
        assert_eq!(vm.environment.get("PROJECTR_PERF_PROFILE").unwrap(), "vm");
        let vm_alias = build_connection_plan(
            "virtualbox",
            "127.0.0.1",
            3551,
            3552,
            3553,
            7777,
            "127.0.0.1",
        )
        .unwrap();
        assert_eq!(vm_alias.target, "virtual_machine");

        let linux = build_connection_plan(
            "steam_deck",
            "192.168.1.50",
            3551,
            3552,
            3553,
            7777,
            "192.168.1.50",
        )
        .unwrap();
        assert!(linux
            .environment
            .get("WINEDLLOVERRIDES")
            .unwrap()
            .contains("ProjectR_Hook,ProjectR_GS=n,b"));
        assert_eq!(linux.platform, "linux_steam_deck");

        let mac = build_connection_plan(
            "apple_silicon",
            "192.168.1.50",
            3551,
            3552,
            3553,
            7777,
            "192.168.1.50",
        )
        .unwrap();
        assert_eq!(mac.platform, "mac_apple_silicon");
        assert_eq!(mac.environment.get("CX_BOTTLE").unwrap(), "ProjectR");

        let xbox = build_connection_plan(
            "xbox_dev_mode",
            "192.168.1.50",
            3551,
            3552,
            3553,
            7777,
            "192.168.1.50",
        )
        .unwrap();
        assert_eq!(xbox.mode, "console");
        assert_eq!(xbox.root_ca_file, "ProjectR_RootCA.crt");
        assert!(xbox
            .dns_overrides
            .iter()
            .any(|d| d.host == "ol.epicgames.com" && d.ip == "192.168.1.50"));
        assert!(!xbox.hosts_lines.is_empty());

        let ps = build_connection_plan(
            "ps5",
            "192.168.1.50",
            3551,
            3552,
            3553,
            7777,
            "192.168.1.50",
        )
        .unwrap();
        assert_eq!(ps.mode, "console");
        assert_eq!(ps.transport, "proxy_dns_payload");
        assert!(ps.dns_overrides.iter().any(|d| d.host == "fortnite.com"));

        let ios = build_connection_plan(
            "ios_ch1_s3",
            "192.168.1.50",
            3551,
            3552,
            3553,
            7777,
            "192.168.1.50",
        )
        .unwrap();
        assert_eq!(ios.target, "ios");
        assert_eq!(ios.platform, "ios");
        assert_eq!(ios.mode, "console");
        assert_eq!(ios.transport, "wifi_proxy_ipa");
        assert_eq!(ios.environment.get("PROJECTR_PLATFORM").unwrap(), "ios");
        assert!(ios
            .dns_overrides
            .iter()
            .any(|d| d.host == "ol.epicgames.com" && d.ip == "192.168.1.50"));

        let android = build_connection_plan(
            "android",
            "192.168.1.50",
            3551,
            3552,
            3553,
            7777,
            "192.168.1.50",
        )
        .unwrap();
        assert_eq!(android.target, "android");
        assert_eq!(android.platform, "android");
        assert_eq!(android.mode, "console");
        assert_eq!(android.transport, "wifi_proxy_apk");
        assert_eq!(
            android.environment.get("PROJECTR_PLATFORM").unwrap(),
            "android"
        );
        assert!(!android.hosts_lines.is_empty());

        assert!(build_connection_plan("dreamcast", "127.0.0.1", 1, 2, 3, 4, "127.0.0.1").is_err());
    }

    #[test]
    fn request_sanitizer_rewrites_absolute_form_and_strips_connection() {
        let raw = b"GET http://fortnite.com/fortnite/api/versioncheck?x=1 HTTP/1.1\r\nHost: fortnite.com\r\nProxy-Connection: keep-alive\r\nConnection: keep-alive\r\nUser-Agent: Test\r\n\r\n";
        let cleaned = String::from_utf8(sanitize_request_for_backend(raw)).unwrap();
        assert!(cleaned.starts_with("GET /fortnite/api/versioncheck?x=1 HTTP/1.1\r\n"));
        assert!(cleaned.contains("Host: fortnite.com\r\n"));
        assert!(cleaned.contains("Connection: close\r\n"));
        assert!(!cleaned.to_ascii_lowercase().contains("proxy-connection"));
        assert_eq!(cleaned.matches("Connection:").count(), 1);
    }

    #[test]
    fn cert_authority_persists_root_ca() {
        let dir = std::env::temp_dir().join(format!("projectr_ca_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let ca1 = CertAuthority::load_or_create(&dir).unwrap();
        assert!(ca1.root_ca_pem().contains("BEGIN CERTIFICATE"));
        assert!(dir.join(ROOT_CA_FILE).exists());
        assert!(dir.join(ROOT_CA_KEY_FILE).exists());
        // Leaf generation for an Epic host succeeds and is cached.
        let leaf1 = ca1
            .leaf_for("fortnite-public-service-prod11.ol.epicgames.com")
            .unwrap();
        let leaf2 = ca1
            .leaf_for("fortnite-public-service-prod11.ol.epicgames.com")
            .unwrap();
        assert!(Arc::ptr_eq(&leaf1, &leaf2));
        // Reloading from disk yields the same Root CA PEM.
        let ca2 = CertAuthority::load_or_create(&dir).unwrap();
        assert_eq!(ca1.root_ca_pem(), ca2.root_ca_pem());
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn https_bridge_terminates_tls_with_root_ca_and_forwards_to_backend() {
        use rustls::pki_types::ServerName;
        // Tiny HTTP backend that echoes the request path.
        let backend_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let backend_addr = backend_listener.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = backend_listener.accept().await else {
                    break;
                };
                let mut buf = vec![0u8; 4096];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let text = String::from_utf8_lossy(&buf[..n]).to_string();
                let first = text.lines().next().unwrap_or("").to_string();
                let body = format!("{{\"echo\":\"{}\"}}", first.replace('"', "'"));
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });

        let dir =
            std::env::temp_dir().join(format!("projectr_bridge_tls_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let ca = CertAuthority::load_or_create(&dir).unwrap();
        let bridge_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let bridge_addr = bridge_listener.local_addr().unwrap();
        drop(bridge_listener);
        let handle = spawn_ingress_bridge(bridge_addr, backend_addr, ca.clone(), "test")
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(80)).await;

        // TLS client trusting only ProjectR_RootCA.crt.
        let mut roots = rustls::RootCertStore::empty();
        let ca_der = rustls_pem_cert(ca.root_ca_pem());
        roots.add(ca_der).unwrap();
        #[allow(deprecated)] // rustls ring provider is pinned by the workspace rustls version.
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let client_cfg = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let connector = tokio_rustls::TlsConnector::from(Arc::new(client_cfg));
        let tcp = TcpStream::connect(bridge_addr).await.unwrap();
        let server_name =
            ServerName::try_from("fortnite-public-service-prod11.ol.epicgames.com").unwrap();
        let mut tls = connector
            .connect(server_name, tcp)
            .await
            .expect("TLS handshake must trust the generated Root CA");
        tls.write_all(b"GET /fortnite/api/versioncheck HTTP/1.1\r\nHost: fortnite-public-service-prod11.ol.epicgames.com\r\n\r\n").await.unwrap();
        let mut response = Vec::new();
        let mut chunk = [0u8; 1024];
        loop {
            let n = tls.read(&mut chunk).await.unwrap_or(0);
            if n == 0 {
                break;
            }
            response.extend_from_slice(&chunk[..n]);
        }
        let text = String::from_utf8_lossy(&response);
        assert!(text.contains("200 OK"), "{text}");
        assert!(
            text.contains("GET /fortnite/api/versioncheck HTTP/1.1"),
            "{text}"
        );

        // Plain HTTP proxy request through the same listener.
        let mut plain = TcpStream::connect(bridge_addr).await.unwrap();
        plain
            .write_all(b"GET http://fortnite.com/health HTTP/1.1\r\nHost: fortnite.com\r\nProxy-Connection: keep-alive\r\n\r\n")
            .await
            .unwrap();
        let mut plain_resp = Vec::new();
        let _ = plain.read_to_end(&mut plain_resp).await;
        let plain_text = String::from_utf8_lossy(&plain_resp);
        assert!(plain_text.contains("GET /health HTTP/1.1"), "{plain_text}");
        assert!(plain_text.contains("200 OK"), "{plain_text}");

        handle.abort();
        let _ = fs::remove_dir_all(&dir);
    }

    fn rustls_pem_cert(pem: &str) -> CertificateDer<'static> {
        let b64: String = pem
            .lines()
            .filter(|l| !l.starts_with("-----"))
            .collect::<Vec<_>>()
            .join("");
        use base64::Engine;
        let der = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .unwrap();
        CertificateDer::from(der)
    }

    #[tokio::test]
    async fn dns_server_answers_epic_hosts_and_forwards_others() {
        // Upstream fake DNS answers with 10.9.8.7 for any query.
        let upstream = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let upstream_addr = upstream.local_addr().unwrap();
        tokio::spawn(async move {
            let mut buf = [0u8; 512];
            if let Ok((n, peer)) = upstream.recv_from(&mut buf).await {
                if let Some(q) = parse_dns_question(&buf[..n]) {
                    let _ = q;
                    if let Some(reply) =
                        build_dns_a_response(&buf[..n], Ipv4Addr::new(10, 9, 8, 7), 30)
                    {
                        let _ = upstream.send_to(&reply, peer).await;
                    }
                }
            }
        });
        // Reserve a free UDP port for the bridge.
        let probe = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let dns_addr = probe.local_addr().unwrap();
        drop(probe);
        let handle = spawn_dns_server(dns_addr, Ipv4Addr::new(192, 168, 1, 50), upstream_addr)
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(60)).await;

        let make_query = |id: u16, name: &str| {
            let mut q = vec![
                (id >> 8) as u8,
                id as u8,
                0x01,
                0x00,
                0,
                1,
                0,
                0,
                0,
                0,
                0,
                0,
            ];
            for label in name.split('.') {
                q.push(label.len() as u8);
                q.extend_from_slice(label.as_bytes());
            }
            q.push(0);
            q.extend_from_slice(&[0, 1, 0, 1]);
            q
        };
        let client = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        client.connect(dns_addr).await.unwrap();

        client
            .send(&make_query(
                0x1111,
                "fortnite-public-service-prod11.ol.epicgames.com",
            ))
            .await
            .unwrap();
        let mut buf = [0u8; 512];
        let n = tokio::time::timeout(Duration::from_secs(2), client.recv(&mut buf))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            &buf[n - 4..n],
            &[192, 168, 1, 50],
            "Epic host must resolve to LAN IP"
        );

        client
            .send(&make_query(0x2222, "example.com"))
            .await
            .unwrap();
        let n = tokio::time::timeout(Duration::from_secs(3), client.recv(&mut buf))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            &buf[n - 4..n],
            &[10, 9, 8, 7],
            "non-Epic host must be forwarded upstream"
        );
        handle.abort();
    }
}
