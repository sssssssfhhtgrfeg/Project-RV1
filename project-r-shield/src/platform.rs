//! Client platform identifiers used by connection plans and diagnostics.
//! Connection plans and diagnostics only; anti-cheat logic lives in `anticheat`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    WindowsPc,
    WindowsHandheld,
    Linux,
    MacAppleSilicon,
    VirtualMachine,
    XboxOne,
    XboxSeries,
    Ps4,
    Ps5,
    Ios,
    Android,
    Other,
}

impl Platform {
    pub fn id(self) -> &'static str {
        match self {
            Self::WindowsPc => "windows_pc",
            Self::WindowsHandheld => "windows_handheld",
            Self::Linux => "linux_steam_deck",
            Self::MacAppleSilicon => "mac_apple_silicon",
            Self::VirtualMachine => "virtual_machine",
            Self::XboxOne => "xbox_one",
            Self::XboxSeries => "xbox_series",
            Self::Ps4 => "ps4",
            Self::Ps5 => "ps5",
            Self::Ios => "ios",
            Self::Android => "android",
            Self::Other => "other",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::WindowsPc => "Windows PC",
            Self::WindowsHandheld => "Windows Handheld",
            Self::Linux => "Linux / Steam Deck",
            Self::MacAppleSilicon => "Mac (Apple Silicon / Intel)",
            Self::VirtualMachine => "Virtual Machine",
            Self::XboxOne => "Xbox One",
            Self::XboxSeries => "Xbox Series X|S",
            Self::Ps4 => "PlayStation 4",
            Self::Ps5 => "PlayStation 5",
            Self::Ios => "iOS (iPhone / iPad)",
            Self::Android => "Android",
            Self::Other => "Unknown",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::WindowsPc => "windows",
            Self::WindowsHandheld => "handheld",
            Self::Linux => "linux",
            Self::MacAppleSilicon => "apple",
            Self::VirtualMachine => "vm",
            Self::XboxOne | Self::XboxSeries => "xbox",
            Self::Ps4 | Self::Ps5 => "playstation",
            Self::Ios => "ios",
            Self::Android => "android",
            Self::Other => "unknown",
        }
    }

    pub fn is_console(self) -> bool {
        matches!(
            self,
            Self::XboxOne | Self::XboxSeries | Self::Ps4 | Self::Ps5
        )
    }

    pub fn is_mobile(self) -> bool {
        matches!(self, Self::Ios | Self::Android)
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        let s = raw.trim().to_ascii_lowercase();
        if let Some(id) = s.strip_prefix("platform:") {
            return Self::from_id(id);
        }
        match s.as_str() {
            "windows"
            | "windows_pc"
            | "win64"
            | "pc"
            | "windows_desktop"
            | "gaming_laptop"
            | "workstation_desktop"
            | "workstation_laptop" => Some(Self::WindowsPc),
            "windows_handheld" | "handheld_windows" | "handheld" | "rog_ally" | "legion_go"
            | "msi_claw" => Some(Self::WindowsHandheld),
            "linux" | "linux_steam_deck" | "steam_deck" | "steamdeck" | "handheld_linux"
            | "linux_desktop" | "proton" | "wine" => Some(Self::Linux),
            "mac_apple_silicon" | "macos" | "mac" | "apple_silicon" | "m1" | "m2" | "m3" | "m4"
            | "m5" | "m6" | "mac_intel" | "apple_intel" | "x86_64_mac" | "crossover" | "gptk" => {
                Some(Self::MacAppleSilicon)
            }
            "vm" | "virtual_machine" | "virtualmachine" | "virtual" | "vmware" | "virtualbox"
            | "hyper_v" | "hyperv" | "hyper-v" | "qemu" | "kvm" | "proxmox" | "parallels"
            | "cloud_vm" | "guest_vm" => Some(Self::VirtualMachine),
            "xbox_one" | "xboxone" | "xbox" | "durango" => Some(Self::XboxOne),
            "xbox_series" | "xbox_series_x" | "xbox_series_s" | "xboxseries" | "scarlett"
            | "xbox_dev_mode" => Some(Self::XboxSeries),
            "ps4" | "ps4_jailbroken" | "orbis" | "playstation4" => Some(Self::Ps4),
            "ps5" | "ps5_jailbroken" | "prospero" | "playstation5" => Some(Self::Ps5),
            "ios" | "ios_ipa" | "ios_s3" | "ios_ch1_s3" | "ios_chapter1_s3" | "iphone" | "ipad" => {
                Some(Self::Ios)
            }
            "android" | "android_apk" | "apk" => Some(Self::Android),
            "other" | "" => None,
            _ => None,
        }
    }

    /// Detect the platform from an explicit header hint first, then User-Agent.
    /// Xbox is checked before PlayStation and generic "Xbox"; PlayStation before
    /// "Linux" so `libhttp`/`Orbis` proxies are not mistaken for desktop Linux.
    pub fn detect(user_agent: &str, hint: Option<&str>) -> Self {
        if let Some(h) = hint {
            if let Some(p) = Self::from_id(h) {
                return p;
            }
        }
        let ua = user_agent.to_ascii_lowercase();
        if ua.is_empty() {
            return Self::Other;
        }
        let has = |needle: &str| ua.contains(needle);
        if has("vmware")
            || has("virtualbox")
            || has("virtual machine")
            || has("qemu")
            || has("hyper-v")
            || has("hyperv")
            || has("kvm")
            || has("proxmox")
            || has("parallels")
        {
            return Self::VirtualMachine;
        }
        if has("prospero") || has("playstation 5") || has("playstation5") || has("ps5") {
            return Self::Ps5;
        }
        if has("orbis") || has("playstation 4") || has("playstation4") || has("ps4") {
            return Self::Ps4;
        }
        if has("xbox series") || has("xboxseries") || has("scarlett") || has("xbox_dev_mode") {
            return Self::XboxSeries;
        }
        if has("xbox one")
            || has("xboxone")
            || has("durango")
            || has("xbox")
            || has("uwp")
            || has("gdk")
        {
            return Self::XboxOne;
        }
        if has("playstation") || has("libhttp") {
            return Self::Ps4;
        }
        if has("iphone") || has("ipad") || has("ipod") || has("ios/") || has("cpu os") {
            return Self::Ios;
        }
        if has("android") {
            return Self::Android;
        }
        if has("crossover")
            || has("cxoffice")
            || has("gptk")
            || has("rosetta")
            || has("macintosh")
            || has("mac os")
            || has("macos")
            || has("apple")
        {
            return Self::MacAppleSilicon;
        }
        if has("steam deck")
            || has("steamdeck")
            || has("steamos")
            || has("linux")
            || has("x11")
            || has("wine")
            || has("proton")
        {
            return Self::Linux;
        }
        if has("rog ally") || has("legion go") || has("msi claw") || has("handheld") {
            return Self::WindowsHandheld;
        }
        if has("windows") || has("win64") || has("win32") {
            return Self::WindowsPc;
        }
        Self::Other
    }
}

