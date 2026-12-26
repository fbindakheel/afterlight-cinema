//! The setup code: whoever shows it first becomes the owner of a server nobody has claimed yet.
use crate::{auth, sha256_hex};
use std::time::{Duration, Instant};

/// Long enough to walk to another PC, short enough that a forgotten one is worth nothing.
pub const LIFE: Duration = Duration::from_secs(30 * 60);
/// The code can't be guessed, so this many wrong ones only mean that somebody is trying.
const WRONG: u32 = 20;

pub struct Setup {
    code: String,
    /// None inside the app, which uses the code itself and shows it to nobody.
    until: Option<Instant>,
    wrong: u32,
    void: bool,
}
impl Setup {
    pub fn new(life: Option<Duration>) -> Self {
        Setup { code: auth::invite_code(), until: life.map(|l| Instant::now() + l), wrong: 0, void: false }
    }
    pub fn renew(&mut self) {
        *self = Self::new(Some(LIFE));
    }
    /// The code and how many seconds it still counts, if it does.
    pub fn view(&self) -> Option<(&str, Option<u64>)> {
        let left = self.until.map(|u| u.saturating_duration_since(Instant::now()).as_secs());
        (!self.void && left != Some(0)).then_some((&self.code, left))
    }
    /// Whether this is the code, whatever became of it since.
    pub fn is(&self, code: &str) -> bool {
        sha256_hex(code.trim().to_uppercase().as_bytes()) == sha256_hex(self.code.as_bytes())
    }
    /// Whether it lets somebody in now. Too many wrong ones end it.
    pub fn opens(&mut self, code: &str) -> bool {
        if self.view().is_none() {
            return false;
        }
        if self.is(code) {
            return true;
        }
        self.wrong += 1;
        self.void = self.wrong >= WRONG;
        false
    }
    #[cfg(test)]
    pub fn fixed(code: &str) -> Self {
        Setup { code: code.into(), until: None, wrong: 0, void: false }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn it_ends_by_itself_and_after_guessing() {
        let mut s = Setup::new(Some(LIFE));
        let code = s.view().unwrap().0.to_string();
        assert!(s.opens(&format!(" {} ", code.to_lowercase())));
        s.until = Some(Instant::now());
        assert!(!s.opens(&code) && s.view().is_none() && s.is(&code));
        s.renew();
        assert!(!s.opens(&code), "the one before is worth nothing");
        let code = s.view().unwrap().0.to_string();
        for _ in 0..WRONG {
            assert!(!s.opens("AAAA-AAAA-AAAA-AAAA"));
        }
        assert!(!s.opens(&code) && s.view().is_none());
        s.renew();
        assert!(s.view().is_some());
    }
}
