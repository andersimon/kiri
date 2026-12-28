//! Flows: the steps of each kind of work, who does each one and where it stops for the person. The design is in
//! `docs/work/modelo-primero/FLUJOS.md`. For now they are only shown: nothing runs them yet.

mod defaults;
mod layout;
mod memory;
mod steps;

pub use defaults::default_pick;
pub use layout::{TAIL, THREAD, diagram_width, fits_arrow, layout, task_columns};
pub use memory::{ProjectFlow, edit, find};
pub use steps::{Step, Task, Way};
