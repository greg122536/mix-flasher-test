//! Devices on your own home network, from the list this computer already keeps of the neighbours
//! it has exchanged something with (the kernel's neighbour table). Nothing is scanned or probed.
//! The only traffic is asking your own router (or other name server inside your home network) for
//! names, and only when every name server in use is inside it.

use crate::locate::{self, Clues, DeviceKind, Guess};
use std::io::Read;
use std::net::{IpAddr, Ipv4Addr};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// One entry of the neighbour table.
#[derive(Debug, Clone, PartialEq)]
pub struct Neighbour {
    pub ip: IpAddr,
    pub mac: [u8; 6],
    pub interface: String,
}

/// A network this computer is on directly (no router in between).
#[derive(Debug, Clone, PartialEq)]
pub struct Route {
    pub interface: String,
    pub net: Ipv4Addr,
    pub mask: Ipv4Addr,
}

/// The routing table: the directly connected networks and the home routers.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Routes {
    pub direct: Vec<Route>,
    pub gateways: Vec<(String, Ipv4Addr)>,
}

impl Routes {
    /// Is `ip` on a directly connected home network (of `interface`, if given)?
    fn is_direct(&self, ip: Ipv4Addr, interface: Option<&str>) -> bool {
        self.direct.iter().any(|r| interface.is_none_or(|i| i == r.interface) && u32::from(ip) & u32::from(r.mask) == u32::from(r.net))
    }
}

/// A device found on the home network.
#[derive(Debug, Clone, PartialEq)]
pub struct LanDevice {
    pub ip: IpAddr,
    pub mac: [u8; 6],
    pub hostname: Option<String>,
    pub vendor: Option<String>,
    pub guess: Guess,
}

impl LanDevice {
    /// The name, else the maker, else what's honest to say.
    pub fn title(&self) -> String {
        match (&self.hostname, &self.vendor) {
            (Some(n), _) => n.clone(),
            (None, Some(v)) => v.clone(),
            _ if locate::is_private_mac(&self.mac) => "No name (private network ID)".into(),
            _ => "No name".into(),
        }
    }
}

/// Addresses that only exist on home and office networks.
pub fn is_home_address(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => a.is_private() || a.is_link_local(),
        IpAddr::V6(a) => (a.segments()[0] & 0xfe00) == 0xfc00 || (a.segments()[0] & 0xffc0) == 0xfe80,
    }
}

/// Leaves out VPNs, mobile data and the virtual networks of containers and virtual machines.
pub fn is_home_interface(name: &str) -> bool {
    const NOT_HOME: &[&str] = &["lo", "docker", "br-", "veth", "virbr", "vnet", "vmnet", "vboxnet", "tun", "tap", "wg", "tailscale", "zt", "ppp", "wwan", "wwp", "podman", "cni", "lxc", "lxd", "waydroid"];
    !name.is_empty() && !NOT_HOME.iter().any(|p| name.starts_with(p))
}

fn neighbour(ip: &str, mac: &str, interface: &str) -> Option<Neighbour> {
    let ip: IpAddr = ip.parse().ok()?;
    let mac = locate::parse_mac(mac)?;
    // All zeros is "no answer"; the low bit marks broadcast and multicast, which aren't devices.
    (mac != [0; 6] && mac[0] & 1 == 0).then(|| Neighbour { ip, mac, interface: interface.to_string() })
}

/// Reads `ip -j neigh` output. Failed and incomplete entries are skipped.
pub fn parse_ip_neigh(json: &str) -> Option<Vec<Neighbour>> {
    let list: Vec<serde_json::Value> = serde_json::from_str(json).ok()?;
    Some(
        list.iter()
            .filter(|e| !e["state"].as_array().is_some_and(|s| s.iter().any(|x| matches!(x.as_str(), Some("FAILED" | "INCOMPLETE" | "NOARP")))))
            .filter_map(|e| neighbour(e["dst"].as_str()?, e["lladdr"].as_str()?, e["dev"].as_str()?))
            .collect(),
    )
}

/// Reads `/proc/net/arp` (IPv4 only), for systems without the `ip` command.
pub fn parse_proc_arp(text: &str) -> Vec<Neighbour> {
    text.lines()
        .skip(1)
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            let [ip, _, flags, mac, _, dev] = f[..] else { return None };
            // 0x2: the address was answered. Without it the entry is incomplete.
            let flags = u32::from_str_radix(flags.trim_start_matches("0x"), 16).ok()?;
            if flags & 0x2 == 0 {
                return None;
            }
            neighbour(ip, mac, dev)
        })
        .collect()
}

