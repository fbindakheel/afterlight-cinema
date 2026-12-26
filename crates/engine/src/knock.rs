//! Joining by an address instead of a link: reading what a person typed or pasted, and asking who answers there.
//! Nothing about this person is sent before the answer's fingerprint was confirmed.
use crate::{Engine, paths::kind_of, tls};
use afterlight_protocol::{InviteLink, OLDEST, WIRE, is_address, is_hash};
use anyhow::{Result, anyhow, bail};
use serde_json::{Value, json};
use std::{io::ErrorKind, net::IpAddr, time::Duration};

/// Where a server that runs by itself listens unless its owner chose another port.
pub const PORT: u16 = 47800;
pub const OTHER: &str = "A different server answers at this address than the one in your invitation, so nothing was sent to it. Ask for a new invitation, and compare the fingerprint before you use it.";

/// `100.64.1.2`, `100.64.1.2:47800`, `cinema.tail1234.ts.net`, `fd7a::1` or `[fd7a::1]:47800`, always with a port in the end.
pub fn address(s: &str) -> Option<String> {
    let s = s.trim().trim_end_matches('/');
    let s = s.strip_prefix("https://").unwrap_or(s);
    if let Ok(ip) = s.trim_matches(['[', ']']).parse::<IpAddr>() {
        return Some(crate::sock(ip, PORT)).filter(|a| is_address(a));
    }
    let a = if s.contains(':') { s.to_string() } else { format!("{s}:{PORT}") };
    is_address(&a).then(|| a.to_lowercase())
}
/// What an invitation says, however it was pasted: a link, the whole message around it, or its parts line by line.
#[derive(Default, Debug, PartialEq)]
pub struct Said {
    pub addrs: Vec<String>,
    pub fp: Option<String>,
    pub code: Option<String>,
}
pub fn read(text: &str) -> Said {
    let mut said = Said::default();
    if text.len() > 8192 {
        return said;
    }
    // One thing alone: a link, or an address without a port.
    if let Some(l) = text
        .split_whitespace()
        .find_map(|w| w.contains("/join/").then(|| InviteLink::decode(w))?)
        .or_else(|| InviteLink::decode(text))
    {
        return Said { addrs: l.h, fp: Some(l.f.to_lowercase()), code: Some(l.c) };
    }
    if let Some(a) = address(text) {
        said.addrs.push(a);
        return said;
    }
    for line in text.lines() {
        // Fingerprints are easier to compare in groups, so people copy them that way too.
        let hex: String = line
            .rsplit_once(": ")
            .map_or(line, |x| x.1)
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .to_lowercase();
        if is_hash(&hex) {
            said.fp = Some(hex);
            continue;
        }
        for w in
            line.split(|c: char| c.is_whitespace() || c == ',').map(|w| w.trim_matches(['\u{22}', '\u{27}', '(', ')', '.', ';']))
        {
            let groups: Vec<&str> = w.split('-').collect();
            if groups.len() == 4 && groups.iter().all(|g| g.len() == 4 && g.bytes().all(|b| b.is_ascii_alphanumeric())) {
                said.code = Some(w.to_uppercase());
            } else if w.contains([':', '.'])
                && !w.ends_with(':')
                && w.parse::<f64>().is_err()
                && let Some(a) = address(w)
                && said.addrs.len() < 8
            {
                said.addrs.push(a);
            }
        }
    }
    said
}

