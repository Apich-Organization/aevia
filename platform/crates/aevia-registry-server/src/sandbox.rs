//! The separate playground worker. The registry process never launches containers.

use std::io;
use std::net::SocketAddr;
use std::path::Path;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use axum::Json;
use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::http::header;
use axum::routing::post;
use subtle::ConstantTimeEq as _;
use tokio::io::AsyncRead;
use tokio::io::AsyncReadExt as _;
use tokio::io::AsyncWriteExt as _;
use tokio::process::Command;
use tokio::sync::Semaphore;

use crate::config::ConfigError;
use crate::config::required;
use crate::config::var;
use crate::error::ApiError;
use crate::error::ApiResult;
use crate::playground::MAX_JSON;
use crate::playground::MAX_OUTPUT;
use crate::playground::PlaygroundMode;
use crate::playground::Program;
use crate::playground::RunResult;
use crate::playground::RunStatus;
use crate::playground::busy;
use crate::playground::unavailable;
use crate::playground::validate_token;

const RUN_TIMEOUT: Duration = Duration::from_secs(7);
const CLEANUP_TIMEOUT: Duration = Duration::from_secs(2);
const CONTAINER_TIMEOUT: &str = "10";
const ENTRY_RUN: &str = "/bin/cat > main.aev && exec /usr/local/bin/aevia --max-stack 16 --budget 100000 --jobs 1 --color never --caps= run main.aev </dev/null";
const ENTRY_CHECK: &str = "/bin/cat > main.aev && exec /usr/local/bin/aevia --max-stack 16 --budget 100000 --jobs 1 --color never check main.aev </dev/null";
const ENTRY_TEST: &str = "/bin/cat > main.aev && exec /usr/local/bin/aevia --max-stack 16 --budget 100000 --jobs 1 --color never --caps= test main.aev </dev/null";
const ENTRY_FORMAT: &str = "/bin/cat > main.aev && /usr/local/bin/aevia fmt main.aev </dev/null >/dev/null && exec /bin/cat main.aev";

#[allow(
    clippy::single_call_fn,
    reason = "maps playground mode to a fixed shell command template"
)]
const fn entry_for_mode(mode: PlaygroundMode) -> &'static str {
    match mode {
        | PlaygroundMode::Run => ENTRY_RUN,
        | PlaygroundMode::Check => ENTRY_CHECK,
        | PlaygroundMode::Test => ENTRY_TEST,
        | PlaygroundMode::Format => ENTRY_FORMAT,
    }
}

/// Execution backend for the playground worker.
pub enum WorkerBackend {
    /// Rootless Podman container with cgroup v2 and no network.
    Podman {
        /// Local runtime container image name.
        image: String,
    },
    /// Unsandboxed local Aevia CLI binary for loopback-only development.
    LocalDev {
        /// Path to the `aevia` CLI binary.
        aevia_bin: PathBuf,
    },
}

/// Configuration for the playground worker.
pub struct WorkerConfig {
    /// Private HTTP socket reached by the registry or its private TLS proxy.
    pub bind: SocketAddr,
    /// Execution backend (rootless Podman or local-dev CLI).
    pub backend: WorkerBackend,
    token: String,
}

#[allow(
    clippy::single_call_fn,
    reason = "shared loopback bind and bearer token parsing for all worker backends"
)]
fn bind_and_token_from_env() -> Result<(SocketAddr, String), ConfigError> {
    let bind = var("AEVIA_PLAYGROUND_BIND")
        .as_deref()
        .unwrap_or("127.0.0.1:9081")
        .parse::<SocketAddr>()
        .map_err(|_| {
            ConfigError {
                message: "AEVIA_PLAYGROUND_BIND must be a socket address".to_string(),
            }
        })?;
    if !bind.ip().is_loopback() {
        return Err(ConfigError {
            message:
                "AEVIA_PLAYGROUND_BIND must be loopback; use a private TLS proxy for remote access"
                    .to_string(),
        });
    }
    let token = required("AEVIA_PLAYGROUND_TOKEN")?;
    validate_token(&token)?;
    Ok((bind, token))
}

impl WorkerConfig {
    /// Reads the bind address, preinstalled image and bearer key for Podman mode.
    ///
    /// # Errors
    ///
    /// Returns a configuration error for a missing or malformed setting.
    pub fn from_env() -> Result<Self, ConfigError> {
        let (bind, token) = bind_and_token_from_env()?;
        let image = required("AEVIA_PLAYGROUND_IMAGE")?;
        if !image.starts_with(|character: char| character.is_ascii_alphanumeric())
            || image.contains(char::is_whitespace)
        {
            return Err(ConfigError {
                message: "AEVIA_PLAYGROUND_IMAGE must name the local runtime image".to_string(),
            });
        }
        Ok(Self {
            bind,
            backend: WorkerBackend::Podman { image },
            token,
        })
    }

