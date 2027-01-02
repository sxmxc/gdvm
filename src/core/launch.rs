use super::paths::Paths;
use anyhow::{Context, Result};
use std::{
    io::{self, Read},
    path::PathBuf,
    process::{Child, Command, ExitStatus, Stdio},
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant},
};

const STARTUP: Duration = Duration::from_secs(3);
const TAIL: usize = 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Editor,
    OpenWith,
    Game,
}

pub struct Editor {
    pub pending_build: Option<i64>,
    pub pending_launch: Option<(PathBuf, i64)>,
    pub id: String,
    binary: PathBuf,
    child: Child,
    started: Instant,
    running: bool,
    reader: Option<io::PipeReader>,
    stderr: Receiver<String>,
    exit: Option<(ExitStatus, Instant)>,
}

pub enum Event {
    Running,
    Exit(Result<String>),
}

fn detached(command: &mut Command) -> &mut Command {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    command
}

// Keep draining after the diagnostic window. Never wait for newline or
// allocate proportionally to the amount of output produced by an editor.
fn drain(mut reader: impl Read) -> String {
    let mut chunk = [0; 8192];
    let mut tail = Vec::with_capacity(TAIL);
    loop {
        match reader.read(&mut chunk) {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Ok(0) | Err(_) => break,
            Ok(n) => {
                tail.drain(..(tail.len() + n).saturating_sub(TAIL).min(tail.len()));
                tail.extend_from_slice(&chunk[n.saturating_sub(TAIL)..n]);
            }
        }
    }
    String::from_utf8_lossy(&tail)
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

impl Paths {
    pub fn nearest_project(&self) -> Option<&std::path::Path> {
        self.cwd
            .ancestors()
            .find(|dir| dir.join("project.godot").is_file())
    }
    pub fn launch(&self, id: &str) -> Result<Editor> {
        self.launch_at(id, self.nearest_project(), Mode::Editor)
    }
    pub fn launch_at(
        &self,
        id: &str,
        project: Option<&std::path::Path>,
        mode: Mode,
    ) -> Result<Editor> {
        let build = self.load(id)?;
        build
            .check_binary()
            .with_context(|| format!("Cannot start {id} at {}", build.binary.display()))?;
        let mut command = Command::new(&build.binary);
        if let Some(project) = project {
            anyhow::ensure!(
                project.join("project.godot").is_file(),
                "Project no longer available"
            );
            command.current_dir(project);
            if mode != Mode::Game {
                command.arg("--editor");
            }
        } else {
            command.current_dir(&self.cwd).arg("--project-manager");
        }
        let (reader, writer) = io::pipe()?;
        let input = reader.try_clone()?;
        let (tx, stderr) = mpsc::channel();
        std::thread::Builder::new().spawn(move || {
            let _ = tx.send(drain(input));
        })?;
        let child = detached(&mut command)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(writer)
            .spawn()
            .with_context(|| format!("Could not start {}", build.binary.display()))?;
        Ok(Editor {
            id: id.into(),
            pending_build: Some(time::OffsetDateTime::now_utc().unix_timestamp()),
            pending_launch: project
                .and_then(|p| p.canonicalize().ok())
                .map(|path| (path, time::OffsetDateTime::now_utc().unix_timestamp())),
            binary: build.binary,
            child,
            started: Instant::now(),
            running: false,
            reader: Some(reader),
            stderr,
            exit: None,
        })
    }
}

impl Editor {
    #[cfg(all(test, unix))]
    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        let status = self.child.wait()?;
        self.reader.take();
        Ok(status)
    }

    // Called once per UI tick, independently for every editor. An inherited
    // stderr handle in a grandchild must not delay reporting a failed exit.
    pub fn poll(&mut self) -> Option<Event> {
        if self.exit.is_none() {
            match self.child.try_wait() {
                Ok(None) if !self.running && self.started.elapsed() >= STARTUP => {
                    self.running = true;
                    return Some(Event::Running);
                }
                Ok(None) => return None,
                Ok(Some(status)) => self.exit = Some((status, Instant::now())),
                Err(e) => {
                    return Some(Event::Exit(Err(anyhow::Error::new(e).context(format!(
                        "Cannot monitor {} ({})",
                        self.id,
                        self.binary.display()
                    )))));
                }
            }
        }
        let (status, when) = self.exit?;
        self.reader.take();
        if status.success() {
            return Some(Event::Exit(Ok(format!("{} exited normally", self.id))));
        }
        let stderr = match self.stderr.try_recv() {
            Ok(text) => text,
            Err(TryRecvError::Empty) if when.elapsed() < Duration::from_millis(200) => return None,
            Err(_) => String::new(),
        };
        let reason = if self.running {
            "exited"
        } else {
            "failed during startup"
        };
        let detail = if stderr.trim().is_empty() {
            String::new()
        } else {
            format!(" · {}", stderr.trim())
        };
        Some(Event::Exit(Err(anyhow::anyhow!(
            "{} {reason} ({status}){detail} · {}",
            self.id,
            self.binary.display()
        ))))
    }
}

// GDVM may exit before the editor. Hand the read end to an independent
// drain so subsequent stderr writes cannot cause SIGPIPE or fill the pipe.
impl Drop for Editor {
    fn drop(&mut self) {
        if let Some(reader) = self.reader.take()
            && let Ok(exe) = std::env::current_exe()
        {
            let _ = detached(&mut Command::new(exe))
                .arg("--gdvm-drain-stderr")
                .stdin(reader)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
        }
    }
}