/// Why nobody answered, as far as one attempt can tell.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Why {
    /// The PC is there and says that nothing listens on that port.
    Off,
    /// Nothing came back at all.
    Silent,
    /// The name leads nowhere.
    Name,
    /// Something answers, but not a room server.
    Stranger,
}
/// The fingerprint of whoever answers at an address, and which edition of the rules they follow. It is only told
/// that somebody asked.
pub async fn peek(addr: &str) -> Result<(String, u32), Why> {
    let to = tokio::net::TcpStream::connect(addr);
    match tokio::time::timeout(Duration::from_secs(6), to).await {
        Ok(Ok(_)) => {}
        Ok(Err(e)) if e.kind() == ErrorKind::ConnectionRefused => return Err(Why::Off),
        Ok(Err(_)) if addr.rsplit_once(':').is_some_and(|x| x.0.trim_matches(['[', ']']).parse::<IpAddr>().is_err()) => {
            return Err(Why::Name);
        }
        _ => return Err(Why::Silent),
    }
    let (http, seen) = tls::looking();
    let r = http.post(format!("https://{addr}/api/ping")).json(&json!({})).timeout(Duration::from_secs(8)).send().await;
    let fp = seen.lock().clone();
    match (r, fp) {
        // 0.5 and older say nothing about it, and neither does a web server that happens to be there.
        (Ok(r), Some(fp)) if r.headers().contains_key(afterlight_server::WIRE_HEADER) => {
            Ok((fp, afterlight_server::wire_of(r.headers())))
        }
        _ => Err(Why::Stranger),
    }
}

impl Engine {
    /// What would help, once every address stayed without the right answer.
    pub async fn no_answer(&self, addrs: &[String]) -> anyhow::Error {
        let mut why = vec![];
        for a in addrs.iter().take(4) {
            match peek(a).await {
                Ok(_) => return anyhow!(OTHER),
                Err(w) => why.push(w),
            }
        }
        let private = addrs.iter().any(|a| kind_of(a) == "tailscale");
        let state = if private { self.tailscale().await.state } else { String::new() };
        let help = match (private, state.as_str()) {
            (true, "missing") => {
                "This host can be reached through Tailscale, which isn't installed on this PC. Install it, ask the host to share their PC with you, then try again."
            }
            (true, "login") => "Tailscale is installed but you aren't signed in to it. Sign in, then try again.",
            (true, "stopped") => "Tailscale is installed but not connected. Open it and connect, then try again.",
            _ if why.contains(&Why::Stranger) => {
                "Something else answers at that address, not a room. Check the address and the port."
            }
            _ if why.contains(&Why::Off) => {
                "That PC is on, but no room is open on that port. Ask the host to start Afterlight or its server, and check the port."
            }
            _ if why.iter().all(|w| *w == Why::Name) => {
                "That name leads nowhere. Check the spelling. Tailscale names only work while Tailscale is connected on this PC."
            }
            (true, _) => {
                "Tailscale is on, but that PC doesn't answer. It may be off, not shared with you in Tailscale, or its firewall may block the port."
            }
            _ => {
                "Nothing came back. The PC may be off, or its firewall may block the port. If you aren't on the same network, the easiest fix is Tailscale on both PCs."
            }
        };
        anyhow!("Couldn't reach the host. {help}")
    }

