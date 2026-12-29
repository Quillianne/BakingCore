//! Starts the process of a plugin, watches it, and starts it again if it stops.

#[cfg(target_os = "linux")]
use std::ffi::{OsStr, OsString};
use std::{path::PathBuf, process::Stdio, sync::Arc, time::Duration};

use bakingcore_api::{
    manifest::Logic,
    names::Name,
    rpc::{ENV_DATA, ENV_TOKEN, ENV_URL, PATH, Role},
};
use serde_json::Value;
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, BufReader},
    process::{Child, Command},
    sync::watch,
    task::JoinHandle,
    time::{Instant, sleep, timeout},
};

use crate::{
    package::Package,
    shared::{Identity, Opened, Shared, Status},
};

/// Time given to a plugin to say that it is ready.
const START_TIMEOUT: Duration = Duration::from_secs(20);
/// Time given to a plugin to save its work when asked to stop.
const STOP_TIMEOUT: Duration = Duration::from_secs(3);
/// After running for this long, earlier crashes are forgotten.
const STABLE: Duration = Duration::from_secs(60);
const MAX_FAILURES: u32 = 5;
const FIRST_DELAY: Duration = Duration::from_millis(500);
/// Longest line of a plugin's output that is kept whole.
const LONGEST_LINE: usize = 8 * 1024;

/// The task that keeps a plugin running.
pub(crate) struct Supervisor {
    stop: watch::Sender<bool>,
    task: JoinHandle<()>,
}

impl Supervisor {
    pub(crate) fn start(shared: Arc<Shared>, package: Arc<Package>) -> Self {
        let (stop, stopping) = watch::channel(false);
        let task = tokio::spawn(supervise(shared, package, stopping));
        Self { stop, task }
    }

    /// Asks the plugin to stop, then makes sure that it did.
    pub(crate) async fn stop(mut self) {
        self.stop.send_replace(true);
        let _ = (&mut self.task).await;
    }
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        // The process dies with the task that holds it.
        self.task.abort();
    }
}

async fn supervise(
    shared: Arc<Shared>,
    package: Arc<Package>,
    mut stopping: watch::Receiver<bool>,
) {
    let plugin = &package.manifest.id;
    let mut failures = 0;
    loop {
        shared.set_status(plugin, Status::Starting);
        let started = Instant::now();
        let token = shared.issue_token(Identity {
            plugin: plugin.clone(),
            role: Role::Logic,
            page: None,
            variant: None,
            link: Opened::Link(None),
            source: None,
        });
        let outcome = run_once(&shared, &package, &token, &mut stopping).await;
        shared.revoke_token(&token);
        shared
            .close_sessions(|identity| identity.plugin == *plugin && identity.role == Role::Logic);

        let Err(reason) = outcome else { return };
        if started.elapsed() >= STABLE {
            failures = 0;
        }
        failures += 1;
        tracing::warn!(%plugin, reason, failures, "the plugin stopped");
        if failures >= MAX_FAILURES {
            return shared.set_status(plugin, Status::Failed { reason });
        }
        shared.set_status(plugin, Status::Restarting { reason });
        tokio::select! {
            () = sleep(FIRST_DELAY * 2_u32.pow(failures - 1)) => {}
            () = asked(&mut stopping) => return,
        }
    }
}

/// Waits for the app to ask for a stop.
async fn asked(stopping: &mut watch::Receiver<bool>) {
    let _ = stopping.wait_for(|stop| *stop).await;
}

/// Runs the process until it ends. Returns `Ok` if we asked for it, and the
/// reason otherwise.
async fn run_once(
    shared: &Shared,
    package: &Package,
    token: &str,
    stopping: &mut watch::Receiver<bool>,
) -> Result<(), String> {
    let plugin = &package.manifest.id;
    let mut child = spawn(shared, package, token)?;
    forward(plugin, "output", child.stdout.take());
    forward(plugin, "error", child.stderr.take());

    let Some(mut ready) = shared
        .lock()
        .plugins
        .get(plugin)
        .map(|plugin| plugin.ready.subscribe())
    else {
        return Ok(());
    };
    let trouble = async {
        let is_ready = timeout(START_TIMEOUT, ready.wait_for(Option::is_some))
            .await
            .is_ok();
        if !is_ready {
            return "it did not say that it is ready in time";
        }
        let _ = ready.wait_for(Option::is_none).await;
        // A process that ends closes its connection just before.
        sleep(Duration::from_secs(1)).await;
        "it lost its connection"
    };

    let reason = tokio::select! {
        status = child.wait() => {
            return Err(match status {
                Ok(status) => format!("it ended by itself ({status})"),
                Err(error) => error.to_string(),
            });
        }
        reason = trouble => reason,
        () = asked(stopping) => {
            stop(shared, plugin, &mut child).await;
            return Ok(());
        }
    };
    let _ = child.kill().await;
    Err(reason.into())
}

