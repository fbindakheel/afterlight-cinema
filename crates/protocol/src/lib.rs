//! Wire types shared by the coordination server, the desktop engine and (via ts-rs) the UI.
//! Regenerate the TypeScript with `cargo test -p afterlight-protocol`.
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub mod request;

/// Dependency traces can contain raw HTTP headers and WebSocket messages.
pub fn diagnostic_target(target: &str) -> bool {
    matches!(
        target.split("::").next(),
        Some(
            "afterlight_cinema"
                | "afterlight_devbridge"
                | "afterlight_engine"
                | "afterlight_protocol"
                | "afterlight_server"
                | "afterlight_sync"
        )
    )
}

/// The edition of the rules apps and hosts follow when they talk. It goes up when both sides have to change together.
/// 1: up to 0.5, which sends nothing about it. 2: 0.6, with two-step sign-in, letting people in, and tokens that change.
/// 3: 0.7, which can claim a server that runs by itself and set up the two-step sign-in its owner needs.
pub const WIRE: u32 = 3;
/// The oldest edition anyone still talks to, as a host, as a guest or as someone who shares a film.
pub const OLDEST: u32 = 2;

/// Integrity unit for transfers. Every chunk is verified before it is written or played.
pub const CHUNK: u64 = 4 * 1024 * 1024;

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// The same clock, but it never jumps: a PC correcting its time in the middle of a film moves nothing.
/// Everything about *when* the room plays uses this one.
pub fn steady_ms() -> i64 {
    static START: std::sync::OnceLock<(std::time::Instant, i64)> = std::sync::OnceLock::new();
    let (t, wall) = START.get_or_init(|| (std::time::Instant::now(), now_ms()));
    wall + t.elapsed().as_millis() as i64
}

/// Whether another PC may be told to connect here: one computer, by number or name, with a port. Nothing else fits in,
/// so an address can't smuggle in a path or a sign-in.
pub fn is_address(a: &str) -> bool {
    if a.len() > 100 {
        return false;
    }
    if let Ok(s) = a.parse::<std::net::SocketAddr>() {
        let ip = s.ip().to_canonical();
        let wide = matches!(ip, std::net::IpAddr::V4(v) if v.is_broadcast() || v.is_link_local() || v.octets()[0] == 0);
        return s.port() > 0 && !(ip.is_unspecified() || ip.is_multicast() || wide);
    }
    let Some((name, port)) = a.rsplit_once(':') else { return false };
    let plain = |c: u8| c.is_ascii_alphanumeric() || c == b'-' || c == b'.';
    // A name ends in letters. What ends in digits would be a number in disguise.
    let end = name.rsplit('.').next().unwrap_or("");
    port.parse::<u16>().is_ok_and(|p| p > 0)
        && name.bytes().all(plain)
        && !name.starts_with(['-', '.'])
        && end.bytes().next().is_some_and(|c| c.is_ascii_alphabetic())
}
/// What names a file everywhere: 64 lowercase hexadecimal digits, so it is always safe as a file name too.
pub fn is_hash(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}
/// Whoever sends a film's description, the host included, can't make its name a path.
fn hash_only<'a, D: serde::Deserializer<'a>>(d: D) -> Result<String, D::Error> {
    let s = String::deserialize(d)?;
    if is_hash(&s) { Ok(s) } else { Err(serde::de::Error::custom("not a file's fingerprint")) }
}

macro_rules! wire { ($($i:item)*) => { $(
    #[derive(Debug, Clone, Serialize, Deserialize, TS)]
    #[ts(export, export_to = "../../../packages/shared-types/")]
    $i
)* } }

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export, export_to = "../../../packages/shared-types/")]
pub enum Role {
    Member,
    Moderator,
    Owner,
}

