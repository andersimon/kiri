use std::cell::RefCell;
use std::io;
use std::path::Path;
use std::rc::Rc;

use super::{List, NAME, command, keeps};

/// A start-up list in memory. `refuses`: as where a policy forbids writing there.
#[derive(Clone, Default)]
pub struct Pretend {
    pub line: Rc<RefCell<Option<String>>>,
    pub refuses: bool,
}

impl Pretend {
    pub fn holds(&self) -> Option<String> {
        self.line.borrow().clone()
    }

    pub fn has(&self, line: &str) {
        *self.line.borrow_mut() = Some(line.into());
    }

    fn may(&self) -> io::Result<()> {
        match self.refuses {
            true => Err(io::ErrorKind::PermissionDenied.into()),
            false => Ok(()),
        }
    }
}

impl List for Pretend {
    fn read(&self) -> Option<String> {
        self.holds()
    }

    fn write(&self, command: &str) -> io::Result<()> {
        self.may()?;
        self.has(command);
        Ok(())
    }

    fn remove(&self) -> io::Result<()> {
        self.may()?;
        *self.line.borrow_mut() = None;
        Ok(())
    }
}

/// Lup's line is called "LupAway". kiri's has a name of its own, and it is the only one it reads, writes or takes out.
#[test]
fn kiris_line_never_takes_lups_out() {
    assert_eq!(NAME, "kiri-away");
}

#[test]
fn the_path_goes_between_quotes() {
    assert_eq!(command(Path::new(r"C:\Program Files\kiri\kiri.exe")), r#""C:\Program Files\kiri\kiri.exe""#);
}

#[test]
fn the_line_is_there_only_while_it_is_wanted() {
    let (list, program) = (Pretend::default(), Path::new(r"C:\kiri\kiri.exe"));
    assert!(!keeps(&list, false, program) && list.holds().is_none());
    assert!(keeps(&list, true, program));
    assert_eq!(list.holds().as_deref(), Some(r#""C:\kiri\kiri.exe""#));
    // One of a kiri that was somewhere else is put right.
    list.has(r#""D:\old\kiri.exe""#);
    assert!(keeps(&list, true, program));
    assert_eq!(list.holds().as_deref(), Some(r#""C:\kiri\kiri.exe""#));
    assert!(!keeps(&list, false, program) && list.holds().is_none());
}

#[test]
fn a_list_that_cannot_be_written_breaks_nothing() {
    let program = Path::new(r"C:\kiri\kiri.exe");
    let list = Pretend { refuses: true, ..Pretend::default() };
    assert!(!keeps(&list, true, program));
    assert!(!keeps(&list, false, program));
    // What was there and cannot be taken out is said to be there still.
    list.has("\"old\"");
    assert!(keeps(&list, false, program));
    // With nowhere to point at, nothing is put.
    assert!(!keeps(&Pretend::default(), true, Path::new("")));
}
