//! Puts in the program its icon and its card (what is seen in Properties).

fn main() {
    println!("cargo::rerun-if-changed=recursos/kiri.rc");
    println!("cargo::rerun-if-changed=assets/brand/kiri.ico");
    // The one with the studio is another program for Windows too: its name in Properties says which it is.
    let studio = std::env::var_os("CARGO_FEATURE_STUDIO").is_some();
    let macros: &[&str] = if studio { &["KIRI_STUDIO"] } else { &[] };
    embed_resource::compile("recursos/kiri.rc", macros).manifest_optional().expect("the icon");
}