/// Reads `/proc/net/route`.
pub fn parse_routes(text: &str) -> Routes {
    let addr = |h: &str| u32::from_str_radix(h, 16).ok().map(|v| Ipv4Addr::from(v.to_ne_bytes()));
    let mut r = Routes::default();
    for l in text.lines().skip(1) {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.len() < 8 || !is_home_interface(f[0]) {
            continue;
        }
        let (Some(net), Some(gw), Some(mask)) = (addr(f[1]), addr(f[2]), addr(f[7])) else { continue };
        if !gw.is_unspecified() {
            if is_home_address(gw.into()) {
                r.gateways.push((f[0].to_string(), gw));
            }
        } else if !mask.is_unspecified() && is_home_address(net.into()) {
            r.direct.push(Route { interface: f[0].to_string(), net, mask });
        }
    }
    r
}

/// Only home addresses on directly connected home networks, one entry per device (by network ID),
/// preferring its IPv4 address, in address order.
pub fn home_neighbours(all: Vec<Neighbour>, routes: &Routes) -> Vec<Neighbour> {
    let mut keep: Vec<Neighbour> = all
        .into_iter()
        .filter(|n| is_home_interface(&n.interface) && is_home_address(n.ip))
        .filter(|n| match n.ip {
            IpAddr::V4(a) => a.is_link_local() || routes.is_direct(a, Some(&n.interface)),
            // The neighbour table only holds on-link addresses.
            IpAddr::V6(_) => true,
        })
        .collect();
    // Best address first: ordinary IPv4, link-local IPv4, unique local IPv6, link-local IPv6.
    let rank = |ip: IpAddr| match ip {
        IpAddr::V4(a) => u8::from(a.is_link_local()),
        IpAddr::V6(a) => 2 + u8::from((a.segments()[0] & 0xffc0) == 0xfe80),
    };
    keep.sort_by_key(|n| (rank(n.ip), n.ip));
    let mut seen = std::collections::HashSet::new();
    keep.retain(|n| seen.insert(n.mac));
    keep
}

/// A name as heard from the network, made safe to show: the first part only, plain characters.
fn clean_name(s: &str) -> Option<String> {
    let first = s.split('.').next().unwrap_or("");
    let n: String = first.chars().filter(|c| c.is_alphanumeric() || "-_".contains(*c)).take(40).collect();
    (!n.is_empty() && n != "_gateway" && !n.starts_with("localhost")).then_some(n)
}

/// The name for `ip` in hosts-file style text (also what `getent hosts` prints).
pub fn name_in_hosts(text: &str, ip: IpAddr) -> Option<String> {
    text.lines().find_map(|l| {
        let mut f = l.split('#').next()?.split_whitespace();
        (f.next()?.parse::<IpAddr>().ok()? == ip).then(|| f.next().and_then(clean_name))?
    })
}

/// True only if there is at least one name server and every one is on a directly connected home
/// network, so asking it for names sends nothing out. A server on this computer itself (a local
/// cache) doesn't say where it forwards to, so it doesn't count.
pub fn lookups_stay_home(resolv_conf: &str, routes: &Routes) -> bool {
    let mut servers = resolv_conf.lines().filter_map(|l| l.trim().strip_prefix("nameserver")).map(str::trim).peekable();
    servers.peek().is_some()
        && servers.all(|s| match s.split('%').next().and_then(|s| s.parse::<IpAddr>().ok()) {
            Some(IpAddr::V4(a)) => routes.is_direct(a, None),
            Some(ip @ IpAddr::V6(_)) => is_home_address(ip),
            None => false,
        })
}

