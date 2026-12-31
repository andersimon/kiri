//! Putting a new program where the one that is running is, so that whatever happens there is one that opens.
//!
//! In the folder of `kiri.exe`, with the program running and a new one already checked (`handover.rs`):
//!
//! 1. `kiri-next.exe` is written whole and flushed to the disk. Cut here: `kiri.exe` has not been touched. What is left of
//!    `kiri-next.exe` is never used and is removed at the next start.
//!    Then it is run to prove that it opens (`handover.rs`): if it does not, it is removed and nothing else is done.
//! 2. The name `kiri-previous.exe` is freed: removed, or if it is still running (an AI may hold an older kiri open as its
//!    memory), moved aside to `kiri-open.exe`. Cut here: `kiri.exe` has not been touched.
//! 3. `kiri-previous.exe` is made a second name of `kiri.exe` (a hard link). Cut here: `kiri.exe` has not been touched.
//! 4. `kiri-next.exe` is renamed to `kiri.exe`, over it. NTFS does this in one step: before it `kiri.exe` is the old one,
//!    after it the new one, and there is no moment without one. Windows allows it with the old one running because that one
//!    has another name, `kiri-previous.exe`. If it fails, the second name is removed and all is as before.
//!
//! On a disk without hard links (FAT, some shared folders) steps 3 and 4 are two renames instead: `kiri.exe` to
//! `kiri-previous.exe`, and `kiri-next.exe` to `kiri.exe`. If the second fails, the first is undone. A power cut exactly
//! between the two leaves no `kiri.exe`, but `kiri-previous.exe` is there, whole, and opens.
//!
//! Going back, when the new one does not open, is the same with other names: `kiri-previous.exe` takes the name
//! `kiri.exe`, and the new one stays as `kiri-failed.exe` until the next start, which removes it.
//!
//! Nothing here deletes `kiri.exe`, and nothing but these names beside it is ever touched.

use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::os::windows::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};

use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW};

use crate::guardado::insiste;

/// How many names are tried for one that is in the way and still running.
const ASIDE: usize = 9;

/// The program that is replaced, and the names beside it: all of them after its own.
#[derive(Debug, Clone, PartialEq)]
pub struct Beside {
    folder: PathBuf,
    stem: String,
}

impl Beside {
    /// Of the program at that path, which ends in `.exe`.
    pub fn of(program: &Path) -> Option<Self> {
        let folder = program.parent()?.to_path_buf();
        let stem = program.file_stem()?.to_str()?.to_string();
        program.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("exe")).then_some(Self { folder, stem })
    }

    fn named(&self, after: &str) -> PathBuf {
        self.folder.join(format!("{}{after}.exe", self.stem))
    }

    pub fn program(&self) -> PathBuf {
        self.named("")
    }

    /// The new one, before it has the program's name.
    pub fn next(&self) -> PathBuf {
        self.named("-next")
    }

    /// The one from before.
    pub fn previous(&self) -> PathBuf {
        self.named("-previous")
    }

    /// The one that did not open.
    pub fn failed(&self) -> PathBuf {
        self.named("-failed")
    }

    fn open(&self, which: usize) -> PathBuf {
        match which {
            1 => self.named("-open"),
            _ => self.named(&format!("-open-{which}")),
        }
    }
}

/// What is asked of the disk. The tests stand in for it, to fail or to die at any step.
pub trait Disk {
    fn exists(&self, path: &Path) -> bool;
    /// A new file with these bytes, on the disk when it returns.
    fn create(&self, path: &Path, bytes: &[u8]) -> io::Result<()>;
    fn remove(&self, path: &Path) -> io::Result<()>;
    /// Fails if there is something at `to`.
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;
    /// In one step, over what is at `to`.
    fn replace(&self, from: &Path, to: &Path) -> io::Result<()>;
    /// `name` becomes a second name of `existing`.
    fn link(&self, name: &Path, existing: &Path) -> io::Result<()>;
    fn copy(&self, from: &Path, to: &Path) -> io::Result<()>;
}

pub struct Windows;

