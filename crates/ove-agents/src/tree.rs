//! An agent's whole process tree, so that Stop and the time limit end everything it started: on Windows the agent is
//! often `cmd.exe` running `npx.cmd`, which starts node, the adapter, the agent itself and the app's MCP server.
//!
//! - Windows: the agent is put in a job object that ends every process in it when its handle closes
//!   (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`). The handle closes on [`Killer::kill`], and also when the app exits or
//!   crashes, so no agent outlives the app. Processes the agent starts later join the job.
//! - macOS and other Unix systems: the agent leads a new process group, and the group is signalled.

use std::process::{Child, Command};
use std::sync::{Arc, Mutex};

/// Ends an agent's process tree. Cloneable, so the app can end a session that a turn holds (the app's exit).
#[derive(Clone)]
pub struct Killer {
    group: Arc<Mutex<Option<Group>>>,
}

struct Group {
    pid: u32,
    #[cfg(windows)]
    job: Option<win32job::Job>,
}

/// Sets up `cmd` so the process it starts can be ended with its children.
pub fn prepare(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: the agent is a console program; no window may flash over the app.
        cmd.creation_flags(0x0800_0000);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
}

/// Takes charge of a process started from a command set up with [`prepare`].
pub fn adopt(child: &Child) -> Killer {
    let pid = child.id();
    #[cfg(windows)]
    let group = {
        use std::os::windows::io::AsRawHandle;
        let mut info = win32job::ExtendedLimitInfo::new();
        info.limit_kill_on_job_close();
        let job = win32job::Job::create_with_limit_info(&info).and_then(|job| {
            job.assign_process(child.as_raw_handle() as isize)?;
            Ok(job)
        });
        match job {
            Ok(job) => Group { pid, job: Some(job) },
            Err(e) => {
                tracing::warn!(error = %e, "the agent could not be put in a job object; Stop ends it with taskkill");
                Group { pid, job: None }
            }
        }
    };
    #[cfg(not(windows))]
    let group = Group { pid };
    Killer { group: Arc::new(Mutex::new(Some(group))) }
}

impl Killer {
    /// Ends the process and everything it started. Calling it again does nothing.
    pub fn kill(&self) {
        let group = self.group.lock().map(|mut g| g.take()).unwrap_or_else(|e| e.into_inner().take());
        if let Some(g) = group {
            g.end();
        }
    }
}

impl Group {
    #[cfg(windows)]
    fn end(self) {
        match self.job {
            // Closing the job's handle ends every process in it.
            Some(job) => drop(job),
            None => {
                let _ = Command::new("taskkill")
                    .args(["/T", "/F", "/PID", &self.pid.to_string()])
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status();
            }
        }
    }

    #[cfg(not(windows))]
    fn end(self) {
        // The agent leads its own process group (`process_group(0)`): its id is the group's.
        let _ = Command::new("kill")
            .args(["-KILL", "--", &format!("-{}", self.pid)])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
}
