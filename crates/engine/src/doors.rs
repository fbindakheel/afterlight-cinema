//! Which networks other PCs may come in from. Everything is closed until it is opened by name: a private network by
//! the person, the internet only with a setting of its own, and Tailscale once Tailscale confirms that this PC is on it.
#[cfg(windows)]
use crate::tools;
use crate::{Engine, address_kind, paths::kind_of};
use afterlight_server::gate::{Gone, Net};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    sync::Arc,
};

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Network {
    /// Stays the same when this PC comes back to the same network, and differs for another one with the same numbers.
    pub key: String,
    pub name: String,
    pub adapter: String,
    pub ip: IpAddr,
    #[serde(skip)]
    pub bits: u8,
    /// tailscale | private | internet
    pub kind: &'static str,
    /// Windows was told that this network belongs to strangers, such as in a café.
    pub public: bool,
    pub open: bool,
}
/// What Windows calls the network behind an adapter.
#[derive(Debug, Clone, Default)]
pub struct Profile {
    id: String,
    name: String,
    public: bool,
}
/// Windows tells here when addresses come and go. Another network can hand out the very same address, so comparing
/// addresses alone would leave this PC open there under the name of the one at home.
#[cfg(windows)]
mod news {
    use std::{
        ffi::c_void,
        sync::{
            OnceLock,
            atomic::{AtomicU32, Ordering::SeqCst},
        },
    };
    use windows_sys::Win32::{NetworkManagement::IpHelper::*, Networking::WinSock::AF_UNSPEC};
    static MOVED: AtomicU32 = AtomicU32::new(0);
    static STIRRED: AtomicU32 = AtomicU32::new(0);
    unsafe extern "system" fn address(_: *const c_void, _: *const MIB_UNICASTIPADDRESS_ROW, what: MIB_NOTIFICATION_TYPE) {
        if what != MibParameterNotification {
            MOVED.fetch_add(1, SeqCst);
        }
    }
    unsafe extern "system" fn adapter(_: *const c_void, _: *const MIB_IPINTERFACE_ROW, _: MIB_NOTIFICATION_TYPE) {
        STIRRED.fetch_add(1, SeqCst);
    }
    /// How often addresses came or went, and how often anything about an adapter changed. Nothing if Windows won't tell.
    pub fn count() -> Option<(u32, u32)> {
        static ON: OnceLock<bool> = OnceLock::new();
        let on = ON.get_or_init(|| {
            let (mut a, mut b) = (std::ptr::null_mut(), std::ptr::null_mut());
            // SAFETY: both functions only count, and stay registered as long as the program runs.
            unsafe {
                NotifyUnicastIpAddressChange(AF_UNSPEC, Some(address), std::ptr::null(), 0, &mut a) == 0
                    && NotifyIpInterfaceChange(AF_UNSPEC, Some(adapter), std::ptr::null(), 0, &mut b) == 0
            }
        });
        on.then(|| (MOVED.load(SeqCst), STIRRED.load(SeqCst)))
    }
}
#[cfg(not(windows))]
mod news {
    pub fn count() -> Option<(u32, u32)> {
        Some((0, 0))
    }
}
/// What Windows last said about the networks, and what was true when it said so.
pub(crate) struct Known {
    ips: Vec<IpAddr>,
    news: Option<(u32, u32)>,
    at: std::time::Instant,
    profiles: Option<HashMap<String, Profile>>,
}
impl Known {
    /// Adapters stir for many small reasons, so that alone counts once a minute.
    fn holds(&self, ips: &[IpAddr], news: Option<(u32, u32)>) -> bool {
        let old = self.at.elapsed().as_secs() >= 60;
        let same = match (self.news, news) {
            (Some(a), Some(b)) => a.0 == b.0 && (a.1 == b.1 || !old),
            _ => !old,
        };
        self.profiles.is_some() && self.ips == ips && same
    }
}