fn moves(from: &Path, to: &Path, how: u32) -> io::Result<()> {
    let [from, to] = [from, to].map(|path| path.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>());
    // SAFETY: both texts end in zero and live until it returns.
    match unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), how) } {
        0 => Err(io::Error::last_os_error()),
        _ => Ok(()),
    }
}

impl Disk for Windows {
    fn exists(&self, path: &Path) -> bool {
        fs::symlink_metadata(path).is_ok()
    }

    fn create(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
        file.write_all(bytes)?;
        file.sync_all()
    }

    fn remove(&self, path: &Path) -> io::Result<()> {
        fs::remove_file(path)
    }

    // An antivirus looking at a file just written holds it a moment: it is tried again.
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        insiste(5, || moves(from, to, MOVEFILE_WRITE_THROUGH))
    }

    fn replace(&self, from: &Path, to: &Path) -> io::Result<()> {
        insiste(5, || moves(from, to, MOVEFILE_WRITE_THROUGH | MOVEFILE_REPLACE_EXISTING))
    }

    fn link(&self, name: &Path, existing: &Path) -> io::Result<()> {
        fs::hard_link(existing, name)
    }

    fn copy(&self, from: &Path, to: &Path) -> io::Result<()> {
        fs::copy(from, to).map(drop)
    }
}

/// Writes the new one beside the program, whole, or leaves nothing.
pub fn stages(disk: &dyn Disk, beside: &Beside, bytes: &[u8]) -> io::Result<()> {
    let next = beside.next();
    if disk.exists(&next) {
        disk.remove(&next)?;
    }
    disk.create(&next, bytes).inspect_err(|_| {
        disk.remove(&next).ok();
    })
}

/// Leaves the name `taken` free.
fn frees(disk: &dyn Disk, beside: &Beside, taken: &Path) -> io::Result<()> {
    if !disk.exists(taken) || disk.remove(taken).is_ok() {
        return Ok(());
    }
    // Still running: it can be renamed, not removed.
    let mut why = io::Error::from(io::ErrorKind::PermissionDenied);
    for which in 1..=ASIDE {
        let aside = beside.open(which);
        disk.remove(&aside).ok();
        match disk.rename(taken, &aside) {
            Ok(()) => return Ok(()),
            Err(error) => why = error,
        }
    }
    Err(why)
}

/// `from` takes the program's name, and what had it is kept as `keep`. See the top of this file.
fn swaps(disk: &dyn Disk, beside: &Beside, from: &Path, keep: &Path) -> io::Result<()> {
    let program = beside.program();
    if !disk.exists(from) {
        return Err(io::ErrorKind::NotFound.into());
    }
    if !disk.exists(&program) {
        return disk.rename(from, &program);
    }
    frees(disk, beside, keep)?;
    if disk.link(keep, &program).is_ok() {
        return disk.replace(from, &program).inspect_err(|_| {
            disk.remove(keep).ok();
        });
    }
    disk.rename(&program, keep)?;
    disk.rename(from, &program).inspect_err(|_| {
        if disk.rename(keep, &program).is_err() {
            disk.copy(keep, &program).ok();
        }
    })
}

/// The one staged becomes the program; the one that was, the previous one.
pub fn puts_in_place(disk: &dyn Disk, beside: &Beside) -> io::Result<()> {
    swaps(disk, beside, &beside.next(), &beside.previous())
}

/// The previous one becomes the program again; the new one is kept apart.
pub fn puts_back(disk: &dyn Disk, beside: &Beside) -> io::Result<()> {
    swaps(disk, beside, &beside.previous(), &beside.failed())
}

