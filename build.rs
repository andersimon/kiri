//! Puts in the program its icon and its card (what is seen in Properties), and the mascot's drawings if there are any.

use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo::rerun-if-changed=recursos/kiri.rc");
    println!("cargo::rerun-if-changed=assets/brand/kiri.ico");
    // The one with the studio is another program for Windows too: its name in Properties says which it is.
    let studio = std::env::var_os("CARGO_FEATURE_STUDIO").is_some();
    let macros: &[&str] = if studio { &["KIRI_STUDIO"] } else { &[] };
    embed_resource::compile("recursos/kiri.rc", macros).manifest_optional().expect("the icon");
    mascot();
}

/// Writes which of the mascot's drawings are there, for `src/mascot.rs` to take in. See `assets/mascot/README.md`.
fn mascot() {
    // The folder, so that a drawing added, changed or taken away is noticed.
    println!("cargo::rerun-if-changed=assets/mascot");
    let [from, to] = ["CARGO_MANIFEST_DIR", "OUT_DIR"].map(|name| PathBuf::from(std::env::var_os(name).expect(name)));
    // In the order of `MascotState`.
    let drawings = ["idle", "working", "hibernating", "alert"].map(|name| {
        let file = from.join("assets/mascot").join(format!("{name}.png"));
        match file.is_file() {
            true => format!("Some(include_bytes!({file:?}) as &[u8])"),
            false => "None".into(),
        }
    });
    fs::write(to.join("mascot.rs"), format!("[{}]", drawings.join(", "))).expect("the mascot's drawings");
}
