//! One external program, from start to end.
//!
//! The program and everything it starts live in a Job Object on Windows and in a process group on
//! Unix, so that ending it ends the whole tree. Both also cover the death of this application:
//! Windows closes the job with its last handle; on Linux the kernel signals the program, and
//! whatever it had started loses the pipe it writes to.

use std::{
    io::{self, Read},
    path::{Path, PathBuf},
    process::{ChildStdout, Command, ExitStatus, Stdio},
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

use process_wrap::std::{ChildWrapper, CommandWrap, KillOnDrop};
use pt_domain::ports::{Monitor, PortError};

/// How often a running program is checked against the user's cancellation.
const CANCEL_POLL: Duration = Duration::from_millis(100);
const EXIT_POLL: Duration = Duration::from_millis(10);
/// A program that has closed its output is given this long to exit.
const EXIT_GRACE: Duration = Duration::from_secs(5);
/// How much of the end of stderr an error carries.
const STDERR_LINES: usize = 12;
const STDERR_BYTES: usize = 4096;

#[derive(Debug, thiserror::Error)]
pub enum ToolError {
    #[error("cancelled")]
    Cancelled,
    #[error("{tool} was not found at {}", path.display())]
    Missing { tool: &'static str, path: PathBuf },
    /// Smart App Control, or a policy of the organization that manages the computer. The user or
    /// an administrator decides about it; trying again does not help.
    #[error(
        "Windows blocked {tool} ({}): Smart App Control or an application control policy does not \
         allow this program to run on this computer",
        path.display()
    )]
    Blocked { tool: &'static str, path: PathBuf },
    #[error("{tool} could not be run")]
    Run {
        tool: &'static str,
        #[source]
        source: io::Error,
    },
    /// `stderr` holds its last lines.
    #[error("{tool} failed{}: {stderr}", code.map(|code| format!(" ({code})")).unwrap_or_default())]
    Failed {
        tool: &'static str,
        /// Absent when a signal ended it.
        code: Option<i32>,
        stderr: String,
    },
}

impl ToolError {
    fn from_start(tool: &'static str, path: &Path, source: io::Error) -> Self {
        let path = path.to_owned();
        if source.raw_os_error().is_some_and(is_policy_error) {
            Self::Blocked { tool, path }
        } else if source.kind() == io::ErrorKind::NotFound {
            Self::Missing { tool, path }
        } else {
            Self::Run { tool, source }
        }
    }

    fn from_exit(tool: &'static str, path: &Path, status: ExitStatus, stderr: String) -> Self {
        let code = status.code();
        if code.is_some_and(is_policy_exit) {
            return Self::Blocked {
                tool,
                path: path.to_owned(),
            };
        }
        Self::Failed { tool, code, stderr }
    }
}

impl From<ToolError> for PortError {
    fn from(error: ToolError) -> Self {
        match error {
            ToolError::Cancelled => Self::Cancelled,
            ToolError::Missing { tool, .. } | ToolError::Blocked { tool, .. } => {
                Self::Unavailable {
                    what: tool.to_owned(),
                    reason: error.to_string(),
                }
            }
            ToolError::Run { tool, .. } | ToolError::Failed { tool, .. } => {
                Self::failed(format!("{tool} did not finish"), error)
            }
        }
    }
}

/// `ERROR_SYSTEM_INTEGRITY_*` in winerror.h; 4551 is the usual one.
fn is_policy_error(code: i32) -> bool {
    cfg!(windows) && matches!(code, 4550..=4559 | 4580..=4582)
}

/// `STATUS_SYSTEM_INTEGRITY_*`: the program was allowed to start, but not one of its libraries.
fn is_policy_exit(code: i32) -> bool {
    cfg!(windows) && code.cast_unsigned() >> 16 == 0xC0E9
}

/// Runs `command` until it exits, with `read_output` consuming what it prints.
///
/// The whole process tree ends as soon as the user cancels or `read_output` fails.
pub(crate) fn run<T, E: From<ToolError>>(
    tool: &'static str,
    mut command: Command,
    monitor: &dyn Monitor,
    read_output: impl FnOnce(&mut ChildStdout) -> Result<T, E>,
) -> Result<T, E> {
    if monitor.is_cancelled() {
        return Err(ToolError::Cancelled.into());
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let path = PathBuf::from(command.get_program());
    tracing::debug!(tool, ?command, "starting");
    let mut child = spawn(command).map_err(|source| ToolError::from_start(tool, &path, source))?;
    let (Some(mut stdout), Some(stderr)) = (child.stdout().take(), child.stderr().take()) else {
        let source = io::Error::other("its output is not connected");
        return Err(ToolError::Run { tool, source }.into());
    };

    let child = &Mutex::new(child);
    let cancelled = &AtomicBool::new(false);
    thread::scope(|scope| {
        let last_lines = scope.spawn(move || last_lines(stderr));
        let (running, ended) = mpsc::channel::<()>();
        scope.spawn(move || {
            while let Err(RecvTimeoutError::Timeout) = ended.recv_timeout(CANCEL_POLL) {
                if monitor.is_cancelled() {
                    cancelled.store(true, Ordering::Release);
                    kill(child);
                    break;
                }
            }
        });

        let output = read_output(&mut stdout);
        if output.is_err() {
            kill(child);
        }
        drop(stdout);
        let status = wait(child);
        drop(running);
        let stderr = last_lines.join().unwrap_or_default();

        if cancelled.load(Ordering::Acquire) {
            return Err(ToolError::Cancelled.into());
        }
        let output = output?;
        let status = status.map_err(|source| ToolError::Run { tool, source })?;
        if status.success() {
            Ok(output)
        } else {
            Err(ToolError::from_exit(tool, &path, status, stderr).into())
        }
    })
}

/// Runs `command` and returns everything it prints. For short answers only.
pub(crate) fn output(
    tool: &'static str,
    command: Command,
    monitor: &dyn Monitor,
) -> Result<Vec<u8>, ToolError> {
    run(tool, command, monitor, |stdout| {
        let mut bytes = Vec::new();
        stdout
            .read_to_end(&mut bytes)
            .map_err(|source| ToolError::Run { tool, source })?;
        Ok(bytes)
    })
}

fn spawn(command: Command) -> io::Result<Box<dyn ChildWrapper>> {
    let mut command = CommandWrap::from(command);
    #[cfg(windows)]
    {
        use process_wrap::std::{CreationFlags, JobObject};

        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command
            .wrap(CreationFlags(CREATE_NO_WINDOW))
            .wrap(JobObject);
    }
    #[cfg(unix)]
    command.wrap(process_wrap::std::ProcessGroup::leader());
    #[cfg(target_os = "linux")]
    command.wrap(process_wrap::std::PropagateThreadDeath::default());
    // Last, so that dropping it kills through the wrappers above.
    command.wrap(KillOnDrop);
    command.spawn()
}

type Child = Mutex<Box<dyn ChildWrapper>>;

fn lock(child: &Child) -> MutexGuard<'_, Box<dyn ChildWrapper>> {
    child.lock().unwrap_or_else(PoisonError::into_inner)
}

fn kill(child: &Child) {
    // It fails when the tree is already gone.
    if let Err(error) = lock(child).start_kill() {
        tracing::debug!(%error, "nothing left to end");
    }
}

/// Waits without holding the lock, which cancelling needs.
fn wait(child: &Child) -> io::Result<ExitStatus> {
    let mut deadline = Some(Instant::now() + EXIT_GRACE);
    loop {
        if let Some(status) = lock(child).try_wait()? {
            return Ok(status);
        }
        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            deadline = None;
            kill(child);
        }
        thread::sleep(EXIT_POLL);
    }
}

