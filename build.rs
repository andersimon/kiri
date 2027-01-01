//! Puts in the program its icon and its card (what is seen in Properties), and chooses which files are
//! the mark.

use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo::rerun-if-changed=recursos/kiri.rc");
    // The folder, so that the icon is noticed when it changes, and a mark added or taken away too.
    println!("cargo::rerun-if-changed=assets/brand");
    // The one with the studio is another program for Windows too: its name in Properties says which it is.
    let studio = std::env::var_os("CARGO_FEATURE_STUDIO").is_some();
    let macros: &[&str] = if studio { &["KIRI_STUDIO"] } else { &[] };
    embed_resource::compile("recursos/kiri.rc", macros).manifest_optional().expect("the icon");
    mark();
}

/// The folder of the project and the one where what is written here goes.
fn folders() -> [PathBuf; 2] {
    ["CARGO_MANIFEST_DIR", "OUT_DIR"].map(|name| PathBuf::from(std::env::var_os(name).expect(name)))
}

/// Writes which file is the mark inside the program, for `src/brand.rs`, and which the one of the phone's page, for
/// `src/enlace/pagina.rs`: a PNG when there is one, else an SVG put there, and with neither the name.
fn mark() {
    let [from, to] = folders();
    let brand = from.join("assets/brand");
    let there = |name: &str| Some(brand.join(name)).filter(|file| file.is_file());
    let name = brand.join("wordmark.svg");
    let mark = match there("mark.png").or_else(|| there("icon.png")) {
        Some(png) => format!("Mark::Picture(include_bytes!({png:?}))"),
        None => format!("Mark::Drawing(include_str!({:?}))", there("mark.svg").unwrap_or_else(|| name.clone())),
    };
    fs::write(to.join("mark.rs"), mark).expect("the mark");
    let (kind, file) = match there("icon.png") {
        Some(png) => ("image/png", png),
        None => ("image/svg+xml", there("icon.svg").unwrap_or(name)),
    };
    fs::write(to.join("phone_mark.rs"), format!("({kind:?}, include_bytes!({file:?}) as &[u8])")).expect("the phone's mark");
}
