//! The invitations in flight: the codes a `full` device asked for,
//! kept in memory alone (S32).

use anyhow::{Result, anyhow};
use ring::rand::{SecureRandom, SystemRandom};

use crate::society::devices::Level;

/// The characters of a code: no `0 O 1 I L`, which look alike.
const ALPHABET: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";

/// How many characters a code has.
const LENGTH: usize = 8;

/// How long a code lives, in milliseconds.
pub(crate) const LIFE: i64 = 5 * 60 * 1000;

/// How many wrong codes in a row burn every open one.
const TRIES: u32 = 10;

struct Open {
    code: String,
    level: Level,
    expires: i64,
}

/// The codes that work now.
#[derive(Default)]
pub(crate) struct Pairings {
    open: Vec<Open>,
    wrong: u32,
}

/// `code` as it is kept: upper case, with no spaces or hyphens.
fn normal(code: &str) -> String {
    code.chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .flat_map(char::to_uppercase)
        .collect()
}

impl Pairings {
    /// Makes a code for a device of `level`, and when it stops
    /// working.
    pub fn invite(
        &mut self,
        level: Level,
        now: i64,
    ) -> Result<(String, i64)> {
        self.open.retain(|open| open.expires > now);
        let random = SystemRandom::new();
        let mut code = String::new();
        while code.len() < LENGTH {
            let mut byte = [0u8; 1];
            random
                .fill(&mut byte)
                .map_err(|_| anyhow!("cannot make a pairing code"))?;
            // Whole turns of the alphabet only, so no character is
            // likelier than another.
            let top = 256 - 256 % ALPHABET.len();
            if usize::from(byte[0]) < top {
                code.push(char::from(
                    ALPHABET[usize::from(byte[0]) % ALPHABET.len()],
                ));
            }
        }
        let expires = now + LIFE;
        self.open.push(Open {
            code: code.clone(),
            level,
            expires,
        });
        Ok((code, expires))
    }

    /// The level of the code `code` if it works now, which a use is
    /// not yet. Ten wrong codes in a row burn every open code.
    pub fn check(&mut self, code: &str, now: i64) -> Option<Level> {
        self.open.retain(|open| open.expires > now);
        let code = normal(code);
        let found = self
            .open
            .iter()
            .find(|open| open.code == code)
            .map(|open| open.level);
        if found.is_some() {
            self.wrong = 0;
        } else {
            self.wrong += 1;
            if self.wrong >= TRIES {
                self.open.clear();
                self.wrong = 0;
            }
        }
        found
    }

    /// Uses `code` up.
    pub fn consume(&mut self, code: &str) {
        let code = normal(code);
        self.open.retain(|open| open.code != code);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_works_once_for_its_level_and_five_minutes() {
        let mut pairings = Pairings::default();
        let (code, expires) =
            pairings.invite(Level::Chat, 1000).unwrap();
        assert_eq!(code.len(), LENGTH);
        assert!(code.bytes().all(|b| ALPHABET.contains(&b)));
        assert_eq!(expires, 1000 + LIFE);
        let loose =
            format!(" {}-{} ", &code[..4], code[4..].to_lowercase());
        assert_eq!(pairings.check(&loose, 2000), Some(Level::Chat));
        pairings.consume(&code);
        assert_eq!(pairings.check(&code, 2000), None);
    }

    #[test]
    fn a_code_expires() {
        let mut pairings = Pairings::default();
        let (code, expires) =
            pairings.invite(Level::Full, 0).unwrap();
        assert_eq!(
            pairings.check(&code, expires - 1),
            Some(Level::Full)
        );
        assert_eq!(pairings.check(&code, expires), None);
    }

    #[test]
    fn ten_wrong_codes_burn_the_open_ones() {
        let mut pairings = Pairings::default();
        let (code, _) = pairings.invite(Level::View, 0).unwrap();
        for _ in 0..9 {
            assert_eq!(pairings.check("AAAAAAAA", 1), None);
        }
        assert_eq!(pairings.check("AAAAAAAA", 1), None);
        assert_eq!(pairings.check(&code, 1), None);
    }

    #[test]
    fn a_right_code_between_wrong_ones_keeps_the_count_low() {
        let mut pairings = Pairings::default();
        let (code, _) = pairings.invite(Level::View, 0).unwrap();
        for _ in 0..9 {
            pairings.check("AAAAAAAA", 1);
        }
        assert_eq!(pairings.check(&code, 1), Some(Level::View));
    }
}