#[cfg(test)]
mod tests {
    use super::Platform;

    #[test]
    fn vm_ids_and_user_agents_detected() {
        for id in [
            "vm",
            "virtual_machine",
            "vmware",
            "virtualbox",
            "hyperv",
            "qemu",
            "kvm",
            "proxmox",
            "parallels",
        ] {
            assert_eq!(
                Platform::from_id(id),
                Some(Platform::VirtualMachine),
                "{id}"
            );
        }
        assert_eq!(Platform::VirtualMachine.id(), "virtual_machine");
        assert_eq!(Platform::VirtualMachine.icon(), "vm");
        assert_eq!(
            Platform::detect("Mozilla/5.0 (Windows NT 10.0; Win64; x64) VMware", None),
            Platform::VirtualMachine
        );
        assert_eq!(
            Platform::detect("anything", Some("qemu")),
            Platform::VirtualMachine
        );
        assert_eq!(
            Platform::detect("Fortnite/++Fortnite+Release-44.10 Windows/10.0.26100", None),
            Platform::WindowsPc
        );
        assert_eq!(
            Platform::detect("PlayStation 5 libhttp/1.1 Prospero", None),
            Platform::Ps5
        );
        assert_eq!(
            Platform::detect("Dalvik/2.1.0 (Linux; U; Android 14)", None),
            Platform::Android
        );
    }
}
