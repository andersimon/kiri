//! kiri opening by itself when the person signs in to Windows. Only while some chat has `/away` on, so that a restart of
//! Windows does not leave its work waiting for someone to open kiri: a line of kiri's in the person's own start-up list.
//! With `KIRI_DATOS` set, as in scripts, and in tests, the list is a file: the real one is never touched.

use std::io;
use std::path::{Path, PathBuf};

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};

/// kiri's line in a start-up list.
pub trait List {
    fn read(&self) -> Option<String>;
    fn write(&self, command: &str) -> io::Result<()>;
    /// If it was not there, that is well too.
    fn remove(&self) -> io::Result<()>;
}

/// What is run: the path between quotes, or one with spaces would be cut at the first.
pub fn command(program: &Path) -> String {
    format!("\"{}\"", program.display())
}

/// Leaves the line there, or takes it out. Whether it is there afterwards. A list that cannot be written, as where a
/// policy forbids it, stops nothing else.
pub fn keeps(list: &dyn List, wanted: bool, program: &Path) -> bool {
    if !wanted {
        return list.remove().is_err() && list.read().is_some();
    }
    if program.as_os_str().is_empty() {
        return false;
    }
    let command = command(program);
    if list.read().as_deref() == Some(command.as_str()) {
        return true;
    }
    list.write(&command).inspect_err(|error| eprintln!("{error}")).is_ok()
}

/// The line of the person who is using kiri: in Windows, or in a file where kiri is not to touch Windows.
pub fn of_this_person() -> Box<dyn List> {
    if let Some(data) = std::env::var_os("KIRI_DATOS") {
        return Box::new(InAFile(PathBuf::from(data).join("startup.txt")));
    }
    if cfg!(any(test, feature = "manejo")) {
        return Box::new(InAFile(std::env::temp_dir().join(format!("kiri-startup-{}.txt", std::process::id()))));
    }
    Box::new(OfWindows)
}

struct InAFile(PathBuf);

impl List for InAFile {
    fn read(&self) -> Option<String> {
        std::fs::read_to_string(&self.0).ok()
    }

    fn write(&self, command: &str) -> io::Result<()> {
        std::fs::write(&self.0, command)
    }

    fn remove(&self) -> io::Result<()> {
        match std::fs::remove_file(&self.0) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }
}

/// `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`. If the person has turned the line off in Windows, or a policy
/// ignores it, Windows says so elsewhere and kiri leaves that as it is.
struct OfWindows;

const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// A name of its own, so that a line the person made for kiri is not taken out.
const NAME: &str = "kiri-away";

/// As Windows takes a text, with its zero at the end.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn failed(code: u32) -> io::Error {
    io::Error::from_raw_os_error(code as i32)
}

impl List for OfWindows {
    fn read(&self) -> Option<String> {
        let (key, name) = (wide(KEY), wide(NAME));
        // A line of the list is of 260 at most: a longer one is not kiri's.
        let mut text = [0_u16; 1024];
        let mut bytes = size_of_val(&text) as u32;
        // SAFETY: both texts end in zero; it writes into `text`, `bytes` at most, and says in it how much.
        let code = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                text.as_mut_ptr().cast(),
                &raw mut bytes,
            )
        };
        let length = (bytes as usize / 2).min(text.len());
        (code == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&text[..length]).trim_end_matches('\0').to_string())
    }

    fn write(&self, command: &str) -> io::Result<()> {
        let (key, name, command) = (wide(KEY), wide(NAME), wide(command));
        let bytes = size_of_val(command.as_slice()) as u32;
        // SAFETY: the three texts end in zero and live until it returns; of `command` it reads the `bytes` it measures.
        let code = unsafe {
            RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, command.as_ptr().cast(), bytes)
        };
        if code == ERROR_SUCCESS { Ok(()) } else { Err(failed(code)) }
    }

    fn remove(&self) -> io::Result<()> {
        let (key, name) = (wide(KEY), wide(NAME));
        // SAFETY: both texts end in zero and live until it returns.
        match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) } {
            ERROR_SUCCESS | ERROR_FILE_NOT_FOUND => Ok(()),
            code => Err(failed(code)),
        }
    }
}

#[cfg(test)]
pub mod tests;
