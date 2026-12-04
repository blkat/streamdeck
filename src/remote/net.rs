//! Connexions réseau du PC par lesquelles un téléphone peut joindre Streamdeck.

use std::net::Ipv4Addr;

/// Façon dont le téléphone est relié au PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LinkKind {
    /// Partage de connexion USB d'Android (carte « Remote NDIS »).
    Usb,
    Wifi,
    Ethernet,
    /// Point d'accès mobile de Windows (le PC crée le Wi-Fi).
    PcHotspot,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub kind: LinkKind,
    pub ip: Ipv4Addr,
}

impl Link {
    pub fn label(&self) -> String {
        use crate::i18n::tr;
        let kind = match self.kind {
            LinkKind::Usb => tr("USB cable", "Câble USB"),
            LinkKind::Wifi => tr("Wi-Fi", "Wi-Fi"),
            LinkKind::Ethernet => tr("Network cable", "Câble réseau"),
            LinkKind::PcHotspot => tr("PC hotspot", "Point d'accès du PC"),
        };
        format!("{kind} · {}", self.ip)
    }
}

/// Classe une carte réseau d'après sa description Windows et son type.
/// `None` : carte à ignorer (machine virtuelle, VPN, Bluetooth…).
fn classify(description: &str, friendly: &str, wireless: bool, ip: Ipv4Addr) -> Option<LinkKind> {
    let d = format!("{} {}", description, friendly).to_lowercase();
    if d.contains("wi-fi direct") || (ip.octets()[..3] == [192, 168, 137] && d.contains("virtual")) {
        return Some(LinkKind::PcHotspot);
    }
    if d.contains("ndis") || d.contains("android") || d.contains("internet sharing") {
        return Some(LinkKind::Usb);
    }
    const IGNORED: &[&str] = &[
        "virtual", "hyper-v", "vmware", "virtualbox", "vethernet", "wsl", "tap-", "wireguard",
        "tailscale", "zerotier", "vpn", "bluetooth", "loopback", "teredo", "npcap",
    ];
    if IGNORED.iter().any(|w| d.contains(w)) {
        return None;
    }
    Some(if wireless { LinkKind::Wifi } else { LinkKind::Ethernet })
}

fn usable_ip(ip: Ipv4Addr) -> bool {
    !ip.is_loopback() && !ip.is_link_local() && !ip.is_unspecified()
}

/// Connexions actives, la plus probable en premier (câble USB, Wi-Fi, câble réseau, point d'accès).
pub fn list_links() -> Vec<Link> {
    let mut links = platform_links();
    links.sort_by_key(|l| l.kind);
    links.dedup();
    links
}

#[cfg(windows)]
fn platform_links() -> Vec<Link> {
    use windows::Win32::NetworkManagement::IpHelper::{
        GetAdaptersAddresses, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER,
        GAA_FLAG_SKIP_MULTICAST, IP_ADAPTER_ADDRESSES_LH,
    };
    use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};

    const ERROR_BUFFER_OVERFLOW: u32 = 111;
    const IF_TYPE_IEEE80211: u32 = 71;

    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size: u32 = 32 * 1024;
    // u64 : la structure demande un alignement sur 8 octets.
    let mut buf: Vec<u64>;
    loop {
        buf = vec![0u64; (size as usize).div_ceil(8)];
        let r = unsafe {
            GetAdaptersAddresses(
                AF_INET.0 as u32,
                flags,
                None,
                Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
                &mut size,
            )
        };
        if r == ERROR_BUFFER_OVERFLOW {
            continue;
        }
        if r != 0 {
            tracing::warn!("GetAdaptersAddresses : erreur {r}");
            return Vec::new();
        }
        break;
    }

    let mut out = Vec::new();
    let mut cur = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
    while !cur.is_null() {
        let a = unsafe { &*cur };
        cur = a.Next;
        if a.OperStatus != IfOperStatusUp {
            continue;
        }
        let description = unsafe { a.Description.to_string() }.unwrap_or_default();
        let friendly = unsafe { a.FriendlyName.to_string() }.unwrap_or_default();
        let mut addr = a.FirstUnicastAddress;
        while !addr.is_null() {
            let u = unsafe { &*addr };
            addr = u.Next;
            let sa = u.Address.lpSockaddr;
            if sa.is_null() || unsafe { (*sa).sa_family } != AF_INET {
                continue;
            }
            let sin = unsafe { &*(sa as *const SOCKADDR_IN) };
            let ip = Ipv4Addr::from(u32::from_be(unsafe { sin.sin_addr.S_un.S_addr }));
            if !usable_ip(ip) {
                continue;
            }
            if let Some(kind) = classify(&description, &friendly, a.IfType == IF_TYPE_IEEE80211, ip) {
                out.push(Link { kind, ip });
            }
        }
    }
    out
}

#[cfg(not(windows))]
fn platform_links() -> Vec<Link> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adapters_are_classified() {
        let ip = Ipv4Addr::new(192, 168, 42, 10);
        assert_eq!(
            classify("Remote NDIS based Internet Sharing Device", "Ethernet 3", false, ip),
            Some(LinkKind::Usb)
        );
        assert_eq!(classify("Intel(R) Wi-Fi 6 AX201", "Wi-Fi", true, ip), Some(LinkKind::Wifi));
        assert_eq!(
            classify("Realtek USB GbE Family Controller", "Ethernet", false, ip),
            Some(LinkKind::Ethernet)
        );
        assert_eq!(
            classify(
                "Microsoft Wi-Fi Direct Virtual Adapter #2",
                "Connexion au réseau local* 10",
                true,
                Ipv4Addr::new(192, 168, 137, 1)
            ),
            Some(LinkKind::PcHotspot)
        );
        assert_eq!(classify("Hyper-V Virtual Ethernet Adapter", "vEthernet (WSL)", false, ip), None);
        assert_eq!(classify("Tailscale Tunnel", "Tailscale", false, ip), None);
    }

    #[test]
    fn listing_links_does_not_fail() {
        for l in list_links() {
            assert!(usable_ip(l.ip), "{l:?}");
        }
    }
}