async fn stop(shared: &Shared, plugin: &Name, child: &mut Child) {
    let session = shared
        .lock()
        .plugins
        .get(plugin)
        .and_then(|plugin| plugin.ready.borrow().clone());
    if let Some(session) = session {
        session.notify("stop", Value::Null);
        if timeout(STOP_TIMEOUT, child.wait()).await.is_ok() {
            return;
        }
        tracing::warn!(%plugin, "the plugin did not stop when asked");
    }
    let _ = child.kill().await;
}

fn spawn(shared: &Shared, package: &Package, token: &str) -> Result<Child, String> {
    let file = |path: &str| package.folder.join(path);
    let (program, script): (PathBuf, _) = match &package.manifest.logic {
        Some(Logic::Node(script)) => (shared.node.clone(), Some(file(script.as_str()))),
        Some(Logic::Executable(programs)) => {
            let program = programs
                .current()
                .ok_or("it has no program for this system")?;
            (file(program.as_str()), None)
        }
        None => return Err("it has no program".into()),
    };
    let data = shared
        .data_folder
        .join("files")
        .join(package.manifest.id.as_str());
    std::fs::create_dir_all(&data).map_err(|error| format!("{}: {error}", data.display()))?;

    let mut command = Command::new(&program);
    command
        .args(script)
        .current_dir(&package.folder)
        .env(ENV_URL, format!("ws://127.0.0.1:{}{PATH}", shared.port))
        .env(ENV_TOKEN, token)
        .env(ENV_DATA, data)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        // Otherwise each plugin opens a black window.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(target_os = "linux")]
    leave_app_image(command.as_std_mut());
    let child = command
        .spawn()
        .map_err(|error| format!("{} cannot be started: {error}", program.display()))?;
    #[cfg(windows)]
    die_with_the_app(&child);
    Ok(child)
}

/// Windows leaves the processes of plugins alone when the app is killed, by its
/// installer for example, which could then not replace Node.js.
#[cfg(windows)]
fn die_with_the_app(child: &Child) {
    use std::sync::OnceLock;
    use win32job::{ExtendedLimitInfo, Job};

    // Windows closes it with the app, whatever the reason.
    static JOB: OnceLock<Option<Job>> = OnceLock::new();
    let job = JOB.get_or_init(|| {
        let mut limits = ExtendedLimitInfo::new();
        limits.limit_kill_on_job_close();
        Job::create_with_limit_info(&limits)
            .inspect_err(|error| tracing::warn!(%error, "plugins could outlive the app"))
            .ok()
    });
    if let (Some(job), Some(handle)) = (job, child.raw_handle())
        && let Err(error) = job.assign_process(handle as isize)
    {
        tracing::warn!(%error, "this plugin could outlive the app");
    }
}

/// An AppImage makes programs look for libraries in its own folder, which can
/// break those that are not part of it, plugins included.
#[cfg(target_os = "linux")]
pub fn leave_app_image(command: &mut std::process::Command) {
    let Some(folder) = std::env::var_os("APPDIR") else {
        return;
    };
    // It is the one of the AppImage, whatever the user chose.
    command.env_remove("GTK_THEME");
    for (name, value) in std::env::vars_os() {
        match outside(&folder, &value) {
            Some(kept) if kept.is_empty() => command.env_remove(name),
            Some(kept) => command.env(name, kept),
            None => continue,
        };
    }
}

/// Removes from a list of paths those that are in a folder. `None` if there is
/// nothing to change.
#[cfg(target_os = "linux")]
fn outside(folder: &OsStr, paths: &OsStr) -> Option<OsString> {
    let is_inside = |path: &PathBuf| path.starts_with(folder);
    if !std::env::split_paths(paths).any(|path| is_inside(&path)) {
        return None;
    }
    std::env::join_paths(std::env::split_paths(paths).filter(|path| !is_inside(path))).ok()
}

/// Copies what the process prints to the log.
fn forward(
    plugin: &Name,
    stream: &'static str,
    output: Option<impl AsyncRead + Unpin + Send + 'static>,
) {
    let Some(output) = output else { return };
    let plugin = plugin.clone();
    tokio::spawn(async move {
        let mut output = BufReader::new(output);
        let mut line = Vec::new();
        while matches!(output.read_until(b'\n', &mut line).await, Ok(length) if length > 0) {
            line.truncate(LONGEST_LINE);
            let text = String::from_utf8_lossy(&line);
            let text = text.trim_end();
            if stream == "error" {
                tracing::warn!(%plugin, "{text}");
            } else {
                tracing::info!(%plugin, "{text}");
            }
            line.clear();
        }
    });
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn forgets_the_folders_of_an_app_image() {
        let outside = |paths: &str| outside("/tmp/.mount".as_ref(), paths.as_ref());
        assert_eq!(outside("/usr/bin:/bin"), None);
        assert_eq!(outside("/tmp/.mounted"), None);
        assert_eq!(outside("/tmp/.mount/usr/lib:"), Some("".into()));
        assert_eq!(
            outside("/tmp/.mount/usr/bin:/usr/bin:/bin"),
            Some("/usr/bin:/bin".into())
        );
    }
}
