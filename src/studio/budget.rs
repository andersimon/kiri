//! What a video may cost, which the person says when starting it, and what of that is gone. Lup never makes up a limit nor
//! raises one by itself.
//!
//! When in doubt, a shot counts: one nobody knows how it ended may have been charged, and so may one that failed after its
//! provider took it. Only the person can say that it was not, after looking at their panel.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use super::manifest::{Shot, State};
use super::price::Price;

/// A video with its limit. Its shots say that they are its own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Video {
    pub id: String,
    pub name: String,
    /// The most it may cost, in millionths of a dollar.
    pub limit_micro_usd: u64,
    /// What those cost that the person has taken off the list: the money does not come back with that.
    #[serde(default, skip_serializing_if = "is_nothing")]
    pub forgotten_micro_usd: u64,
    /// In seconds since 1970.
    pub created: u64,
}

fn is_nothing(micro: &u64) -> bool {
    *micro == 0
}

/// How a video's money is, in millionths of a dollar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Purse {
    pub limit: u64,
    pub spent: u64,
    /// Of the shots that are still being made.
    pub held: u64,
    /// Some of it is only about that, because their provider does not say it exactly.
    pub about: bool,
}

impl Purse {
    pub fn left(self) -> u64 {
        self.limit.saturating_sub(self.spent.saturating_add(self.held))
    }

    pub fn fits(self, price: Price) -> bool {
        price.micro <= self.left()
    }
}

impl Shot {
    /// Whether it may have been charged. One that never left, or was turned away at the door, has no name there.
    fn may_be_charged(&self) -> bool {
        match self.state {
            State::Failed { .. } => self.remote.is_some() && !self.not_charged,
            State::Unknown | State::Cancelled => !self.not_charged,
            _ => true,
        }
    }

    /// What it takes out of its video's limit.
    pub fn costs(&self) -> u64 {
        if self.may_be_charged() { self.charged_micro_usd.unwrap_or(self.estimate_micro_usd) } else { 0 }
    }

    /// It gave no clip and counts as spent: the person can look at their panel, and say that it was not charged.
    pub fn is_in_doubt(&self) -> bool {
        matches!(self.state, State::Failed { .. } | State::Unknown | State::Cancelled) && self.costs() > 0
    }
}

impl Video {
    /// `shots` are its own.
    pub fn purse<'a>(&self, shots: impl Iterator<Item = &'a Shot>) -> Purse {
        let start = Purse { limit: self.limit_micro_usd, spent: self.forgotten_micro_usd, ..Purse::default() };
        // The list may be somebody else's, with any number in it.
        shots.fold(start, |purse, shot| {
            let cost = shot.costs();
            let about = purse.about || cost > 0 && shot.estimate_is_approximate && shot.charged_micro_usd.is_none();
            match shot.state.is_going() {
                true => Purse { held: purse.held.saturating_add(cost), about, ..purse },
                false => Purse { spent: purse.spent.saturating_add(cost), about, ..purse },
            }
        })
    }
}

/// Those of two lists, or of one that has some twice. Where they do not say the same of one, what leaves less to spend: a limit
/// goes up only because the person here says so, and never because of a file.
pub fn one_of_each(videos: impl IntoIterator<Item = Video>) -> Vec<Video> {
    let (mut all, mut known): (Vec<Video>, HashMap<String, usize>) = (vec![], HashMap::new());
    for video in videos {
        match known.get(&video.id).map(|n| &mut all[*n]) {
            Some(ours) => {
                ours.limit_micro_usd = ours.limit_micro_usd.min(video.limit_micro_usd);
                ours.forgotten_micro_usd = ours.forgotten_micro_usd.max(video.forgotten_micro_usd);
            }
            None => {
                known.insert(video.id.clone(), all.len());
                all.push(video);
            }
        }
    }
    all
}

#[cfg(test)]
pub mod tests {
    use super::super::manifest::tests::shot;
    use super::super::provider::{Kind, Trouble};
    use super::*;

    pub fn video(id: &str, limit_micro_usd: u64) -> Video {
        Video { id: id.into(), name: "The harbour".into(), limit_micro_usd, forgotten_micro_usd: 0, created: 1 }
    }

    #[test]
    fn what_may_have_been_charged_counts_until_the_person_says_it_was_not() {
        let taken = |state| Shot { remote: Some("a-name-there".into()), ..shot("shot-001", state) };
        let failed = || State::Failed { why: Trouble { kind: Kind::Failed, said: String::new() } };
        // The state, what it costs, and what it costs once the person has said that it was not charged.
        let cases = [
            (taken(State::Ready), 250_000, 250_000),
            (taken(State::Making), 250_000, 250_000),
            (shot("shot-001", State::Sending), 250_000, 250_000),
            (shot("shot-001", State::Unknown), 250_000, 0),
            (taken(failed()), 250_000, 0),
            (taken(State::Cancelled), 250_000, 0),
            // It never left, or was turned away.
            (shot("shot-001", failed()), 0, 0),
        ];
        for (shot, costs, then) in cases {
            assert_eq!(shot.costs(), costs, "{:?}", shot.state);
            assert_eq!(shot.is_in_doubt(), costs != then, "{:?}", shot.state);
            assert_eq!(Shot { not_charged: true, ..shot }.costs(), then);
        }
    }

    #[test]
    fn what_is_gone_is_what_was_charged_and_what_is_on_its_way() {
        let charged = Shot { charged_micro_usd: Some(252_000), ..shot("shot-001", State::Ready) };
        let all = [charged.clone(), shot("shot-002", State::Making), shot("shot-003", State::Unknown)];
        let video = Video { forgotten_micro_usd: 100_000, ..video("a", 1_000_000) };
        let purse = video.purse(all.iter());
        assert_eq!(purse, Purse { limit: 1_000_000, spent: 602_000, held: 250_000, about: true });
        assert_eq!(purse.left(), 148_000);
        let price = |micro| Price { micro, about: false };
        assert!(purse.fits(price(148_000)) && !purse.fits(price(148_001)));
        assert!(!video.purse([charged].iter()).about, "what it says it has charged is exact");
        // Numbers made up by somebody else do not turn round.
        let huge = Shot { estimate_micro_usd: u64::MAX, ..shot("shot-004", State::Making) };
        assert_eq!(video.purse([huge.clone(), huge].iter()).left(), 0);
    }

    #[test]
    fn of_two_limits_the_lower_stays() {
        let other = Video { forgotten_micro_usd: 5, ..video("a", 900) };
        for both in [[video("a", 500), other.clone()], [other, video("a", 500)]] {
            let one = one_of_each(both);
            assert_eq!((one.len(), one[0].limit_micro_usd, one[0].forgotten_micro_usd), (1, 500, 5));
        }
    }
}