    /// Reads the loopback bind address and bearer key for `--local-dev` mode.
    ///
    /// # Errors
    ///
    /// Returns a configuration error for a missing or malformed setting.
    pub fn local_dev_from_env(aevia_bin: PathBuf) -> Result<Self, ConfigError> {
        let (bind, token) = bind_and_token_from_env()?;
        Ok(Self {
            bind,
            backend: WorkerBackend::LocalDev { aevia_bin },
            token,
        })
    }

    /// Checks the worker host before accepting requests.
    ///
    /// # Errors
    ///
    /// Returns an error when the configured runtime (rootless Podman with cgroup
    /// v2 and the preinstalled image, or the local-dev `aevia` binary) is unavailable.
    pub async fn check_runtime(&self) -> io::Result<()> {
        match &self.backend {
            | WorkerBackend::Podman { image } => {
                // Podman inspects host and storage metadata here, before accepting work.
                let info = tokio::time::timeout(
                    Duration::from_secs(60),
                    podman()
                        .args([
                            "info",
                            "--format",
                            "{{.Host.Security.Rootless}} {{.Host.CgroupsVersion}}",
                        ])
                        .output(),
                )
                .await
                .map_err(|_| {
                    io::Error::new(
                        io::ErrorKind::TimedOut,
                        "timed out checking rootless Podman and cgroup v2",
                    )
                })??;
                let host = String::from_utf8_lossy(&info.stdout);
                if !info.status.success() || host.trim() != "true v2" {
                    return Err(io::Error::other(
                        "the Aevia worker requires local rootless Podman with cgroup v2",
                    ));
                }
                let image_status = tokio::time::timeout(
                    Duration::from_secs(10),
                    podman().args(["image", "exists", image]).status(),
                )
                .await??;
                if !image_status.success() {
                    return Err(io::Error::other(
                        "the configured Aevia runtime image is not installed",
                    ));
                }
                // Prepare storage for the sandbox's user namespace before serving
                // requests, and verify the installed CLI can start inside it.
                let name = format!("aevia-playground-{}", crate::http::random_hex(16));
                let status = tokio::time::timeout(
                    Duration::from_secs(60),
                    launch(image, &name, "exec /usr/local/bin/aevia --version")
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status(),
                )
                .await;
                let error = match status {
                    | Ok(Ok(status)) if status.success() => None,
                    | Ok(Ok(_)) => {
                        Some(io::Error::other(
                            "the configured Aevia runtime image could not execute --version in the sandbox",
                        ))
                    },
                    | Ok(Err(error)) => Some(error),
                    | Err(_) => {
                        Some(io::Error::new(
                            io::ErrorKind::TimedOut,
                            "timed out starting the configured Aevia runtime image in the sandbox",
                        ))
                    },
                };
                if let Some(error) = error {
                    remove_container(&name).await;
                    return Err(error);
                }
            },
            | WorkerBackend::LocalDev { aevia_bin } => {
                tracing::warn!(
                    aevia = %aevia_bin.display(),
                    bind = %self.bind,
                    "playground worker running in --local-dev mode (unsandboxed, loopback only)"
                );
                let status = tokio::time::timeout(
                    Duration::from_secs(10),
                    Command::new(aevia_bin)
                        .arg("--version")
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status(),
                )
                .await??;
                if !status.success() {
                    return Err(io::Error::other(
                        "the configured local-dev Aevia binary could not execute --version",
                    ));
                }
            },
        }
        Ok(())
    }
}

struct Worker {
    config: WorkerConfig,
    slots: Arc<Semaphore>,
}

/// Routes served by the worker on its private listener.
pub fn router(config: WorkerConfig) -> Router {
    Router::new()
        .route("/run", post(execute))
        .layer(DefaultBodyLimit::max(MAX_JSON))
        .with_state(Arc::new(Worker {
            config,
            slots: Arc::new(Semaphore::new(crate::playground::concurrency())),
        }))
}

#[allow(
    clippy::single_call_fn,
    reason = "one worker request owns the permit, timeout and container lifecycle"
)]
async fn execute(
    State(worker): State<Arc<Worker>>,
    headers: HeaderMap,
    Json(program): Json<Program>,
) -> ApiResult<Json<RunResult>> {
    let authorised = headers
        .get(header::AUTHORIZATION)
        .and_then(|auth| auth.to_str().ok())
        .and_then(|auth| auth.strip_prefix("Bearer "))
        .is_some_and(|auth| bool::from(auth.as_bytes().ct_eq(worker.config.token.as_bytes())));
    if !authorised {
        return Err(ApiError::new(
            StatusCode::UNAUTHORIZED,
            "E_PLAYGROUND_AUTH",
            "Worker authentication failed",
        ));
    }
    program.validate()?;
    let slot = worker
        .slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| busy())?;
    // Let cleanup finish even when the upstream HTTP request is dropped.
    let result = tokio::spawn(async move {
        let _slot = slot;
        match &worker.config.backend {
            | WorkerBackend::Podman { image } => run_podman(image, program).await,
            | WorkerBackend::LocalDev { aevia_bin } => run_local_dev(aevia_bin, program).await,
        }
    })
    .await
    .map_err(|error| {
        tracing::error!(%error, "playground task failed");
        unavailable()
    })?;
    Ok(Json(result?))
}