/// Drains `stderr` to its end, or the program would block on a full pipe, and keeps the last part.
fn last_lines(mut stderr: impl Read) -> String {
    let mut kept = Vec::new();
    let mut truncated = false;
    let mut buffer = [0; 1024];
    loop {
        match stderr.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => {
                kept.extend_from_slice(&buffer[..read]);
                let excess = kept.len().saturating_sub(STDERR_BYTES);
                truncated |= excess > 0;
                kept.drain(..excess);
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    let text = String::from_utf8_lossy(&kept);
    let lines: Vec<&str> = text
        .lines()
        .skip(usize::from(truncated))
        .map(str::trim_end)
        .filter(|line| !line.is_empty())
        .collect();
    lines[lines.len().saturating_sub(STDERR_LINES)..].join("\n")
}

#[cfg(test)]
mod tests {
    use std::{env, fs, io::Write, sync::atomic::AtomicBool};

    use pt_domain::ports::Unmonitored;

    use super::*;

    /// Cancelled from the test.
    #[derive(Default)]
    struct Switch(AtomicBool);

    impl Monitor for Switch {
        fn progress(&self, _fraction: f32) {}

        fn is_cancelled(&self) -> bool {
            self.0.load(Ordering::Relaxed)
        }
    }

    const ROLE: &str = "PT_MEDIA_TEST_ROLE";
    const HEARTBEAT: &str = "PT_MEDIA_TEST_HEARTBEAT";

    /// This test binary again, playing one of the roles of [`helper_process`].
    fn helper(role: &str, heartbeat: &Path) -> Command {
        let mut command = Command::new(env::current_exe().unwrap());
        command
            .args(["--exact", "process::tests::helper_process", "--nocapture"])
            .env(ROLE, role)
            .env(HEARTBEAT, heartbeat);
        command
    }

    /// Not a test by itself: the programs the tests below run.
    #[test]
    fn helper_process() {
        let Ok(role) = env::var(ROLE) else { return };
        let heartbeat = PathBuf::from(env::var_os(HEARTBEAT).unwrap());
        match role.as_str() {
            // Starts a grandchild that keeps no pipe open, as a detached helper would.
            "parent" => {
                let mut child = helper("beat", &heartbeat)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .unwrap();
                child.wait().unwrap();
            }
            "beat" => {
                for beat in 0..600 {
                    fs::write(&heartbeat, beat.to_string()).unwrap();
                    thread::sleep(Duration::from_millis(20));
                }
            }
            // An application with a tool running, for a test to kill.
            "application" => {
                // The kernel of Linux ends the program, not what it started in turn (see the top of
                // this module), and that grandchild holds no pipe to lose.
                let tool = if cfg!(windows) { "parent" } else { "beat" };
                let _ = output("helper", helper(tool, &heartbeat), &Unmonitored);
            }
            "fail" => {
                for line in 0..2000 {
                    eprintln!("line {line} ñ");
                }
                std::process::exit(7);
            }
            "endless" => {
                let mut stdout = io::stdout().lock();
                while stdout.write_all(&[b'x'; 4096]).is_ok() {}
            }
            role => panic!("no role {role}"),
        }
    }

    fn wait_for_beat(heartbeat: &Path) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !heartbeat.exists() {
            assert!(Instant::now() < deadline, "the helper never started");
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn assert_stopped(heartbeat: &Path) {
        let last = fs::read_to_string(heartbeat).unwrap();
        thread::sleep(Duration::from_millis(300));
        assert_eq!(fs::read_to_string(heartbeat).unwrap(), last, "still alive");
    }

    #[test]
    fn cancelling_ends_the_whole_tree_within_a_second() {
        let folder = tempfile::tempdir().unwrap();
        let heartbeat = folder.path().join("beat");
        let switch = Switch::default();
        let took = thread::scope(|scope| {
            let running = scope.spawn(|| output("helper", helper("parent", &heartbeat), &switch));
            wait_for_beat(&heartbeat);
            let cancelled = Instant::now();
            switch.0.store(true, Ordering::Relaxed);
            assert!(matches!(running.join().unwrap(), Err(ToolError::Cancelled)));
            cancelled.elapsed()
        });
        assert!(took < Duration::from_secs(1), "it took {took:?}");
        assert_stopped(&heartbeat);
    }

    #[test]
    fn no_process_survives_the_application() {
        let folder = tempfile::tempdir().unwrap();
        let heartbeat = folder.path().join("beat");
        let mut application = helper("application", &heartbeat)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        wait_for_beat(&heartbeat);
        application.kill().unwrap();
        application.wait().unwrap();
        thread::sleep(Duration::from_secs(1));
        assert_stopped(&heartbeat);
    }

    #[test]
    fn a_failure_carries_the_exit_code_and_the_last_lines() {
        let error = output("helper", helper("fail", Path::new("")), &Unmonitored).unwrap_err();
        let ToolError::Failed { tool, code, stderr } = error else {
            panic!("{error:?}");
        };
        assert_eq!((tool, code), ("helper", Some(7)));
        assert_eq!(stderr.lines().count(), STDERR_LINES);
        assert!(stderr.ends_with("line 1999 ñ"), "{stderr}");
    }

    #[test]
    fn a_reader_that_gives_up_stops_the_program() {
        let started = Instant::now();
        let result: Result<(), ToolError> = run(
            "helper",
            helper("endless", Path::new("")),
            &Unmonitored,
            |stdout| {
                stdout.read_exact(&mut [0; 10_000]).unwrap();
                Err(ToolError::Cancelled)
            },
        );
        assert!(matches!(result, Err(ToolError::Cancelled)));
        assert!(started.elapsed() < EXIT_GRACE);
    }

    #[test]
    fn a_cancelled_job_starts_nothing() {
        let switch = Switch(AtomicBool::new(true));
        let missing = Command::new("no-such-program");
        assert!(matches!(
            output("helper", missing, &switch),
            Err(ToolError::Cancelled)
        ));
    }

    #[test]
    fn a_missing_program_is_named() {
        let path = env::temp_dir().join("no such folder").join("tool");
        let error = output("tool", Command::new(&path), &Unmonitored).unwrap_err();
        assert!(matches!(&error, ToolError::Missing { path: p, .. } if *p == path));
        assert!(matches!(
            PortError::from(error),
            PortError::Unavailable { what, .. } if what == "tool"
        ));
    }

    #[cfg(windows)]
    #[test]
    fn a_program_windows_blocks_is_not_a_generic_failure() {
        use std::os::windows::process::ExitStatusExt;

        let path = Path::new("C:\\tools\\yt-dlp.exe");
        let at_start = ToolError::from_start("yt-dlp", path, io::Error::from_raw_os_error(4551));
        let blocked_library = ExitStatus::from_raw(0xC0E9_0002);
        let at_load = ToolError::from_exit("yt-dlp", path, blocked_library, String::new());
        for error in [at_start, at_load] {
            assert!(matches!(error, ToolError::Blocked { .. }), "{error:?}");
            assert!(error.to_string().contains("Smart App Control"));
            assert!(matches!(
                PortError::from(error),
                PortError::Unavailable { .. }
            ));
        }
        let missing = ToolError::from_start("yt-dlp", path, io::Error::from_raw_os_error(2));
        assert!(matches!(missing, ToolError::Missing { .. }));
    }
}
