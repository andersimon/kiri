//! Mete en el programa su icono y su ficha (lo que se ve en Propiedades).

fn main() {
    println!("cargo::rerun-if-changed=recursos/lup.rc");
    println!("cargo::rerun-if-changed=recursos/marca/lup.ico");
    embed_resource::compile("recursos/lup.rc", embed_resource::NONE).manifest_optional().expect("el icono");
}
