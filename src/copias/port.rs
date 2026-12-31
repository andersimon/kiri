//! The port of a copy of the project: a number of its own, always the same for the same copy, put in `KIRI_PORT` and
//! `PORT` for whatever runs in it. Two AIs working on the same web app, each in its copy, can then each start it without
//! one taking the other's port; so can a kiri under test beside the real one.
//!
//! It comes from the copy's name alone, so it is known without asking anyone and stays the same after a restart. Two
//! copies can land on the same number, one time in twenty thousand: it is a way not to collide, not a promise.

use std::path::Path;

/// Away from the ports programs use when not told, and from the ones Windows hands out by itself (49152 and up).
const FIRST: u16 = 20000;
const HOW_MANY: u32 = 20000;

/// The port of the copy that folder is in. None for a folder that is not in a copy.
pub fn of(folder: &Path) -> Option<u16> {
    super::MARCAS.into_iter().find_map(|brand| within(&super::sitio_de(brand), folder))
}

/// What a program started in that folder gets. `PORT` is the one most development servers read by themselves.
pub fn env(folder: &Path) -> Vec<(&'static str, String)> {
    let port = of(folder).map(|port| port.to_string());
    port.into_iter().flat_map(|port| [("KIRI_PORT", port.clone()), ("PORT", port)]).collect()
}

/// Copies go in `place`, each in the folder of its project and then in one of its own.
fn within(place: &Path, folder: &Path) -> Option<u16> {
    let mut inside = folder.strip_prefix(place).ok()?.components();
    let (project, copy) = (inside.next()?, inside.next()?);
    let name = format!("{}/{}", project.as_os_str().to_string_lossy(), copy.as_os_str().to_string_lossy()).to_lowercase();
    // FNV-1a: the same on every computer and in every version, which the hashes of the standard library do not promise.
    let hash = name.bytes().fold(0x811c_9dc5_u32, |hash, byte| (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193));
    Some(FIRST + (hash % HOW_MANY) as u16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_copy_has_a_port_of_its_own_that_does_not_change() {
        let place = Path::new(r"C:\data\kiri\copias");
        let port = |folder: &str| within(place, &place.join(folder));
        let (claude, codex) = (port(r"bakery-1a2b\claude-1").unwrap(), port(r"bakery-1a2b\codex-1").unwrap());
        assert_ne!(claude, codex);
        // Written down: if it ever changed, a copy would lose its port from one version to the next.
        assert_eq!((claude, codex), (27395, 38084));
        assert_eq!(port(r"bakery-1a2b\claude-1\web\src"), Some(claude));
        assert_eq!(port(r"Bakery-1A2B\Claude-1"), Some(claude));
        assert_ne!(port(r"other-9f\claude-1"), Some(claude));
        for n in 0..500 {
            let one = port(&format!(r"bakery-1a2b\claude-{n}")).unwrap();
            assert!((20000..40000).contains(&one), "{one}");
        }
    }

    #[test]
    fn a_folder_that_is_no_copy_has_none() {
        let place = Path::new(r"C:\data\kiri\copias");
        assert_eq!(within(place, Path::new(r"C:\work\bakery")), None);
        assert_eq!(within(place, place), None);
        assert_eq!(within(place, &place.join("bakery-1a2b")), None);
        assert!(env(Path::new(r"C:\work\bakery")).is_empty());
    }
}
