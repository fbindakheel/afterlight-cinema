//! Where a server on a private network listens: found by looking, so nobody types addresses that change.
use crate::gate::Net;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

pub fn tailscale(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(a) => u32::from(a) >> 22 == u32::from(Ipv4Addr::new(100, 64, 0, 0)) >> 22,
        IpAddr::V6(a) => a.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0],
    }
}
/// Everyone who can be in a Tailscale network.
fn tailnet() -> Vec<Net> {
    let net = |ip: &str, bits| Net { ip: ip.parse().unwrap(), bits };
    vec![net("100.64.0.0", 10), net("fd7a:115c:a1e0::", 48)]
}
/// This computer's addresses in private networks, Tailscale first, each with whom it is for.
fn pick(all: impl IntoIterator<Item = (String, IpAddr, u8)>, home: bool) -> Vec<(IpAddr, Vec<Net>)> {
    let mut l: Vec<(u8, IpAddr, Vec<Net>)> = vec![];
    for (name, ip, bits) in all {
        // Some providers use the same range as Tailscale for their customers, so the adapter's name has to fit too.
        if tailscale(ip) {
            if name.to_lowercase().contains("tailscale") {
                l.push((u8::from(ip.is_ipv6()), ip, tailnet()));
            }
        } else if home && matches!(ip, IpAddr::V4(a) if a.is_private()) {
            l.push((2, ip, vec![Net { ip, bits }]));
        }
    }
    l.sort_by_key(|x| (x.0, x.1));
    l.dedup_by_key(|x| x.1);
    l.into_iter().map(|x| (x.1, x.2)).collect()
}
pub fn addresses(home: bool) -> Vec<(IpAddr, Vec<Net>)> {
    let all = if_addrs::get_if_addrs().unwrap_or_default().into_iter().map(|i| {
        let bits = match &i.addr {
            if_addrs::IfAddr::V4(a) => a.prefixlen,
            if_addrs::IfAddr::V6(a) => a.prefixlen,
        };
        (i.name.clone(), i.ip(), bits)
    });
    pick(all, home)
}

/// What `AFTERLIGHT_LISTEN` asks for.
#[derive(Debug, Clone, PartialEq)]
pub enum Listen {
    /// Exactly these addresses, open to whoever can reach them.
    At(Vec<SocketAddr>),
    /// Tailscale, and with `home` also the private networks this computer is in. Nobody else is let in, not even through
    /// something on this computer that passes connections on.
    Private { home: bool, port: u16 },
}
pub const PORT: u16 = 47800;
impl Listen {
    pub fn parse(text: &str) -> Result<Self, String> {
        let bad = |t: &str| {
            format!(
                "AFTERLIGHT_LISTEN is \"{t}\", which isn't an address and port. Use for example 127.0.0.1:{PORT}, 0.0.0.0:{PORT} or tailscale:{PORT}."
            )
        };
        let t = text.trim();
        for (word, home) in [("tailscale", false), ("private", true)] {
            if let Some(rest) = t.strip_prefix(word) {
                let port = if rest.is_empty() { Some(PORT) } else { rest.strip_prefix(':').and_then(|p| p.parse().ok()) };
                return port.filter(|p| *p > 0).map(|port| Listen::Private { home, port }).ok_or_else(|| bad(t));
            }
        }
        let one = |t: &str| {
            t.parse::<SocketAddr>().ok().or_else(|| Some(SocketAddr::new(t.trim_matches(['[', ']']).parse().ok()?, PORT)))
        };
        let l: Option<Vec<SocketAddr>> = t.split(',').map(|a| one(a.trim())).collect();
        l.filter(|l| l.iter().all(|a| a.port() == l[0].port())).map(Listen::At).ok_or_else(|| bad(t))
    }
    pub fn port(&self) -> u16 {
        match self {
            Listen::At(l) => l[0].port(),
            Listen::Private { port, .. } => *port,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_to_listen_on() {
        let at = |l: &[&str]| Listen::At(l.iter().map(|a| a.parse().unwrap()).collect());
        for (t, want) in [
            ("127.0.0.1:47800", at(&["127.0.0.1:47800"])),
            (" 0.0.0.0:9000 ", at(&["0.0.0.0:9000"])),
            ("100.64.1.2", at(&["100.64.1.2:47800"])),
            ("::1", at(&["[::1]:47800"])),
            ("127.0.0.1:80, [::1]:80", at(&["127.0.0.1:80", "[::1]:80"])),
            ("tailscale", Listen::Private { home: false, port: 47800 }),
            ("tailscale:9000", Listen::Private { home: false, port: 9000 }),
            ("private:9000", Listen::Private { home: true, port: 9000 }),
        ] {
            assert_eq!(Listen::parse(t).unwrap(), want, "{t}");
        }
        for t in [
            "localhost:47800",
            "47800",
            "1.2.3.4:99999",
            "x",
            "tailscale:0",
            "tailscale:x",
            "tailscalex",
            "1.1.1.1:1,1.1.1.2:2",
            ",",
        ] {
            assert!(Listen::parse(t).unwrap_err().contains("AFTERLIGHT_LISTEN"), "{t}");
        }
    }
    #[test]
    fn only_private_networks_are_found() {
        let i = |n: &str, ip: &str, bits| (n.to_string(), ip.parse::<IpAddr>().unwrap(), bits);
        let all = [
            i("eth0", "192.168.1.5", 24),
            i("eth1", "8.8.8.8", 24),
            i("wwan0", "100.70.0.1", 10),
            i("lo", "127.0.0.1", 8),
            i("eth0", "2a01::5", 64),
            i("tailscale0", "fd7a:115c:a1e0::5", 128),
            i("Tailscale", "100.101.1.1", 32),
            i("eth0", "169.254.1.1", 16),
        ];
        let ips = |home| pick(all.clone(), home).into_iter().map(|x| x.0.to_string()).collect::<Vec<_>>();
        assert_eq!(ips(false), ["100.101.1.1", "fd7a:115c:a1e0::5"]);
        assert_eq!(ips(true), ["100.101.1.1", "fd7a:115c:a1e0::5", "192.168.1.5"]);
        let l = pick(all.clone(), true);
        assert!(
            l[0].1.iter().any(|n| n.holds("100.64.0.9".parse().unwrap()))
                && !l[0].1.iter().any(|n| n.holds("192.168.1.9".parse().unwrap()))
        );
        assert!(l[2].1.iter().all(|n| n.holds("192.168.1.9".parse().unwrap()) && !n.holds("192.168.2.9".parse().unwrap())));
    }
}