/// Nothing when Windows doesn't answer as expected, and then nothing opens.
fn read_profiles(v: &Value) -> HashMap<String, Profile> {
    let one = |p: &Value| {
        let id = p["InstanceID"].as_str().filter(|x| !x.is_empty())?;
        Some((
            p["InterfaceAlias"].as_str()?.to_string(),
            Profile {
                id: id.into(),
                name: p["Name"].as_str().unwrap_or("").chars().take(60).collect(),
                // 0 is public, 1 private, 2 a company's own.
                public: !matches!(p["NetworkCategory"].as_u64(), Some(1 | 2)),
            },
        ))
    };
    match v {
        Value::Array(l) => l.iter().filter_map(one).collect(),
        v => one(v).into_iter().collect(),
    }
}
#[cfg(windows)]
async fn profiles() -> Option<HashMap<String, Profile>> {
    let shell = tools::system32("WindowsPowerShell\\v1.0\\powershell.exe")?;
    let ask = "[Console]::OutputEncoding=[Text.Encoding]::UTF8; ConvertTo-Json -Compress @(Get-NetConnectionProfile | Select-Object InterfaceAlias,Name,InstanceID,@{n='NetworkCategory';e={[int]$_.NetworkCategory}})";
    let mut c = tools::command(&shell);
    c.args(["-NoProfile", "-NonInteractive", "-Command", ask]);
    let o = tools::run(&mut c, tools::Trust::Helper, std::time::Duration::from_secs(20)).await.ok()?;
    Some(read_profiles(&serde_json::from_slice(&o.stdout).ok()?))
}
#[cfg(not(windows))]
async fn profiles() -> Option<HashMap<String, Profile>> {
    let _ = read_profiles;
    None
}

/// Whether Windows Firewall is on, per kind of network, as Windows has it written down. Reading needs no rights, and
/// nothing here ever changes it. `None` where it can't be told.
#[cfg(windows)]
async fn firewall() -> Value {
    async fn on(profile: &str) -> Option<bool> {
        let reg = tools::system32("reg.exe")?;
        // A company's rule counts before the PC's own setting.
        for root in [
            "SOFTWARE\\Policies\\Microsoft\\WindowsFirewall",
            "SYSTEM\\CurrentControlSet\\Services\\SharedAccess\\Parameters\\FirewallPolicy",
        ] {
            let key = format!("HKLM\\{root}\\{profile}");
            let mut c = tools::command(&reg);
            c.args(["query", &key, "/v", "EnableFirewall"]);
            let o = tools::run(&mut c, tools::Trust::Reader, std::time::Duration::from_secs(10)).await.ok()?;
            if let Some(on) = read_switch(&String::from_utf8_lossy(&o.stdout)) {
                return Some(on);
            }
        }
        None
    }
    json!({"private": on("StandardProfile").await, "public": on("PublicProfile").await, "domain": on("DomainProfile").await})
}
#[cfg(not(windows))]
async fn firewall() -> Value {
    let _ = read_switch;
    json!({"private": null, "public": null, "domain": null})
}
fn read_switch(s: &str) -> Option<bool> {
    let l = s.lines().find(|l| l.trim_start().starts_with("EnableFirewall"))?;
    match l.split_whitespace().last()? {
        "0x0" => Some(false),
        "0x1" => Some(true),
        _ => None,
    }
}