/// What an earlier change may have left, as far as nothing is running it. The previous one stays.
pub fn tidies(disk: &dyn Disk, beside: &Beside) {
    let left = [beside.next(), beside.failed()].into_iter().chain((1..=ASIDE).map(|which| beside.open(which)));
    for path in left {
        disk.remove(&path).ok();
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::process::Stdio;

    use super::*;

    const OLD: &[u8] = b"the old program";
    const NEW: &[u8] = b"the new program";

    struct Temp(PathBuf);

    impl Temp {
        /// A folder with the program in it, and whatever else.
        fn new(others: &[(&str, &[u8])]) -> (Self, Beside) {
            let folder = std::env::temp_dir().join(format!("kiri-replace-{}", uuid::Uuid::new_v4()));
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("app.exe"), OLD).unwrap();
            for (name, content) in others {
                fs::write(folder.join(name), content).unwrap();
            }
            let beside = Beside::of(&folder.join("app.exe")).unwrap();
            (Self(folder), beside)
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).ok();
        }
    }

    /// The real disk, until step `at`: that one fails, and with `dies` every one after it, as if the power had gone.
    /// `linkless` is a disk without hard links, and `stuck` a file that is running: it cannot be removed.
    struct Failing {
        at: usize,
        dies: bool,
        linkless: bool,
        stuck: Option<PathBuf>,
        step: Cell<usize>,
    }

    impl Failing {
        fn new(at: usize, dies: bool, linkless: bool) -> Self {
            Self { at, dies, linkless, stuck: None, step: Cell::new(0) }
        }

        fn goes(&self) -> io::Result<()> {
            let step = self.step.get() + 1;
            self.step.set(step);
            let fails = if self.dies { step >= self.at } else { step == self.at };
            if fails { Err(io::Error::other("injected")) } else { Ok(()) }
        }
    }

    impl Disk for Failing {
        fn exists(&self, path: &Path) -> bool {
            Windows.exists(path)
        }

        fn create(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
            if let Err(error) = self.goes() {
                // Half written, as a full disk or a cut leaves it.
                fs::write(path, &bytes[..bytes.len() / 2]).ok();
                return Err(error);
            }
            Windows.create(path, bytes)
        }

        fn remove(&self, path: &Path) -> io::Result<()> {
            self.goes()?;
            if self.stuck.as_deref() == Some(path) {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            Windows.remove(path)
        }

        fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
            self.goes()?;
            Windows.rename(from, to)
        }

        fn replace(&self, from: &Path, to: &Path) -> io::Result<()> {
            self.goes()?;
            Windows.replace(from, to)
        }

        fn link(&self, name: &Path, existing: &Path) -> io::Result<()> {
            if self.linkless {
                return Err(io::Error::other("no hard links here"));
            }
            self.goes()?;
            Windows.link(name, existing)
        }

        fn copy(&self, from: &Path, to: &Path) -> io::Result<()> {
            self.goes()?;
            Windows.copy(from, to)
        }
    }

    fn holds(path: &Path) -> Option<Vec<u8>> {
        fs::read(path).ok()
    }

    /// Whether, as the folder stands, there is something that opens: the program, whole, or the previous one.
    fn something_opens(beside: &Beside, linkless: bool) -> bool {
        let program = holds(&beside.program());
        let whole = |content: &Option<Vec<u8>>| content.as_deref().is_some_and(|bytes| bytes == OLD || bytes == NEW);
        match linkless {
            // Never without the program.
            false => whole(&program),
            true => whole(&program) || (program.is_none() && holds(&beside.previous()).as_deref() == Some(OLD)),
        }
    }

    /// Staging and putting in place, as `handover.rs` does.
    fn updates(disk: &dyn Disk, beside: &Beside) -> io::Result<()> {
        stages(disk, beside, NEW)?;
        puts_in_place(disk, beside)
    }

    #[test]
    fn the_new_one_takes_the_name_and_the_old_one_is_kept() {
        let (_temp, beside) = Temp::new(&[("app-previous.exe", b"older still"), ("app-next.exe", b"half")]);
        updates(&Windows, &beside).unwrap();
        assert_eq!(holds(&beside.program()).as_deref(), Some(NEW));
        assert_eq!(holds(&beside.previous()).as_deref(), Some(OLD));
        assert!(!beside.next().exists());
    }

    #[test]
    fn a_failure_at_any_step_leaves_things_as_they_were() {
        for linkless in [false, true] {
            for at in 1..=8 {
                let (_temp, beside) = Temp::new(&[("app-previous.exe", b"older still")]);
                let done = updates(&Failing::new(at, false, linkless), &beside);
                let program = holds(&beside.program());
                match done {
                    Ok(()) => assert_eq!(program.as_deref(), Some(NEW), "step {at}, linkless {linkless}"),
                    Err(_) => assert_eq!(program.as_deref(), Some(OLD), "step {at}, linkless {linkless}"),
                }
                // A half written one is not left to be taken for the program.
                assert!(holds(&beside.next()).is_none_or(|next| next == NEW), "step {at}");
            }
        }
    }

    #[test]
    fn dying_at_any_step_leaves_something_that_opens() {
        for linkless in [false, true] {
            for at in 1..=8 {
                let (_temp, beside) = Temp::new(&[("app-previous.exe", b"older still")]);
                updates(&Failing::new(at, true, linkless), &beside).ok();
                assert!(something_opens(&beside, linkless), "step {at}, linkless {linkless}");
                // And the next start tidies, and the change can be made again.
                tidies(&Windows, &beside);
                if beside.program().exists() {
                    updates(&Windows, &beside).unwrap();
                    assert_eq!(holds(&beside.program()).as_deref(), Some(NEW));
                }
            }
        }
    }

    #[test]
    fn going_back_puts_the_old_one_under_its_name_again() {
        for linkless in [false, true] {
            for at in 1..=6 {
                for dies in [false, true] {
                    let (_temp, beside) = Temp::new(&[("app-failed.exe", b"one that failed before")]);
                    updates(&Windows, &beside).unwrap();
                    let done = puts_back(&Failing::new(at, dies, linkless), &beside);
                    assert!(something_opens(&beside, linkless), "step {at}, linkless {linkless}, dies {dies}");
                    if done.is_ok() {
                        assert_eq!(holds(&beside.program()).as_deref(), Some(OLD));
                        assert_eq!(holds(&beside.failed()).as_deref(), Some(NEW));
                    } else if !dies {
                        // It did not go back, and the new one is still there with the old one kept: it can be tried again.
                        puts_back(&Windows, &beside).unwrap();
                        assert_eq!(holds(&beside.program()).as_deref(), Some(OLD));
                    }
                }
            }
        }
        // With nothing to go back to, nothing is touched.
        let (_temp, beside) = Temp::new(&[]);
        assert!(puts_back(&Windows, &beside).is_err());
        assert_eq!(holds(&beside.program()).as_deref(), Some(OLD));
    }

    #[test]
    fn a_previous_one_that_is_still_running_is_moved_aside() {
        let (_temp, beside) = Temp::new(&[("app-previous.exe", b"older still")]);
        let disk = Failing { stuck: Some(beside.previous()), ..Failing::new(0, false, false) };
        updates(&disk, &beside).unwrap();
        assert_eq!(holds(&beside.program()).as_deref(), Some(NEW));
        assert_eq!(holds(&beside.previous()).as_deref(), Some(OLD));
        assert_eq!(holds(&beside.open(1)).as_deref(), Some(b"older still".as_slice()));
    }

    /// With the real Windows and a program that is really running: what the order above rests on.
    #[test]
    fn a_running_program_is_replaced_and_put_back() {
        let (_temp, beside) = Temp::new(&[]);
        let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        let ping = fs::read(system.join("PING.EXE")).unwrap();
        fs::write(beside.program(), &ping).unwrap();
        let mut running = crate::motor::orden_sin_ventana(&beside.program());
        running.args(["-n", "30", "127.0.0.1"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        let mut running = running.spawn().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        let done = updates(&Windows, &beside);
        let after = (holds(&beside.program()), holds(&beside.previous()));
        let back = puts_back(&Windows, &beside);
        let again = (holds(&beside.program()), holds(&beside.failed()));
        let still = running.try_wait().unwrap().is_none();
        running.kill().ok();
        running.wait().ok();
        done.unwrap();
        back.unwrap();
        assert!(still, "it was not running all along");
        assert_eq!((after.0.as_deref(), after.1.as_deref()), (Some(NEW), Some(ping.as_slice())));
        assert_eq!((again.0.as_deref(), again.1.as_deref()), (Some(ping.as_slice()), Some(NEW)));
    }
}
