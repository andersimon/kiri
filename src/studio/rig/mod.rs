//! A rented machine, step 1: what it is set up with and what that adds up to (`catalog`), the hourly budget (`lease`) and
//! how RunPod is spoken to (`runpod`). The screen is elsewhere: nothing here draws.
//!
//! Money can be lost here. Nothing in it can be reached by an AI, and no machine is asked for unless the person has written
//! the phrase with its price.

mod catalog;
mod lease;
mod runpod;

use std::time::Duration;

use gpui_kit::{App, AppContext as _};

use crate::piezas::ahora;

pub use catalog::{Addon, Catalog, Commercial, Gpu, Notice, Profile, Rig, Sum, Weight, is_repo};
pub use lease::{AHEAD, Keeper, Lease, Machine, NotRented, Plan, RENEW_EVERY, TRIAL, cost_of, per_hour, seconds_that_fit, trial_limit};
pub use runpod::{Client, KEY_ID, KEYS_PAGE, Typed, phrase};

/// While Lup is open: a machine that may be on is looked at as Lup opens and every so often after, so that its stop time is
/// moved and its limit kept, whether or not the studio is in sight. It never rents.
pub fn watches(cx: &mut App) {
    cx.background_spawn(async {
        loop {
            smol::unblock(|| {
                let keeper = Keeper::of_lup();
                if keeper.lease().is_ok_and(|lease| lease.is_some_and(|lease| lease.is_running()))
                    && let Some(client) = Client::from_store()
                {
                    // What goes wrong is tried again at the next turn, and the stop time is at RunPod all the same.
                    keeper.tend(&client, ahora()).ok();
                }
            })
            .await;
            smol::Timer::after(Duration::from_secs(30)).await;
        }
    })
    .detach();
}