impl Role {
    pub fn parse(s: &str) -> Role {
        match s {
            "owner" => Role::Owner,
            "moderator" => Role::Moderator,
            _ => Role::Member,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Owner => "owner",
            Role::Moderator => "moderator",
            Role::Member => "member",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export, export_to = "../../../packages/shared-types/")]
pub enum Ready {
    #[default]
    Idle,
    Missing,
    Downloading,
    Buffering,
    Ready,
}

/// How someone gets the film. The clock everybody follows is the same for all four.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export, export_to = "../../../packages/shared-types/")]
pub enum How {
    Stream,
    /// Watching a download while it arrives.
    Progressive,
    Download,
    Local,
}

/// From `from` on (in the file's own time), a line at `t` belongs at `t * scale + offset`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../packages/shared-types/")]
pub struct Piece {
    pub from: f64,
    pub scale: f64,
    pub offset: f64,
}

wire! {
    pub struct User {
        pub id: String, pub username: String, pub display_name: String,
        pub avatar: Option<String>, pub status: String, pub online: bool,
    }
    /// Minimum role needed for each action.
    #[serde(default)]
    pub struct Perms {
        pub upload: Role, pub download: Role, pub play: Role, pub pause: Role, pub seek: Role,
        pub queue: Role, pub delete_media: Role, pub invite: Role, pub manage: Role, pub voice: Role,
    }
    pub struct Member {
        pub user: User, pub role: Role, pub ready: Ready, pub progress: f64,
        pub in_room: bool, pub in_voice: bool, pub muted: bool, pub deafened: bool,
        #[serde(default)] pub watch: Watching,
        /// When their connection dropped, until they return or leave on purpose.
        #[serde(default)] #[ts(type = "number | null")] pub lost: Option<i64>,
        #[serde(default)] pub net: Option<Net>,
    }
    /// What one person's computer is doing to get the current film on screen.
    #[derive(Default, PartialEq)]
    #[serde(default)]
    pub struct Watching {
        pub how: Option<How>,
        /// choosing | asking | waiting | connecting | buffering | downloading | verifying | ready | failed, or empty from older versions
        pub stage: String,
        /// Bytes per second and seconds left, while downloading.
        pub speed: f64, pub eta: Option<f64>,
        /// Picture height, when they stream a lower quality than the original.
        pub quality: Option<u32>,
    }
    /// How someone's PC reaches the host, as measured there. No addresses, so nobody learns where others live.
    #[derive(Default, PartialEq)]
    #[serde(default)]
    pub struct Net {
        /// local | lan | tailscale-direct | tailscale-relay | tailscale | virtual | public
        pub kind: String,
        /// Milliseconds there and back, and how much that varies.
        pub rtt: Option<f64>, pub jitter: Option<f64>,
        /// Bytes per second, from the last measured transfer.
        pub speed: Option<f64>,
        /// Times the connection dropped since the app opened.
        pub drops: u32,
        #[ts(type = "number")] pub at: i64,
    }
    /// What the people who run a room allow. Checked on the host.
    #[derive(PartialEq)]
    #[serde(default)]
    pub struct Rules {
        pub stream: bool, pub download: bool, pub progressive: bool, pub local: bool,
        /// Keeping a copy needs a yes from someone who runs the room, or from whoever shared the file.
        pub approve: bool,
        /// Downloads in this room at the same time. 0 means no limit.
        pub max_downloads: u32,
        /// Whether people who downloaded a file may also send it on.
        pub share_copies: bool,
        pub wait_ready: bool,
    }
    /// Someone's request to keep a copy, as the people deciding see it.
    pub struct Ask {
        pub user: String, pub media: String,
        /// asked | granted | denied | paused | done
        pub state: String,
        pub done: f64, pub speed: f64, pub active: bool,
        #[ts(type = "number")] pub at: i64,
    }
    pub struct RoomSummary {
        pub id: String, pub name: String, pub description: String, pub artwork: Option<String>,
        pub temporary: bool, pub member_count: u32, pub online: Vec<User>, pub unread: u32,
        pub now_playing: Option<String>, pub now_playing_media: Option<String>, pub playing: bool,
        /// How many people wait to be let in, for those who can let them.
        #[serde(default)] pub waiting: u32,
    }
    pub struct Room {
        pub id: String, pub name: String, pub description: String, pub artwork: Option<String>,
        pub temporary: bool, pub has_password: bool, pub member_limit: u32,
        pub autoplay: bool, pub smart_pause: bool, pub pause_on_leave: bool, pub perms: Perms, pub my_role: Role,
        #[serde(default)] pub rules: Rules,
        /// Someone who runs the room lets each new person in.
        #[serde(default)] pub ask: bool,
        pub members: Vec<Member>, pub playback: Playback, pub queue: Vec<String>,
        #[ts(type = "number")] pub server_time: i64,
    }
    /// Where the times for the opening and the credits come from.
    #[derive(Default, PartialEq)]
    #[serde(default)]
    pub struct Marks {
        /// How sure the search was, in percent. Nothing when a person set the times.
        pub intro_sure: Option<u32>, pub credits_sure: Option<u32>,
        /// Set when something follows the credits.
        pub credits_end: Option<f64>,
        /// A person decided, also when they decided there is none. A search never changes that.
        pub intro_by_hand: bool, pub credits_by_hand: bool,
    }
    #[derive(Default)]
    pub struct Media {
        pub id: String, pub room: String,
        #[serde(deserialize_with = "hash_only")] pub hash: String,
        #[ts(type = "number")] pub size: u64,
        pub name: String, pub kind: String, pub title: String,
        pub season: Option<u32>, pub episode: Option<u32>, pub year: Option<u32>,
        pub info: MediaInfo, pub uploader: String,
        #[ts(type = "number")] pub created: i64,
        /// Users whose computers currently hold a verified copy and are online.
        pub online_sources: Vec<String>,
        pub all_sources: Vec<String>,
        pub subs: Vec<SubMeta>,
        pub intro: Option<(f64, f64)>, pub credits: Option<f64>,
        #[serde(default)] pub marks: Marks,
        pub rating: Option<f64>, pub my_rating: Option<u32>,
    }
    #[derive(Default)]
    #[serde(default)]
    pub struct MediaInfo {
        pub duration: f64, pub width: u32, pub height: u32, pub vcodec: String, pub acodec: String,
        pub hdr: Option<String>, pub audio: Vec<TrackInfo>, pub text: Vec<TrackInfo>, pub chapters: u32,
    }
    #[derive(Default)]
    #[serde(default)]
    pub struct TrackInfo {
        pub index: u32, pub lang: String, pub title: String, pub codec: String,
        pub forced: bool, pub sdh: bool, pub signs: bool, pub default: bool, pub channels: u32,
    }
    #[derive(Default)]
    #[serde(default)]
    pub struct SubMeta {
        pub id: String, pub lang: String, pub format: String,
        /// embedded | sidecar | asr | translated | edited | imported
        pub origin: String, pub detail: String, pub flagged: u32, pub cues: u32,
        /// Who added it.
        pub by: String,
        /// Grows when the text is replaced, so nobody fetches an unchanged file twice.
        pub rev: u32,
        /// Timing for everyone in the room, kept beside the original file: a match, then a shift in seconds.
        pub pieces: Vec<Piece>, pub shift: f64,
        /// How certain an automatic match was, out of 100. Absent when nobody matched it.
        pub confidence: Option<u32>,
        /// How much of the film it covers, from 0 to 1, while it is still being made. Absent when it is complete.
        #[serde(default)] pub part: Option<f64>,
    }
    /// The authoritative playback anchor: at server time `at`, the position was `position`.
    pub struct Playback {
        pub media: Option<String>, pub position: f64, pub paused: bool, pub speed: f64,
        #[ts(type = "number")] pub at: i64,
        #[ts(type = "number")] pub rev: u64,
        pub host: Option<String>,
        /// People the room is waiting for under smart pause. Non-empty means playback is held.
        pub holding: Vec<String>,
        /// Chosen but not started: it begins by itself once everyone in the room is ready.
        #[serde(default)] pub lobby: bool,
        /// Who starts together at `at`, after a countdown they all see. Everyone else joins when they can.
        #[serde(default)] pub starters: Vec<String>,
        /// Somebody pressed Start now, so people who aren't ready no longer hold it up.
        #[serde(default)] pub by_hand: bool,
    }
    pub struct Message {
        pub id: String, pub room: String, pub author: User, pub text: String,
        pub reply_to: Option<String>, pub media_time: Option<f64>, pub media: Option<String>,
        pub image: Option<String>, pub attachment: Option<String>,
        #[ts(type = "number")] pub created: i64, pub edited: bool,
        pub reactions: Vec<Reaction>,
    }
    /// Someone with an invitation, waiting to be let in.
    pub struct Knock { pub user: User, #[ts(type = "number")] pub at: i64 }
    pub struct Reaction { pub emoji: String, pub users: Vec<String> }
    pub struct WatchItem {
        pub id: String, pub title: String, pub kind: String, pub genre: String,
        pub year: Option<u32>, pub minutes: Option<u32>, pub note: String, pub added_by: String,
        pub votes: Vec<String>, pub watched: bool,
    }
    pub struct Party { pub id: String, pub room: String, pub room_name: String, pub title: String, #[ts(type = "number")] pub at: i64 }
    /// A film, series or anime in a list. `key` names it at its source, such as `tmdb-movie:438631`.
    #[derive(Default)]
    #[serde(default)]
    pub struct Card {
        pub key: String,
        /// movie | tv | anime
        pub kind: String,
        /// False for a single film, including an anime film.
        pub series: bool,
        pub title: String, pub original: String, pub year: Option<u32>,
        pub poster: Option<String>, pub backdrop: Option<String>, pub overview: String, pub genres: Vec<String>,
        /// The source's own community score, out of 10.
        pub score: Option<f64>,
        pub mine: Option<Mine>,
        /// Average and number of friends' ratings the reader may see.
        pub friends: Option<(f64, u32)>,
    }
    /// One person's own record of a title.
    #[derive(Default)]
    #[serde(default)]
    pub struct Mine {
        pub watched: bool, pub rating: Option<u32>, pub favorite: bool, pub wanted: bool, pub review: String,
        /// private | friends | public
        pub visibility: String,
        pub last: Option<String>, pub times: u32,
        #[ts(type = "number | null")] pub rated_at: Option<i64>,
    }
    #[derive(Default)]
    #[serde(default)]
    pub struct Person { pub name: String, pub role: String, pub photo: Option<String> }
    pub struct Watch { pub id: String, pub day: Option<String> }
    pub struct FriendRating {
        pub user: User, pub rating: Option<u32>, pub review: String, pub favorite: bool, pub last: Option<String>,
    }
    #[derive(Default)]
    #[serde(default)]
    pub struct TitleInfo {
        pub card: Card, pub released: Option<String>, pub runtime: Option<u32>,
        pub seasons: Option<u32>, pub episodes: Option<u32>, pub language: String, pub status: String,
        pub cast: Vec<Person>, pub makers: Vec<Person>, pub link: Option<String>,
        pub related: Vec<Card>, pub recommended: Vec<Card>,
        pub watches: Vec<Watch>, pub friends: Vec<FriendRating>,
    }
    /// How to reach a member's media server directly.
    pub struct Endpoint { pub addrs: Vec<String>, pub fp: String }
    pub struct Source { pub user: String, pub endpoint: Option<Endpoint> }
    /// Everything a friend needs to find and authenticate the host, packed in the invitation link.
    pub struct InviteLink { pub h: Vec<String>, pub f: String, pub c: String }
}

impl Default for Perms {
    fn default() -> Self {
        use Role::*;
        Perms {
            upload: Member,
            download: Member,
            play: Member,
            pause: Member,
            seek: Member,
            queue: Member,
            delete_media: Moderator,
            invite: Member,
            manage: Moderator,
            voice: Member,
        }
    }
}

impl Default for Rules {
    /// What rooms made before these rules existed keep doing.
    fn default() -> Self {
        Rules {
            stream: true,
            download: true,
            progressive: true,
            local: true,
            approve: false,
            max_downloads: 0,
            share_copies: true,
            wait_ready: true,
        }
    }
}
impl Rules {
    pub fn for_new_rooms() -> Self {
        Rules { approve: true, max_downloads: 3, ..Default::default() }
    }
}

impl Default for Playback {
    fn default() -> Self {
        Playback {
            media: None,
            position: 0.0,
            paused: true,
            speed: 1.0,
            at: 0,
            rev: 0,
            host: None,
            holding: vec![],
            lobby: false,
            starters: vec![],
            by_hand: false,
        }
    }
}

impl InviteLink {
    pub fn encode(&self) -> String {
        format!("afterlight://join/{}", B64.encode(serde_json::to_vec(self).unwrap()))
    }
    /// Reads a link that anybody may have written: pasted, clicked in a browser, or wrapped in a web page's address.
    /// Only a complete and harmless one comes back.
    pub fn decode(s: &str) -> Option<InviteLink> {
        let s = s.trim().trim_matches(['<', '>', '"']);
        if s.len() > 4096 {
            return None;
        }
        let head = "afterlight://join/";
        let raw = match s.get(..head.len()) {
            Some(h) if h.eq_ignore_ascii_case(head) => &s[head.len()..],
            _ if s.starts_with("https://") => s.split_once("/join/#")?.1,
            _ => s,
        };
        let l: InviteLink = serde_json::from_slice(&B64.decode(raw.trim_end_matches('/')).ok()?).ok()?;
        let addr = |a: &String| {
            let port = a.rsplit_once(':').and_then(|(h, p)| (!h.is_empty()).then(|| p.parse::<u16>().ok())?);
            a.len() <= 260
                && port.is_some_and(|p| p > 0)
                && a.bytes().all(|b| b.is_ascii_alphanumeric() || b".:-_[]%".contains(&b))
        };
        let plain = |s: &str, most| (1..=most).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        let ok = (1..=16).contains(&l.h.len()) && l.h.iter().all(addr) && plain(&l.f, 128) && plain(&l.c, 32);
        ok.then_some(l)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_address_is_one_computer() {
        for a in ["192.168.1.4:47800", "[fd7a:115c:a1e0::1]:47800", "cinema.example.org:47800", "layla-pc:1"] {
            assert!(is_address(a), "{a}");
        }
        for a in [
            "",
            "x",
            "a.b:0",
            "0.0.0.0:80",
            "255.255.255.255:80",
            "224.0.0.1:80",
            "169.254.169.254:80",
            "[::]:1",
            "[ff02::1]:1",
            "evil.org/x?:80",
            "user@evil.org:80",
            "evil.org#:80",
            "127.0.0.0x1:80",
            "a b:80",
            "x:99999",
            "[::ffff:169.254.169.254]:80",
        ] {
            assert!(!is_address(a), "{a}");
        }
    }
    #[test]
    fn a_fingerprint_is_never_a_path() {
        let read = |h: &str| {
            let mut v = serde_json::to_value(Media { hash: "a".repeat(64), ..Default::default() }).unwrap();
            v["hash"] = h.into();
            serde_json::from_value::<Media>(v).is_ok()
        };
        assert!(read(&"0f".repeat(32)));
        let up = format!("..\\{}", "a".repeat(61));
        for bad in ["", "a", "../../x", r"\\server\share\x", r"C:\x", &"A".repeat(64), &"g".repeat(64), &up, &"a".repeat(65)] {
            assert!(!read(bad), "{bad}");
        }
    }
    #[test]
    fn invite_roundtrip() {
        let l = InviteLink { h: vec!["100.64.0.1:47800".into()], f: "ab".into(), c: "K7QM-2XPA".into() };
        let d = InviteLink::decode(&l.encode()).unwrap();
        assert_eq!((d.h, d.f, d.c), (l.h, l.f, l.c));
        let raw = l_encoded(&["100.64.0.1:47800", "[fd7a::1]:47800", "pc.example.ts.net:47800"], "ab", "K7QM-2XPA");
        for s in [
            raw.clone(),
            format!("  {raw}/ "),
            format!("<{raw}>"),
            raw.replace("afterlight", "AfterLight"),
            raw.replace("afterlight://join/", "https://example.github.io/afterlight-cinema/join/#"),
            raw.replace("afterlight://join/", ""),
        ] {
            assert_eq!(InviteLink::decode(&s).unwrap().h.len(), 3, "{s}");
        }
    }
    fn l_encoded(h: &[&str], f: &str, c: &str) -> String {
        InviteLink { h: h.iter().map(|s| s.to_string()).collect(), f: f.into(), c: c.into() }.encode()
    }
    #[test]
    fn a_link_from_a_stranger_can_do_nothing_but_invite() {
        let bad = |s: &str| assert!(InviteLink::decode(s).is_none(), "{s}");
        for s in [
            "",
            "afterlight://join/",
            "afterlight://join/%%%",
            "afterlight://join/../../x",
            "afterlight://run/calc.exe",
            "afterlight:",
            "https://example.com/other#abc",
            "file:///c:/windows/system32/calc.exe",
            "--flag",
            "أهلا",
            "afterlight://jo\u{301}in/abc",
        ] {
            bad(s);
        }
        let ok = "100.64.0.1:47800";
        for h in [
            "",
            "nowhere",
            "host:0",
            "host:99999",
            ":80",
            "a b:80",
            "\\\\server\\share:80",
            "x\"&calc:80",
            "http://x/:80",
            "a@b:80",
        ] {
            bad(&l_encoded(&[h], "ab", "K7QM-2XPA"));
        }
        bad(&l_encoded(&[], "ab", "K7QM-2XPA"));
        bad(&l_encoded(&[ok; 17], "ab", "K7QM-2XPA"));
        bad(&l_encoded(&[ok], "", "K7QM-2XPA"));
        bad(&l_encoded(&[ok], "../ab", "K7QM-2XPA"));
        bad(&l_encoded(&[ok], "ab", "'; DROP TABLE rooms"));
        bad(&format!("afterlight://join/{}", "A".repeat(5000)));
    }
}