fn subnet(ip: IpAddr, bits: u8) -> String {
    match ip {
        IpAddr::V4(a) => {
            let m = u32::MAX.checked_shl(32 - u32::from(bits.min(32))).unwrap_or(0);
            format!("{}/{bits}", std::net::Ipv4Addr::from(u32::from(a) & m))
        }
        IpAddr::V6(a) => {
            let m = u128::MAX.checked_shl(128 - u32::from(bits.min(128))).unwrap_or(0);
            format!("{}/{bits}", std::net::Ipv6Addr::from(u128::from(a) & m))
        }
    }
}
/// What may be opened of these adapters, and what is open with these settings.
fn look(
    all: &[(String, IpAddr, u8)],
    known: Option<&HashMap<String, Profile>>,
    tailscale: &[String],
    s: &crate::store::Settings,
) -> Vec<Network> {
    let mut out: Vec<Network> = vec![];
    for (adapter, ip, bits) in all {
        let net = |kind, key: String, name: String, public, open| Network {
            key,
            name,
            adapter: adapter.clone(),
            ip: *ip,
            bits: *bits,
            kind,
            public,
            open: open && !s.halted,
        };
        let at = crate::sock(*ip, 1);
        out.push(match (kind_of(&at), address_kind(*ip)) {
            (_, "loopback" | "none") => continue,
            // An address in that range alone proves nothing: phone networks hand out the same ones.
            ("tailscale", _) if tailscale.contains(&ip.to_string()) => {
                net("tailscale", "tailscale".into(), "Tailscale".into(), false, s.tailscale_hosting)
            }
            (_, "lan") => {
                let p = known.map(|k| k.get(adapter).cloned().unwrap_or_default());
                // Without a name from Windows two different homes could look the same, so it can't be opened.
                let id = match (&p, cfg!(windows)) {
                    (Some(p), _) if !p.id.is_empty() => p.id.clone(),
                    (_, true) => continue,
                    _ => adapter.clone(),
                };
                let (key, p) = (format!("{id} {}", subnet(*ip, *bits)), p.unwrap_or_default());
                let name = if p.name.is_empty() { adapter.clone() } else { p.name };
                let open = s.networks.contains(&key) || s.public_hosting;
                net("private", key, name, p.public, open)
            }
            _ => net("internet", "internet".into(), adapter.clone(), true, s.public_hosting),
        });
    }
    out.sort_by_key(|n| (n.kind != "tailscale", n.kind == "internet", n.ip.is_ipv6(), n.ip));
    out.dedup_by_key(|n| n.ip);
    out
}
/// Who may knock at this address: its own network, and everyone only when the person chose the internet.
fn who(n: &Network, internet: bool) -> Vec<Net> {
    let net = |ip: &str, bits| Net { ip: ip.parse().unwrap(), bits };
    if n.kind == "tailscale" {
        return vec![net("100.64.0.0", 10), net("fd7a:115c:a1e0::", 48)];
    }
    if internet {
        return vec![net("0.0.0.0", 0), net("::", 0)];
    }
    vec![Net { ip: n.ip, bits: n.bits }]
}

