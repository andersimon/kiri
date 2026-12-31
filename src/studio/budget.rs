//! What a video may cost, which the person says when starting it, and what of that is gone. kiri never makes up a limit nor
//! raises one by itself.
//!
//! When in doubt, a shot counts: one nobody knows how it ended may have been charged, and so may one that failed after its
//! provider took it. Only the person can say that it was not, after looking at their panel.

use std::collections::{BTreeMap, HashMap, HashSet};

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
    /// What each job cost that is not in the list of shots: those the person has taken off it, as the money does not come
    /// back with that, and the still pictures, which have their own list. By their names, so that those of two computers are
    /// put together without losing one nor counting one twice.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub forgotten_micro_usd: BTreeMap<String, u64>,
    /// In seconds since 1970.
    pub created: u64,
}

/// How a video's money is, in millionths of a dollar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Purse {
    pub limit: u64,
    pub spent: u64,
    /// Of the shots that are still being made.
    pub held: u64,
    /// Some of what is spent is only about that, because its provider does not say it exactly.
    pub about: bool,
    /// The same of what is held.
    pub held_about: bool,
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
        let (mut purse, mut here) = (Purse { limit: self.limit_micro_usd, ..Purse::default() }, HashSet::new());
        // The list may be somebody else's, with any number in it.
        for shot in shots {
            here.insert(shot.job.as_str());
            let cost = shot.costs();
            let about = cost > 0 && shot.estimate_is_approximate && shot.charged_micro_usd.is_none();
            if shot.state.is_going() {
                (purse.held, purse.held_about) = (purse.held.saturating_add(cost), purse.held_about || about);
            } else {
                (purse.spent, purse.about) = (purse.spent.saturating_add(cost), purse.about || about);
            }
        }
        // One that was taken off elsewhere, and is still here, already counts.
        for (_, cost) in self.forgotten_micro_usd.iter().filter(|(job, _)| !here.contains(job.as_str())) {
            // Those that can be taken off are in doubt: that it was charged is not known.
            (purse.spent, purse.about) = (purse.spent.saturating_add(*cost), purse.about || *cost > 0);
        }
        purse
    }
}

/// Those of two lists, or of one that has some twice. Where they do not say the same of one, what leaves less to spend: a limit
/// does not go up while kiri is open because of what comes in the file. What the file says when it is opened is the limit, and
/// the studio's first line shows it.
pub fn one_of_each(videos: impl IntoIterator<Item = Video>) -> Vec<Video> {
    let (mut all, mut known): (Vec<Video>, HashMap<String, usize>) = (vec![], HashMap::new());
    for video in videos {
        match known.get(&video.id).map(|n| &mut all[*n]) {
            Some(ours) => {
                ours.limit_micro_usd = ours.limit_micro_usd.min(video.limit_micro_usd);
                for (job, cost) in video.forgotten_micro_usd {
                    let known = ours.forgotten_micro_usd.entry(job).or_default();
                    *known = cost.max(*known);
                }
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
        Video { id: id.into(), name: "The harbour".into(), limit_micro_usd, forgotten_micro_usd: BTreeMap::new(), created: 1 }
    }

    fn forgotten(jobs: &[(&str, u64)]) -> BTreeMap<String, u64> {
        jobs.iter().map(|(job, cost)| (job.to_string(), *cost)).collect()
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
        let video = Video { forgotten_micro_usd: forgotten(&[("gone", 100_000), (&all[2].job, 250_000)]), ..video("a", 1_000_000) };
        let purse = video.purse(all.iter());
        assert_eq!(purse, Purse { limit: 1_000_000, spent: 602_000, held: 250_000, about: true, held_about: true }, "one that is here does not count twice");
        assert_eq!(purse.left(), 148_000);
        let price = |micro| Price { micro, about: false };
        assert!(purse.fits(price(148_000)) && !purse.fits(price(148_001)));
        let exact = self::video("a", 1_000_000).purse([charged, shot("shot-002", State::Making)].iter());
        assert_eq!((exact.about, exact.held_about), (false, true), "what it says it has charged is exact");
        // Numbers made up by somebody else do not turn round.
        let huge = Shot { estimate_micro_usd: u64::MAX, ..shot("shot-004", State::Making) };
        assert_eq!(video.purse([huge.clone(), huge].iter()).left(), 0);
    }

    #[test]
    fn of_two_limits_the_lower_stays() {
        let ours = Video { forgotten_micro_usd: forgotten(&[("x", 5), ("y", 5)]), ..video("a", 500) };
        let other = Video { forgotten_micro_usd: forgotten(&[("y", 5), ("z", 5)]), ..video("a", 900) };
        for both in [[ours.clone(), other.clone()], [other, ours]] {
            let one = one_of_each(both);
            // What each took off its list is gone, and what both did, once.
            assert_eq!((one.len(), one[0].limit_micro_usd, one[0].purse([].iter()).spent), (1, 500, 15));
        }
    }
}
