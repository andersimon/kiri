//! A rented machine, step 1: what it is set up with and what that adds up to (`catalog`), the hourly budget (`lease`) and
//! how RunPod is spoken to (`runpod`). The screen is elsewhere: nothing here draws.
//!
//! Money can be lost here. Nothing in it can be reached by an AI, and no machine is asked for unless the person has written
//! the phrase with its price.

mod catalog;
mod lease;
mod runpod;

pub use catalog::{Addon, Catalog, Commercial, Gpu, Notice, Profile, Rig, Sum, Weight, is_repo};
pub use lease::{AHEAD, Keeper, Lease, Machine, NotRented, Plan, RENEW_EVERY, TRIAL, cost_of, per_hour, seconds_that_fit, trial_limit};
pub use runpod::{Client, KEY_ID, KEYS_PAGE, Typed, phrase};
