//! Git for the context refresh: every order has a time by which it has to be done, runs without the project's hooks
//! and can be given an index of its own, so that nothing of the person's moves.

use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::time::{Duration, Instant};

use crate::repo;
use crate::sistema;

#[derive(Clone, Copy)]
pub struct Git<'a> {
    pub folder: &'a Path,
    /// An index apart, in place of the person's.
    pub index: Option<&'a Path>,
    pub until: Instant,
}

impl Git<'_> {
    /// What it answers, byte by byte. Past its time, it and whatever it opened are cut off.
    pub fn run(&self, args: &[&str], input: &[u8]) -> anyhow::Result<Vec<u8>> {
        let (status, said, wrong) = self.ran(args, input)?;
        anyhow::ensure!(status.success(), "{}", String::from_utf8_lossy(&wrong).trim());
        Ok(said)
    }

    /// Yes or no, as git answers it by how it ends: with 0 or with 1. Anything else is an error.
    pub fn says(&self, args: &[&str]) -> anyhow::Result<bool> {
        let (status, _, wrong) = self.ran(args, b"")?;
        match status.code() {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => anyhow::bail!("{}", String::from_utf8_lossy(&wrong).trim()),
        }
    }

    /// How it ended, what it answered and what it complained of.
    fn ran(&self, args: &[&str], input: &[u8]) -> anyhow::Result<(ExitStatus, Vec<u8>, Vec<u8>)> {
        anyhow::ensure!(Instant::now() < self.until, "git took too long");
        // A folder that is not there: no hook of the project's or of the person's runs.
        let no_hooks = format!("core.hooksPath={}", std::env::temp_dir().join("lup-no-hooks-here").display());
        let args: Vec<&str> = ["-c", &no_hooks, "-c", "core.fsmonitor=false"].into_iter().chain(args.iter().copied()).collect();
        let mut order = repo::orden(self.folder, &args);
        for other in ["DIR", "WORK_TREE", "COMMON_DIR", "OBJECT_DIRECTORY", "INDEX_FILE", "PREFIX"] {
            order.env_remove(format!("GIT_{other}"));
        }
        if let Some(index) = self.index {
            order.env("GIT_INDEX_FILE", index);
        }
        // What Lup keeps on its own is in nobody's name, and works where git has not been told who the person is.
        for who in ["GIT_AUTHOR", "GIT_COMMITTER"] {
            order.env(format!("{who}_NAME"), "Lup").env(format!("{who}_EMAIL"), "lup@localhost");
        }
        order.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let (mut child, tie) = sistema::abre_atado(&mut order)?;
        let (mut into, mut out, mut err) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        std::thread::scope(|meanwhile| {
            // All at once: with much to say on both sides, each would wait for the other.
            meanwhile.spawn(move || into.take().map(|mut into| into.write_all(input).ok()));
            let said = meanwhile.spawn(move || {
                let mut all = vec![];
                out.as_mut().map(|out| out.read_to_end(&mut all).ok());
                all
            });
            let wrong = meanwhile.spawn(move || {
                let mut all = vec![];
                err.as_mut().map(|err| err.read_to_end(&mut all).ok());
                all
            });
            let ended = loop {
                if let Some(status) = child.try_wait()? {
                    break Some(status);
                }
                if Instant::now() >= self.until {
                    tie.corta();
                    child.wait()?;
                    break None;
                }
                std::thread::sleep(Duration::from_millis(5));
            };
            let (said, wrong) = (said.join().unwrap_or_default(), wrong.join().unwrap_or_default());
            match ended {
                Some(status) => Ok((status, said, wrong)),
                None => anyhow::bail!("git took too long"),
            }
        })
    }

    /// One line of an answer. Only the end of the line is taken off: a path may begin, or end, with a space.
    pub fn line(&self, args: &[&str]) -> anyhow::Result<String> {
        Ok(String::from_utf8_lossy(&self.run(args, b"")?).trim_end_matches(['\r', '\n']).to_string())
    }

    /// An answer asked for with "-z", in its pieces.
    pub fn pieces(&self, args: &[&str]) -> anyhow::Result<Vec<String>> {
        let said = self.run(args, b"")?;
        Ok(String::from_utf8_lossy(&said).split('\0').filter(|piece| !piece.is_empty()).map(String::from).collect())
    }
}

/// The top folder of the project's repository, or nothing if it has none. With a ".git" that git will not read, that is
/// an error: there it is not the same as having none.
pub fn root(folder: &Path) -> anyhow::Result<Option<PathBuf>> {
    match repo::raiz(folder) {
        Ok(root) => Ok(Some(root)),
        Err(_) if !folder.ancestors().any(|above| above.join(".git").exists()) => Ok(None),
        Err(error) => Err(error),
    }
}
