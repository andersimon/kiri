//! Git for the context refresh: every order has a time by which it has to be done, can be stopped before it, runs
//! without the project's hooks and can be given an index of its own, so that nothing of the person's moves.

use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::repo;
use crate::sistema;

#[derive(Clone, Copy)]
pub struct Git<'a> {
    pub folder: &'a Path,
    /// An index apart, in place of the person's.
    pub index: Option<&'a Path>,
    pub until: Instant,
    /// Set from elsewhere once what is being done is no longer wanted: git is cut off as when its time is up.
    pub stop: Option<&'a AtomicBool>,
}

impl Git<'_> {
    /// What it answers, byte by byte. Past its time, it and whatever it opened are cut off.
    pub fn run(&self, args: &[&str], input: &[u8]) -> anyhow::Result<Vec<u8>> {
        let (status, said, wrong) = self.ran(args, Duration::ZERO, |into| _ = into.write_all(input))?;
        anyhow::ensure!(status.success(), "{}", String::from_utf8_lossy(&wrong).trim());
        Ok(said)
    }

    /// Whether it is no longer to go on: out of time, or not wanted.
    pub fn stopped(&self) -> bool {
        Instant::now() >= self.until || self.stop.is_some_and(|stop| stop.load(Ordering::Relaxed))
    }

    /// The same, with what it reads written as it goes. Once stopped, `feed` has to end, and git then has `leeway` to
    /// finish with what it was given, so as to leave nothing half written; what was cut short is an error all the same.
    pub fn fed(&self, args: &[&str], leeway: Duration, feed: impl FnOnce(&mut ChildStdin) + Send) -> anyhow::Result<Vec<u8>> {
        let (status, said, wrong) = self.ran(args, leeway, feed)?;
        anyhow::ensure!(!self.stopped(), "git took too long");
        anyhow::ensure!(status.success(), "{}", String::from_utf8_lossy(&wrong).trim());
        Ok(said)
    }

    /// Yes or no, as git answers it by how it ends: with 0 or with 1. Anything else is an error.
    pub fn says(&self, args: &[&str]) -> anyhow::Result<bool> {
        let (status, _, wrong) = self.ran(args, Duration::ZERO, |_| {})?;
        match status.code() {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => anyhow::bail!("{}", String::from_utf8_lossy(&wrong).trim()),
        }
    }

    /// How it ended, what it answered and what it complained of.
    fn ran(
        &self,
        args: &[&str],
        leeway: Duration,
        feed: impl FnOnce(&mut ChildStdin) + Send,
    ) -> anyhow::Result<(ExitStatus, Vec<u8>, Vec<u8>)> {
        anyhow::ensure!(!self.stopped(), "git took too long");
        // A folder that is not there: no hook of the project's or of the person's runs.
        let no_hooks = format!("core.hooksPath={}", std::env::temp_dir().join("kiri-no-hooks-here").display());
        let args: Vec<&str> = ["-c", &no_hooks, "-c", "core.fsmonitor=false"].into_iter().chain(args.iter().copied()).collect();
        let mut order = repo::orden(self.folder, &args);
        for other in ["DIR", "WORK_TREE", "COMMON_DIR", "OBJECT_DIRECTORY", "INDEX_FILE", "PREFIX"] {
            order.env_remove(format!("GIT_{other}"));
        }
        if let Some(index) = self.index {
            order.env("GIT_INDEX_FILE", index);
        }
        // What kiri keeps on its own is in nobody's name, and works where git has not been told who the person is.
        for who in ["GIT_AUTHOR", "GIT_COMMITTER"] {
            order.env(format!("{who}_NAME"), "kiri").env(format!("{who}_EMAIL"), "kiri@localhost");
        }
        order.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let (mut child, tie) = sistema::abre_atado(&mut order)?;
        let (mut into, mut out, mut err) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        std::thread::scope(|meanwhile| {
            // All at once: with much to say on both sides, each would wait for the other.
            meanwhile.spawn(move || into.take().map(|mut into| feed(&mut into)));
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
            let mut over = None;
            let ended = loop {
                if let Some(status) = child.try_wait()? {
                    break Some(status);
                }
                if self.stopped() && over.get_or_insert_with(Instant::now).elapsed() >= leeway {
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

#[cfg(test)]
mod tests {
    use std::io::Write as _;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    use super::Git;
    use crate::repo::pruebas::repo_de_usar_y_tirar;

    /// Sets the flag shortly, from another thread.
    fn stops_shortly(stop: &AtomicBool, does: impl FnOnce()) -> Duration {
        let began = Instant::now();
        std::thread::scope(|meanwhile| {
            meanwhile.spawn(|| {
                std::thread::sleep(Duration::from_millis(400));
                stop.store(true, Ordering::Relaxed);
            });
            does();
        });
        began.elapsed()
    }

    #[test]
    fn stopped_git_is_cut_off_at_once() {
        let base = repo_de_usar_y_tirar("git-stopped");
        let stop = AtomicBool::new(false);
        let git = Git { folder: &base, index: None, until: Instant::now() + Duration::from_secs(60), stop: Some(&stop) };
        let took = stops_shortly(&stop, || {
            // It goes on for as long as it is asked about things, and it is asked for half a minute.
            let asks = git.fed(&["cat-file", "--batch-check"], Duration::ZERO, |into| {
                for _ in 0..600 {
                    if writeln!(into, "HEAD").is_err() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            });
            assert!(asks.is_err());
        });
        assert!(took < Duration::from_secs(10), "{took:?}");
        // And nothing more is started.
        assert!(git.run(&["status"], b"").is_err());
    }

    #[test]
    fn stopped_while_it_is_being_given_files_it_ends_what_it_has_and_leaves_no_rubbish() {
        let base = repo_de_usar_y_tirar("git-stopped-fed");
        let stop = AtomicBool::new(false);
        let git = Git { folder: &base, index: None, until: Instant::now() + Duration::from_secs(60), stop: Some(&stop) };
        let took = stops_shortly(&stop, || {
            let given = git.fed(&["fast-import", "--quiet"], Duration::from_secs(5), |into| {
                for n in 0.. {
                    let text = format!("one of very many {n}\n");
                    let sent = write!(into, "blob\ndata {}\n{text}\n", text.len());
                    if git.stopped() || sent.is_err() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
            });
            assert!(given.is_err(), "what was cut short cannot count");
        });
        assert!(took < Duration::from_secs(10), "{took:?}");
        let said = crate::repo::en_bruto(&base, &["count-objects", "-v"], b"").unwrap();
        assert!(String::from_utf8_lossy(&said).contains("garbage: 0"), "{}", String::from_utf8_lossy(&said));
    }
}
