//! Whether a path an AI has written may be looked at. It is untrusted text, and on Windows merely asking whether
//! `\\server\share\a.png` exists makes the computer introduce itself to that server, sign-in included. So a path is
//! judged by how it is written before anything is asked of it: no network, no devices, no streams, and no link that
//! leads to any of those. What is inside the project is the person's own choice, wherever the project is.

use std::path::{Component, Path, PathBuf, Prefix};

/// How many links one can lead through.
const LINKS: u8 = 4;

/// The file that text names, seen from the project, if it is there and may be looked at.
pub fn file(project: &Path, named: &str) -> Option<PathBuf> {
    let path = written(project, named)?;
    follow(project, &path, LINKS)?;
    std::fs::metadata(&path).ok().filter(|about| about.is_file())?;
    Some(path)
}

/// The path, judged only by how it is written: nothing is asked of the disk about it.
fn written(project: &Path, named: &str) -> Option<PathBuf> {
    if named.is_empty() || named.chars().any(|c| c.is_control() || "*\"<>|".contains(c)) {
        return None;
    }
    let path = project.join(named.replace('/', "\\"));
    may(project, &path).then_some(path)
}

fn may(project: &Path, path: &Path) -> bool {
    let inside = path.starts_with(project) && !path.components().any(|part| part == Component::ParentDir);
    let mut drive = None;
    let mut rooted = false;
    for part in path.components() {
        match part {
            Component::Prefix(prefix) => match prefix.kind() {
                Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => drive = Some(letter),
                // A share or a device: only the one the project is already in.
                _ if inside => {}
                _ => return false,
            },
            Component::RootDir => rooted = true,
            Component::Normal(name) => {
                let Some(name) = name.to_str() else { return false };
                if name.contains([':', '?']) || is_device(name) {
                    return false;
                }
            }
            Component::CurDir | Component::ParentDir => {}
        }
    }
    // A drive letter can stand for a folder of another computer.
    rooted && (inside || drive.is_some_and(|letter| !is_remote(letter)))
}

/// `NUL`, `CON.png` and the like are devices and not files.
fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let numbered = |start: &str| stem.strip_prefix(start).is_some_and(|n| matches!(n, "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"));
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") || numbered("COM") || numbered("LPT")
}

fn is_remote(letter: u8) -> bool {
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    const REMOTE: u32 = 4;
    let root = [u16::from(letter), u16::from(b':'), u16::from(b'\\'), 0];
    // SAFETY: the text ends in zero and lives through the call. It asks Windows what it knows, not the drive.
    unsafe { GetDriveTypeW(root.as_ptr()) == REMOTE }
}

/// Goes down the path one part at a time, so that a link is read before anything goes through it.
fn follow(project: &Path, path: &Path, links: u8) -> Option<()> {
    let mut so_far = PathBuf::new();
    for part in path.components() {
        so_far.push(part);
        if !matches!(part, Component::Normal(_)) {
            continue;
        }
        if std::fs::symlink_metadata(&so_far).ok()?.file_type().is_symlink() {
            let target = std::fs::read_link(&so_far).ok()?;
            let target = so_far.parent()?.join(leads_to(target.to_str()?)?);
            if links == 0 || !may(project, &target) {
                return None;
            }
            follow(project, &target, links - 1)?;
        }
    }
    Some(())
}

/// Where a link says it goes, without the mark Windows puts before a whole path. After the mark only a drive will do:
/// `\??\UNC\server` without it would read as a folder called `UNC` beside the link, and it is another computer.
fn leads_to(link: &str) -> Option<&str> {
    match link.strip_prefix(r"\??\").or_else(|| link.strip_prefix(r"\\?\")) {
        None => Some(link),
        Some(whole) => matches!(whole.as_bytes(), [letter, b':', b'\\', ..] if letter.is_ascii_alphabetic()).then_some(whole),
    }
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    #[test]
    fn nothing_of_the_network_nor_a_device_is_even_asked_about() {
        let project = Path::new(r"C:\project");
        for bad in [
            r"\\evil\share\a.png",
            "//evil/share/a.png",
            r"\\?\UNC\evil\a.png",
            r"//?/UNC/evil/a.png",
            r"\\.\pipe\a.png",
            r"\\?\GLOBALROOT\Device\a.png",
            r"\??\UNC\evil\a.png",
            "file://evil/a.png",
            "https://example.com/a.png",
            "data:image/png;base64,AAAA",
            "NUL.png",
            "pictures/con.png",
            "com1 .png",
            "a.png:stream",
            "C:a.png",
            "a*.png",
            "",
        ] {
            assert_eq!(written(project, bad), None, "{bad}");
        }
        assert_eq!(written(project, "art/a.png"), Some(PathBuf::from(r"C:\project\art\a.png")));
        assert!(written(project, r"C:\elsewhere\a.png").is_some() && written(project, "../a.png").is_some());
    }

    #[test]
    fn a_project_in_a_share_reaches_its_own_files_only() {
        let project = Path::new(r"\\home\share\project");
        assert!(written(project, "a.png").is_some());
        assert!(written(project, "../a.png").is_none() && written(project, r"\\evil\share\a.png").is_none());
    }

    #[test]
    fn a_link_to_another_computer_is_not_taken_for_a_folder_beside_it() {
        for bad in [r"\??\UNC\evil\share", r"\\?\UNC\evil\share", r"\??\Volume{0}\a", r"\\?\GLOBALROOT\a", r"\??\C:"] {
            assert_eq!(leads_to(bad), None, "{bad}");
        }
        assert_eq!(leads_to(r"\??\C:\art"), Some(r"C:\art"));
        assert_eq!(leads_to(r"..\art"), Some(r"..\art"));
        // Without the mark it is left as it is, and then `may` says no.
        assert_eq!(leads_to(r"\\evil\share"), Some(r"\\evil\share"));
        assert!(!may(Path::new(r"C:\project"), Path::new(r"\\evil\share")));
    }

    #[test]
    fn a_file_is_found_and_through_a_local_junction_too() {
        let base = std::env::temp_dir().join(format!("kiri-local-{}", uuid::Uuid::new_v4()));
        let project = base.join("project");
        let apart = base.join("apart");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(&apart).unwrap();
        std::fs::write(apart.join("a.png"), b"a").unwrap();
        let junction = project.join("link");
        let made = Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&junction).arg(&apart).output().unwrap();
        assert!(made.status.success());
        assert_eq!(file(&project, "link/a.png"), Some(junction.join("a.png")));
        assert_eq!(file(&project, "../apart/a.png").is_some(), true);
        assert!(file(&project, "link").is_none() && file(&project, "b.png").is_none());
        // The junction first, so that removing the folder cannot go through it.
        std::fs::remove_dir(&junction).unwrap();
        std::fs::remove_dir_all(&base).unwrap();
    }
}