fn podman() -> Command {
    let mut command = Command::new("podman");
    command.arg("--remote=false").kill_on_drop(true);
    command
}

#[allow(
    clippy::single_call_fn,
    reason = "the Podman invocation is independently testable as a sandbox policy"
)]
fn launch(
    image: &str,
    name: &str,
    entry: &'static str,
) -> Command {
    let mut command = podman();
    command
        .args([
            "run",
            "--interactive",
            "--rm",
            "--name",
            name,
            "--timeout",
            CONTAINER_TIMEOUT,
            "--pull=never",
            "--network=none",
            "--ipc=private",
            "--shm-size=8m",
            "--userns=auto:size=4096",
            "--user=1000:1000",
            "--cap-drop=ALL",
            "--security-opt=no-new-privileges",
            "--read-only",
            "--read-only-tmpfs=false",
            "--tmpfs=/work:rw,nodev,nosuid,noexec,size=4m,mode=1777",
            "--workdir=/work",
            "--memory=256m",
            "--memory-swap=256m",
            "--cpus=1",
            "--pids-limit=32",
            "--ulimit=nofile=128:128",
            "--ulimit=core=0:0",
            "--log-driver=none",
            "--unsetenv-all",
            "--env=HOME=/work",
            "--entrypoint=/bin/sh",
            "--",
            image,
            "-c",
            entry,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

#[allow(
    clippy::single_call_fn,
    reason = "process supervision keeps the child and all output readers under the same deadline"
)]
async fn run_podman(
    image: &str,
    program: Program,
) -> ApiResult<RunResult> {
    let started = std::time::Instant::now();
    let mode = program.mode;
    let name = format!("aevia-playground-{}", crate::http::random_hex(16));
    let mut child = launch(image, &name, entry_for_mode(mode))
        .spawn()
        .map_err(|error| worker_error(&error))?;
    let mut input = child.stdin.take().ok_or_else(unavailable)?;
    let mut output = child.stdout.take().ok_or_else(unavailable)?;
    let mut diagnostics = child.stderr.take().ok_or_else(unavailable)?;
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let result = tokio::time::timeout(RUN_TIMEOUT, async {
        tokio::try_join!(
            async move {
                if let Err(error) = input.write_all(program.source.as_bytes()).await
                    && error.kind() != io::ErrorKind::BrokenPipe
                {
                    return Err(ProcessError::Io(error));
                }
                Ok(())
            },
            read_capped(&mut output, &mut stdout),
            read_capped(&mut diagnostics, &mut stderr),
            async { child.wait().await.map_err(ProcessError::Io) },
        )
        .map(|((), (), (), status)| status)
    })
    .await;
    if matches!(&result, Ok(Err(_)) | Err(_)) {
        drop(child);
        remove_container(&name).await;
    }
    let (status, exit_code) = match result {
        | Ok(Ok(status)) if status.success() => (RunStatus::Success, status.code()),
        | Ok(Ok(status)) if matches!(status.code(), Some(125..=127)) => {
            remove_container(&name).await;
            tracing::warn!(?status, "Podman could not start the Aevia runtime");
            return Err(unavailable());
        },
        | Ok(Ok(status)) => (RunStatus::Failed, status.code()),
        | Ok(Err(ProcessError::Limit)) => (RunStatus::OutputLimit, None),
        | Ok(Err(ProcessError::Io(error))) => return Err(worker_error(&error)),
        | Err(_) => (RunStatus::Timeout, None),
    };
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let stdout_text = String::from_utf8_lossy(&stdout).into_owned();
    let formatted = (mode == PlaygroundMode::Format && matches!(status, RunStatus::Success))
        .then(|| stdout_text.clone());
    Ok(RunResult {
        status,
        stdout: if formatted.is_some() {
            String::new()
        } else {
            stdout_text
        },
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
        exit_code,
        duration_ms,
        formatted,
    })
}

#[allow(
    clippy::single_call_fn,
    reason = "maps playground mode to fixed local-dev CLI arguments"
)]
const fn local_args_for_mode(mode: PlaygroundMode) -> &'static [&'static str] {
    match mode {
        | PlaygroundMode::Run => {
            &[
                "--max-stack",
                "16",
                "--budget",
                "100000",
                "--jobs",
                "1",
                "--color",
                "never",
                "--caps=",
                "run",
                "main.aev",
            ]
        },
        | PlaygroundMode::Check => {
            &[
                "--max-stack",
                "16",
                "--budget",
                "100000",
                "--jobs",
                "1",
                "--color",
                "never",
                "check",
                "main.aev",
            ]
        },
        | PlaygroundMode::Test => {
            &[
                "--max-stack",
                "16",
                "--budget",
                "100000",
                "--jobs",
                "1",
                "--color",
                "never",
                "--caps=",
                "test",
                "main.aev",
            ]
        },
        | PlaygroundMode::Format => &["fmt", "main.aev"],
    }
}