impl Engine {
    pub async fn networks(&self) -> Vec<Network> {
        let all: Vec<_> = if_addrs::get_if_addrs()
            .unwrap_or_default()
            .into_iter()
            .map(|i| {
                let bits = match &i.addr {
                    if_addrs::IfAddr::V4(a) => a.prefixlen,
                    if_addrs::IfAddr::V6(a) => a.prefixlen,
                };
                (i.name.clone(), i.ip(), bits)
            })
            .collect();
        let maybe = all.iter().any(|x| kind_of(&crate::sock(x.1, 1)) == "tailscale");
        let tail = if maybe { self.tailscale().await } else { Default::default() };
        let ips: Vec<_> = all.iter().map(|x| x.1).collect();
        let known = {
            // Asking Windows takes about a second, so only after something changed.
            let mut g = self.profiles.lock().await;
            // Counted before asking: what changes meanwhile makes the answer old.
            let news = news::count();
            if g.as_ref().is_none_or(|x| !x.holds(&ips, news)) {
                *g = Some(Known { ips, news, at: std::time::Instant::now(), profiles: profiles().await });
            }
            g.as_ref().and_then(|x| x.profiles.clone())
        };
        let sure = if tail.sure { tail.ips } else { vec![] };
        look(&all, known.as_ref(), &sure, &self.store.settings())
    }
    /// Whether what Windows said about an opened network may no longer be so.
    pub(crate) async fn networks_stale(&self) -> bool {
        !self.store.settings().networks.is_empty()
            && self.profiles.lock().await.as_ref().is_some_and(|k| k.profiles.is_some() && !k.holds(&k.ips, news::count()))
    }
    /// Opens and closes until exactly what the person allowed is open, for hosting and for shared files. Returns
    /// whether everything wanted is open.
    pub async fn doors(self: &Arc<Self>) -> bool {
        let _one = self.doors_turn.lock().await;
        let nets = self.networks().await;
        let host = self.host.lock().await;
        // Read last: an emergency stop may have come in while Windows and Tailscale were asked.
        let s = self.store.settings();
        let open: Vec<&Network> = nets.iter().filter(|n| n.open && !s.halted).collect();
        let want = |port| -> Vec<(SocketAddr, Vec<Net>)> {
            open.iter().map(|n| (SocketAddr::new(n.ip, port), who(n, s.public_hosting))).collect()
        };
        let (mut bad, mut gone) = (vec![], vec![]);
        let mut ips: Vec<IpAddr> = open.iter().map(|n| n.ip).collect();
        if let Some(h) = &*host {
            bad.extend(h.listen(&want(h.addr.port())));
            gone.push(h.gone());
        }
        // Files: only while signed in to a host, and only when there is something to fetch.
        let share = !s.halted && self.link().is_ok_and(|l| self.store.serves(&l.fp()));
        let mut news = false;
        if share {
            let mut p = self.peer.lock();
            if p.is_none() {
                match crate::transfer::serve_peers(self.clone(), s.peer_port) {
                    Ok(x) => (*p, news) = (Some(x), true),
                    Err(e) => tracing::error!("sharing files: {e:#}"),
                }
            }
            if let Some(p) = &*p {
                bad.extend(p.doors.set(p.at, &want(p.at.port())));
                gone.push(p.doors.gone());
            }
        } else {
            let files = self.shut_files();
            news |= files.is_some();
            gone.extend(files);
        }
        for g in gone {
            g.await;
        }
        for (a, e) in &bad {
            tracing::warn!("couldn't listen on an address ({}): {e}", kind_of(&a.to_string()));
        }
        // Nobody is told about a door that stayed shut.
        ips.retain(|ip| !bad.iter().any(|b| b.0.ip() == *ip));
        news |= std::mem::replace(&mut *self.open.lock(), ips.clone()) != ips;
        if let Some(h) = &*host {
            h.set_addrs(self.advertised(h.addr.port()));
        }
        if news && let Ok(l) = self.link() {
            l.send(json!({"t":"hello","endpoint":self.peer_endpoint()}));
        }
        let has = |k: &str| nets.iter().any(|n| n.kind == k);
        let maybe = nets.iter().any(|n| kind_of(&crate::sock(n.ip, 1)) == "tailscale");
        let waits = s.tailscale_hosting && maybe && !has("tailscale");
        let missing = !s.networks.is_empty() && cfg!(windows) && !has("private");
        bad.is_empty() && !waits && !missing
    }
    /// What the Security page shows about this PC. Only what is really so right now.
    pub async fn security_view(self: &Arc<Self>) -> Value {
        let (nets, s) = (self.networks().await, self.store.settings());
        let mut listening = vec![];
        let mut add = |l: Vec<SocketAddr>, what: &str| {
            for a in l {
                let on = match nets.iter().find(|n| n.ip == a.ip()) {
                    _ if a.ip().is_loopback() => "here",
                    Some(n) => n.kind,
                    None => "private",
                };
                listening.push(json!({"addr": a.to_string(), "what": what, "on": on}));
            }
        };
        let (running, advise_two) = match &*self.host.lock().await {
            Some(h) => {
                add(h.doors(), "rooms");
                (true, !h.owner_two())
            }
            None => (false, false),
        };
        let (mut files, mut refused) = (vec![], json!({}));
        if let Some(p) = &*self.peer.lock() {
            (files, refused) = (p.doors.list(), p.doors.gate.view());
        }
        add(files, "files");
        let player = self.loopback_port.load(std::sync::atomic::Ordering::SeqCst);
        add(vec![([127, 0, 0, 1], player).into()], "player");
        json!({"running": running, "advise_two": advise_two, "halted": s.halted, "networks": nets, "listening": listening, "refused": refused, "internet": s.public_hosting,
            "tailscale_hosting": s.tailscale_hosting, "tailscale": self.tailscale().await.state, "firewall": firewall().await, "port": s.host_port, "peer_port": s.peer_port})
    }
    /// Closes what others fetch files through. What it returns resolves once the ports are shut.
    fn shut_files(&self) -> Option<Gone> {
        let p = self.peer.lock().take()?;
        p.doors.close();
        Some(p.doors.gone())
    }
    /// Called where files start or stop being shared.
    pub fn doors_soon(&self) {
        self.doors_knob.notify_one();
    }
    /// Closes everything, ends every session, invitation and ticket, and keeps it closed until the person starts again.
    pub async fn emergency_stop(self: &Arc<Self>) -> anyhow::Result<()> {
        // First of all remembered, so not even a crash halfway opens anything again.
        let mut s = self.store.settings();
        (s.halted, s.host_enabled, s.public_hosting) = (true, false, false);
        // A full disk is no reason to stay open: everything closes now, and what couldn't be written is said at the end.
        let kept = self.store.save_settings(&s);
        let mut gone = vec![];
        gone.extend(self.shut_files());
        self.watch_close();
        let dir = self.dirs.data.join("server");
        let mut g = self.host.lock().await;
        let r = match g.take() {
            Some(h) => {
                let r = h.stop_everything(&dir);
                gone.push(h.gone());
                r
            }
            // Hosting was off, but links and sessions would work again the next time.
            None if dir.join("server.db").exists() => match self.serve_here(([127, 0, 0, 1], 0).into()).await {
                Ok(h) => h.stop_everything(&dir),
                Err(e) => Err(e),
            },
            None => Ok(()),
        };
        // Again, now that nothing else opens or closes anything.
        gone.extend(self.shut_files());
        self.open.lock().clear();
        drop(g);
        for g in gone {
            g.await;
        }
        *self.host_view.lock() = None;
        let mut forgot = Ok(());
        for h in self.store.hosts().iter().filter(|h| h.own) {
            forgot = forgot.and(self.store.set_secret(&h.fp, None));
        }
        if let Some((_, t)) = self.link.lock().take() {
            t.abort();
        }
        for t in ["host", "conn", "settings"] {
            self.emit(json!({"t": t}));
        }
        kept.and(r).and(forgot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Settings;
    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }
    fn open(v: &[Network]) -> Vec<String> {
        v.iter().filter(|n| n.open).map(|n| n.ip.to_string()).collect()
    }
    #[test]
    fn reads_the_firewall_switch() {
        let v = |x: &str| read_switch(&format!("\r\nHKEY_LOCAL_MACHINE\\X\r\n    EnableFirewall    REG_DWORD    {x}\r\n\r\n"));
        assert_eq!((v("0x1"), v("0x0"), v("?"), read_switch("")), (Some(true), Some(false), None, None));
    }
    #[test]
    fn the_same_address_may_be_another_network() {
        let old = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(61)).unwrap();
        let k = |news, at| Known { ips: vec![ip("192.168.1.5")], news, at, profiles: Some(HashMap::new()) };
        let (now, home) = (std::time::Instant::now(), [ip("192.168.1.5")]);
        assert!(k(Some((1, 1)), old).holds(&home, Some((1, 1))) && k(Some((1, 1)), now).holds(&home, Some((1, 9))));
        assert!(!k(Some((1, 1)), now).holds(&home, Some((2, 1))), "an address went and came back");
        assert!(!k(Some((1, 1)), old).holds(&home, Some((1, 9))));
        assert!(!k(None, old).holds(&home, None), "not told, so asked again now and then");
        assert!(!k(Some((1, 1)), now).holds(&[ip("192.168.1.6")], Some((1, 1))));
        assert!(news::count().is_some());
    }
    /// Needs an administrator, as on GitHub's own PCs. Elsewhere it says that it did nothing.
    #[cfg(windows)]
    #[test]
    fn windows_tells_when_an_address_comes() {
        let was = news::count().unwrap();
        let sh = |a: &str| {
            let all = ["interface", "ipv4", a, "address", "Loopback Pseudo-Interface 1", "10.77.0.1"];
            let mask: &[&str] = if a == "add" { &["255.255.255.255"] } else { &[] };
            std::process::Command::new(tools::system32("netsh.exe").unwrap()).args(all).args(mask).status().unwrap().success()
        };
        if !sh("add") {
            return println!("not an administrator, so nothing was tried");
        }
        let told = (0..100).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(100));
            news::count().unwrap().0 != was.0
        });
        sh("delete");
        assert!(told);
    }
    #[test]
    fn nothing_is_open_until_somebody_says_so() {
        let all = [
            ("Wi-Fi", "192.168.1.5", 24),
            ("Wi-Fi", "2a01:4f8::5", 64),
            ("Wi-Fi", "fe80::1", 64),
            ("Company VPN", "10.8.0.2", 16),
            ("Tailscale", "100.101.2.3", 32),
            ("Tailscale", "fd7a:115c:a1e0::3", 128),
            ("Phone", "100.72.9.9", 30),
            ("lo", "127.0.0.1", 8),
        ]
        .map(|(n, a, b)| (n.to_string(), ip(a), b));
        let known = read_profiles(&json!([
            {"InterfaceAlias": "Wi-Fi", "Name": "Home", "InstanceID": "{1}", "NetworkCategory": 1},
            {"InterfaceAlias": "Company VPN", "Name": "Work", "InstanceID": "{2}", "NetworkCategory": 0},
        ]));
        let tail = ["100.101.2.3".to_string(), "fd7a:115c:a1e0::3".into()];
        let mut s = Settings { tailscale_hosting: false, ..Default::default() };
        assert!(open(&look(&all, Some(&known), &tail, &s)).is_empty());
        s.tailscale_hosting = true;
        assert!(Settings::default().tailscale_hosting && Settings::default().networks.is_empty());
        let l = look(&all, Some(&known), &tail, &s);
        assert_eq!(open(&l), ["100.101.2.3", "fd7a:115c:a1e0::3"], "not the phone network with the same kind of address");
        assert!(open(&look(&all, Some(&known), &[], &s)).is_empty(), "nor when Tailscale doesn't confirm it");
        // One network by name: not the other adapters, and not another network with the same numbers.
        let home = l.iter().find(|n| n.name == "Home").unwrap();
        assert!(!home.public && l.iter().find(|n| n.name == "Work").unwrap().public);
        s.networks = vec![home.key.clone()];
        s.tailscale_hosting = false;
        assert_eq!(open(&look(&all, Some(&known), &tail, &s)), ["192.168.1.5"]);
        let cafe = read_profiles(&json!({"InterfaceAlias": "Wi-Fi", "Name": "Home", "InstanceID": "{9}", "NetworkCategory": 0}));
        assert!(open(&look(&all, Some(&cafe), &tail, &s)).is_empty());
        let w = who(home, false);
        assert!(w.iter().any(|n| n.holds(ip("192.168.1.9"))) && !w.iter().any(|n| n.holds(ip("192.168.2.9"))));
        // The internet has a setting of its own, and an emergency stop beats everything.
        s.public_hosting = true;
        let l = look(&all, Some(&known), &tail, &s);
        assert!(open(&l).contains(&"2a01:4f8::5".to_string()) && who(home, true).iter().any(|n| n.holds(ip("8.8.8.8"))));
        s.halted = true;
        s.tailscale_hosting = true;
        assert!(open(&look(&all, Some(&known), &tail, &s)).is_empty());
    }
}