/// Runs a command and returns what it printed; gives up after `limit`. For short outputs only.
fn output_within(program: &str, args: &[&str], limit: Duration) -> Option<String> {
    let mut child = Command::new(program).args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut pipe = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        pipe.read_to_string(&mut s).map(|_| s)
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return reader.join().ok()?.ok(),
            Ok(None) if start.elapsed() < limit => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// What kind a neighbour probably is. The network's router is known from the routing table.
pub fn describe(n: &Neighbour, hostname: Option<String>, oui: &str, routes: &Routes) -> LanDevice {
    // A private random network ID has no maker.
    let vendor = if locate::is_private_mac(&n.mac) { None } else { locate::vendor_in(oui, &n.mac) };
    let guess = if routes.gateways.iter().any(|(i, g)| *i == n.interface && IpAddr::V4(*g) == n.ip) {
        Guess { kind: DeviceKind::Router, confidence: 0.95, reason: "it's your network's router".into() }
    } else {
        locate::classify(&Clues { mac: n.mac, hostname: hostname.clone(), services: Vec::new(), vendor: vendor.clone() })
    };
    LanDevice { ip: n.ip, mac: n.mac, hostname, vendor, guess }
}

/// Lists the devices on your own network. Can take a few seconds (name lookups): call it off the
/// screen's thread.
pub fn scan() -> Result<Vec<LanDevice>, String> {
    let read = |p: &str| std::fs::read_to_string(p).unwrap_or_default();
    let routes = parse_routes(&read("/proc/net/route"));
    let all = match output_within("ip", &["-j", "neigh"], Duration::from_secs(5)).as_deref().and_then(parse_ip_neigh) {
        Some(v) => v,
        None => parse_proc_arp(&std::fs::read_to_string("/proc/net/arp").map_err(|e| format!("Couldn't read this computer's network table: {e}"))?),
    };
    let found = home_neighbours(all, &routes);
    let hosts = read("/etc/hosts");
    // With systemd-resolved, resolv.conf only names the local stub; the real servers are here.
    let upstream = read("/run/systemd/resolve/resolv.conf");
    let ask = lookups_stay_home(&if upstream.is_empty() { read("/etc/resolv.conf") } else { upstream }, &routes);
    let name = |ip: IpAddr| {
        name_in_hosts(&hosts, ip).or_else(|| {
            if !ask {
                return None;
            }
            output_within("getent", &["hosts", &ip.to_string()], Duration::from_millis(1500)).and_then(|o| o.split_whitespace().nth(1).and_then(clean_name))
        })
    };
    // A few lookups at a time, so a slow name server doesn't add up.
    let names: Vec<Option<String>> = found
        .chunks(16)
        .flat_map(|chunk| std::thread::scope(|s| chunk.iter().map(|n| s.spawn(|| name(n.ip))).collect::<Vec<_>>().into_iter().map(|t| t.join().ok().flatten()).collect::<Vec<_>>()))
        .collect();
    let oui = locate::system_oui().unwrap_or_default();
    Ok(found.iter().zip(names).map(|(n, h)| describe(n, h, &oui, &routes)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROUTES: &str = "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT
wlan0\t00000000\t0101A8C0\t0003\t0\t0\t600\t00000000\t0\t0\t0
wlan0\t0001A8C0\t00000000\t0001\t0\t0\t600\t00FFFFFF\t0\t0\t0
docker0\t000011AC\t00000000\t0001\t0\t0\t0\t0000FFFF\t0\t0\t0
";

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    // /proc/net/route prints in the machine's own byte order; the sample is little-endian.
    #[cfg(target_endian = "little")]
    #[test]
    fn the_route_table_gives_home_networks_and_the_router() {
        let r = parse_routes(ROUTES);
        assert_eq!(r.direct, [Route { interface: "wlan0".into(), net: Ipv4Addr::new(192, 168, 1, 0), mask: Ipv4Addr::new(255, 255, 255, 0) }]);
        assert_eq!(r.gateways, [("wlan0".to_string(), Ipv4Addr::new(192, 168, 1, 1))]);
    }

    #[test]
    fn neighbour_tables_are_read_and_dead_entries_skipped() {
        let json = r#"[{"dst":"192.168.1.20","dev":"wlan0","lladdr":"24:0a:c4:00:00:01","state":["REACHABLE"]},
            {"dst":"192.168.1.21","dev":"wlan0","state":["FAILED"]},
            {"dst":"192.168.1.22","dev":"wlan0","lladdr":"24:0a:c4:00:00:02","state":["INCOMPLETE"]},
            {"dst":"fe80::1","dev":"wlan0","lladdr":"24:0a:c4:00:00:03","router":null,"state":["STALE"]},
            {"dst":"192.168.1.255","dev":"wlan0","lladdr":"ff:ff:ff:ff:ff:ff","state":["PERMANENT"]}]"#;
        let n = parse_ip_neigh(json).unwrap();
        assert_eq!(n.iter().map(|n| n.ip).collect::<Vec<_>>(), [ip("192.168.1.20"), ip("fe80::1")]);
        assert!(parse_ip_neigh("Cannot open netlink socket").is_none());

        let arp = "IP address       HW type     Flags       HW address            Mask     Device
192.168.1.20     0x1         0x2         24:0a:c4:00:00:01     *        wlan0
192.168.1.21     0x1         0x0         00:00:00:00:00:00     *        wlan0
192.168.1.23     0x1         0x6         24:0a:c4:00:00:04     *        wlan0
junk line
";
        assert_eq!(parse_proc_arp(arp).iter().map(|n| n.ip).collect::<Vec<_>>(), [ip("192.168.1.20"), ip("192.168.1.23")]);
    }

    fn n(a: &str, last: u8, dev: &str) -> Neighbour {
        Neighbour { ip: ip(a), mac: [0x24, 0x0A, 0xC4, 0, 0, last], interface: dev.into() }
    }

    fn routes() -> Routes {
        Routes {
            direct: vec![Route { interface: "wlan0".into(), net: Ipv4Addr::new(192, 168, 1, 0), mask: Ipv4Addr::new(255, 255, 255, 0) }],
            gateways: vec![("wlan0".into(), Ipv4Addr::new(192, 168, 1, 1))],
        }
    }

    #[test]
    fn only_home_addresses_on_your_own_networks_once_each() {
        let kept = home_neighbours(
            vec![
                n("fe80::5", 5, "wlan0"),
                n("192.168.1.5", 5, "wlan0"),
                n("fd00::6", 6, "wlan0"),
                n("169.254.3.3", 7, "eth0"),
                n("8.8.8.8", 8, "wlan0"),
                n("2001:db8::1", 9, "wlan0"),
                n("10.0.0.4", 10, "wlan0"),       // not a network this computer is on
                n("172.17.0.2", 11, "docker0"),   // container
                n("fe80::9", 12, "tailscale0"),   // VPN
            ],
            &routes(),
        );
        assert_eq!(kept.iter().map(|n| n.ip).collect::<Vec<_>>(), [ip("192.168.1.5"), ip("169.254.3.3"), ip("fd00::6")]);
        assert!(is_home_interface("br0") && is_home_interface("enp3s0") && !is_home_interface("br-1a2b") && !is_home_interface("wg0"));
    }

    #[test]
    fn names_are_read_and_made_safe() {
        let hosts = "127.0.0.1 localhost\n# 192.168.1.9 old\n192.168.1.9   living-room-tv.lan tv\n192.168.1.10 <b>x</b>\n";
        assert_eq!(name_in_hosts(hosts, ip("192.168.1.9")).as_deref(), Some("living-room-tv"));
        assert_eq!(name_in_hosts(hosts, ip("192.168.1.10")).as_deref(), Some("bxb"));
        assert_eq!(name_in_hosts(hosts, ip("127.0.0.1")), None);
        assert_eq!(name_in_hosts(hosts, ip("192.168.1.11")), None);
    }

    #[test]
    fn names_are_only_asked_of_servers_at_home() {
        let r = routes();
        assert!(lookups_stay_home("search lan\nnameserver 192.168.1.1\n", &r));
        for bad in ["nameserver 8.8.8.8", "nameserver 192.168.1.1\nnameserver 1.1.1.1", "nameserver 127.0.0.53", "nameserver 10.8.0.1", ""] {
            assert!(!lookups_stay_home(bad, &r), "{bad}");
        }
    }

    #[test]
    fn devices_are_described_from_their_clues() {
        let oui = "24-0A-C4   (hex)\t\tEspressif Inc.\nBC-AD-28   (hex)\t\tHangzhou Hikvision Digital Technology\n";
        let plug = describe(&n("192.168.1.30", 1, "wlan0"), None, oui, &routes());
        assert_eq!((plug.guess.kind, plug.title().as_str()), (DeviceKind::SmartHome, "Espressif Inc."));
        let router = describe(&n("192.168.1.1", 2, "wlan0"), None, oui, &routes());
        assert_eq!(router.guess.kind, DeviceKind::Router);
        let cam = describe(&Neighbour { mac: [0xBC, 0xAD, 0x28, 1, 1, 1], ..n("192.168.1.31", 0, "wlan0") }, None, oui, &routes());
        assert_eq!(cam.guess.kind.label(), "Possible camera (unsure)");
        let phone = describe(&Neighbour { mac: [0x5A, 0, 0, 0, 0, 1], ..n("192.168.1.32", 0, "wlan0") }, None, oui, &routes());
        assert_eq!((phone.guess.kind, phone.vendor.clone()), (DeviceKind::Phone, None));
        assert!(phone.title().contains("private"));
    }
}
