//! A rented machine, step 1: what it is set up with and what that adds up to (`catalog`), the hourly budget (`lease`) and
//! how RunPod is spoken to (`runpod`). The screen is elsewhere: nothing here draws.
//!
//! Money can be lost here. Nothing in it can be reached by an AI, and no machine is asked for unless the person has written
//! the phrase with its price.

mod catalog;
mod lease;
#[cfg(test)]
mod tests;
mod runpod;

use std::time::Duration;

use gpui_kit::{App, AppContext as _};

use crate::piezas::ahora;

pub use catalog::{Addon, Catalog, Commercial, Gpu, Notice, Profile, Rig, Sum, Weight, is_repo};
pub use lease::{AHEAD, Keeper, Lease, Machine, NotRented, Plan, RENEW_EVERY, TRIAL, cost_of, per_hour, seconds_that_fit, trial_limit};
pub use runpod::{CONSOLE_PAGE, Client, KEY_ID, KEYS_PAGE, Typed, phrase};

/// While Lup is open: a machine that may be on is looked at as Lup opens and every so often after, so that its stop time is
/// moved and its limit kept, whether or not the studio is in sight. It never rents.
pub fn watches(cx: &mut App) {
    cx.background_spawn(async {
        // Whether RunPod's list has been looked through since there was last a machine written down.
        let mut looked = false;
        loop {
            looked = smol::unblock(move || {
                let keeper = Keeper::of_lup();
                let Some(client) = Client::from_store() else { return false };
                // What goes wrong is tried again at the next turn, and the stop time is at RunPod all the same. A file that
                // cannot be read is said by whoever shows the rental, and stops another.
                match keeper.lease() {
                    Ok(Some(lease)) if lease.is_running() => {
                        keeper.tend(&client, ahora()).ok();
                        false
                    }
                    // Half a file: it is put beside and the list is looked at.
                    Err(_) => keeper.opens(&client, ahora()).is_ok(),
                    Ok(_) => looked || keeper.opens(&client, ahora()).is_ok(),
                }
            })
            .await;
            smol::Timer::after(Duration::from_secs(30)).await;
        }
    })
    .detach();
}