    /// Asks who is at an address, for the person to confirm. Something that was pasted whole needs no question.
    pub async fn knock(&self, text: &str) -> Result<Value> {
        let said = read(text);
        let Some(first) = said.addrs.first() else {
            bail!(
                "That isn't an address or an invitation. An address looks like 100.101.102.103 or cinema.example.ts.net, with :{PORT} or another port at the end."
            );
        };
        let mut found = None;
        for a in &said.addrs {
            if let Ok(x) = peek(a).await {
                // The invitation's own fingerprint counts for more than whoever answers first.
                let right = said.fp.as_ref().is_none_or(|f| *f == x.0);
                if right || found.is_none() {
                    found = Some((a.clone(), x.0, x.1));
                }
                if right {
                    break;
                }
            }
        }
        let Some((addr, fp, wire)) = found else { return Err(self.no_answer(&said.addrs).await) };
        if said.fp.as_ref().is_some_and(|f| *f != fp) {
            bail!("{OTHER}");
        }
        if wire < OLDEST {
            bail!("{}", crate::net::OLD_HOST);
        }
        let hosts = self.store.hosts();
        let known = hosts.iter().find(|h| h.fp == fp);
        // Another server than last time at the same address: worth a warning even if a person can explain it.
        let before = hosts.iter().find(|h| h.fp != fp && !h.own && h.addrs.iter().any(|a| said.addrs.contains(a)));
        Ok(json!({"addr": addr, "asked": first, "fp": fp, "sure": said.fp.is_some(), "code": said.code, "newer": wire > WIRE,
            "known": known.map(|h| json!({"name": h.name, "username": h.username, "signed": self.store.secret(&h.fp).is_some()})),
            "before": before.map(|h| json!({"name": h.name, "fp": h.fp}))}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn addresses_people_type() {
        for (t, want) in [
            ("100.101.102.103", "100.101.102.103:47800"),
            (" 100.101.102.103:9000 ", "100.101.102.103:9000"),
            ("cinema", "cinema:47800"),
            ("Cinema.Tail1234.ts.net", "cinema.tail1234.ts.net:47800"),
            ("cinema.tail1234.ts.net:47801/", "cinema.tail1234.ts.net:47801"),
            ("https://cinema.ts.net:1", "cinema.ts.net:1"),
            ("fd7a:115c:a1e0::5", "[fd7a:115c:a1e0::5]:47800"),
            ("[fd7a:115c:a1e0::5]", "[fd7a:115c:a1e0::5]:47800"),
            ("[fd7a:115c:a1e0::5]:80", "[fd7a:115c:a1e0::5]:80"),
        ] {
            assert_eq!(address(t).as_deref(), Some(want), "{t}");
        }
        for t in [
            "",
            "0.0.0.0",
            "255.255.255.255",
            "1.2.3",
            "1.2.3.4:0",
            "1.2.3.4:x",
            "a b",
            "me@evil.org",
            "x/y",
            "http://x",
            "169.254.169.254",
            "a:b:c",
        ] {
            assert_eq!(address(t), None, "{t}");
        }
    }
    #[test]
    fn invitations_however_they_are_pasted() {
        let fp = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";
        let l = InviteLink {
            h: vec!["100.64.0.1:47800".into(), "[fd7a::1]:47800".into()],
            f: fp.into(),
            c: "ABCD-EFGH-JKLM-NPQR".into(),
        };
        let want = Said { addrs: l.h.clone(), fp: Some(fp.into()), code: Some(l.c.clone()) };
        assert_eq!(read(&l.encode()), want);
        assert_eq!(read(&format!("Join \"Friday\" with me!\n{}\nsee you at 8:30", l.encode())), want);
        let grouped =
            fp.as_bytes().chunks(4).map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join(" ").to_uppercase();
        let parts = format!(
            "Room: Film 2.0\r\nAddress: 100.64.0.1:47800, [fd7a::1]:47800\r\nRoom code: abcd-efgh-jklm-npqr\r\nFingerprint: {grouped}\r\n"
        );
        assert_eq!(read(&parts), want);
        assert_eq!(read("100.64.0.1"), Said { addrs: vec!["100.64.0.1:47800".into()], ..Default::default() });
        assert_eq!(read("hello there, how are you?"), Said::default());
        assert_eq!(read(&"100.64.0.1 ".repeat(2000)), Said::default());
    }
    #[tokio::test]
    async fn who_answers() {
        let s = afterlight_server::start(None, "127.0.0.1:0".parse().unwrap()).await.unwrap();
        assert_eq!(peek(&s.addr.to_string()).await, Ok((s.fingerprint.clone(), WIRE)));
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = l.local_addr().unwrap().to_string();
        let t = tokio::spawn(async move {
            loop {
                let (mut s, _) = l.accept().await.unwrap();
                let _ = tokio::io::AsyncWriteExt::write_all(&mut s, b"HTTP/1.1 200 OK\r\n\r\n").await;
            }
        });
        assert_eq!(peek(&at).await, Err(Why::Stranger));
        t.abort();
        let _ = t.await;
        assert_eq!(peek(&at).await, Err(Why::Off));
        assert_eq!(peek("no-such-name.invalid:1").await, Err(Why::Name));
    }
}