#[allow(
    clippy::single_call_fn,
    reason = "local-dev execution isolates temp directory lifecycle and timeout handling"
)]
async fn run_local_dev(
    aevia_bin: &Path,
    program: Program,
) -> ApiResult<RunResult> {
    let started = std::time::Instant::now();
    let mode = program.mode;
    let temp = tempfile::tempdir().map_err(|error| worker_error(&error))?;
    let source_path = temp.path().join("main.aev");
    tokio::fs::write(&source_path, program.source.as_bytes())
        .await
        .map_err(|error| worker_error(&error))?;

    let mut command = Command::new(aevia_bin);
    command
        .args(local_args_for_mode(mode))
        .current_dir(temp.path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = command.spawn().map_err(|error| worker_error(&error))?;
    let mut output = child.stdout.take().ok_or_else(unavailable)?;
    let mut diagnostics = child.stderr.take().ok_or_else(unavailable)?;
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let result = tokio::time::timeout(RUN_TIMEOUT, async {
        tokio::try_join!(
            read_capped(&mut output, &mut stdout),
            read_capped(&mut diagnostics, &mut stderr),
            async { child.wait().await.map_err(ProcessError::Io) },
        )
        .map(|((), (), status)| status)
    })
    .await;
    if matches!(&result, Ok(Err(_)) | Err(_)) {
        let _ = child.kill().await;
    }
    let (status, exit_code) = match result {
        | Ok(Ok(status)) if status.success() => (RunStatus::Success, status.code()),
        | Ok(Ok(status)) => (RunStatus::Failed, status.code()),
        | Ok(Err(ProcessError::Limit)) => (RunStatus::OutputLimit, None),
        | Ok(Err(ProcessError::Io(error))) => return Err(worker_error(&error)),
        | Err(_) => (RunStatus::Timeout, None),
    };
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let formatted = if mode == PlaygroundMode::Format && matches!(status, RunStatus::Success) {
        Some(
            tokio::fs::read_to_string(&source_path)
                .await
                .map_err(|error| worker_error(&error))?,
        )
    } else {
        None
    };
    Ok(RunResult {
        status,
        stdout: if formatted.is_some() {
            String::new()
        } else {
            String::from_utf8_lossy(&stdout).into_owned()
        },
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
        exit_code,
        duration_ms,
        formatted,
    })
}

fn worker_error(error: &io::Error) -> ApiError {
    tracing::warn!(%error, "could not execute the Aevia runtime");
    unavailable()
}

async fn remove_container(name: &str) {
    let result = tokio::time::timeout(
        CLEANUP_TIMEOUT,
        podman()
            .args(["rm", "--ignore", "--force", "--time", "0", name])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status(),
    )
    .await;
    if !matches!(result, Ok(Ok(status)) if status.success()) {
        tracing::warn!(
            container = name,
            "could not remove the playground container"
        );
    }
}

enum ProcessError {
    Io(io::Error),
    Limit,
}

async fn read_capped(
    pipe: &mut (impl AsyncRead + Unpin),
    output: &mut Vec<u8>,
) -> Result<(), ProcessError> {
    let mut buffer = [0; 4096];
    loop {
        let count = pipe.read(&mut buffer).await.map_err(ProcessError::Io)?;
        if count == 0 {
            return Ok(());
        }
        let remaining = MAX_OUTPUT.saturating_sub(output.len());
        let chunk = buffer.get(..count.min(remaining)).ok_or_else(|| {
            ProcessError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid pipe read length",
            ))
        })?;
        output.extend_from_slice(chunk);
        if count > remaining {
            return Err(ProcessError::Limit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn output_limit_does_not_require_waiting_for_eof() {
        let data = vec![b'x'; MAX_OUTPUT + 1];
        let mut output = Vec::new();
        assert!(matches!(
            read_capped(&mut data.as_slice(), &mut output).await,
            Err(ProcessError::Limit)
        ));
        assert_eq!(output.len(), MAX_OUTPUT);
    }
}
