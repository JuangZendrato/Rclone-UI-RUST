//! Transparent, orphan-safe rclone subprocess runner with real-time stderr/stdout streaming.

use crate::rclone::command::{find_rclone_binary, TransferRequest};
use crate::rclone::log_parser::{parse_rclone_line, ParsedLine};
use iced::futures::SinkExt;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::watch;

/// Events emitted by a running rclone subprocess to the UI.
#[derive(Debug, Clone)]
pub enum RunnerEvent {
    Started {
        pid: u32,
        command_preview: String,
        dry_run: bool,
    },
    Line(ParsedLine),
    Finished {
        exit_code: Option<i32>,
        cancelled: bool,
    },
    FailedToStart(String),
}

/// Runs an rclone transfer request as a tracked subprocess, streaming all output to `sender`.
pub async fn run_transfer(
    request: TransferRequest,
    mut cancel_rx: watch::Receiver<bool>,
    mut sender: iced::futures::channel::mpsc::Sender<RunnerEvent>,
) {
    if let Err(err) = request.validate() {
        let _ = sender.send(RunnerEvent::FailedToStart(err.to_string())).await;
        return;
    }

    let bin = match find_rclone_binary() {
        Ok(b) => b,
        Err(err) => {
            let _ = sender.send(RunnerEvent::FailedToStart(err.to_string())).await;
            return;
        }
    };

    let args = request.build_args();
    let preview = request.preview_string();

    let mut cmd = Command::new(bin);
    cmd.args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    // Ensure kernel sends SIGTERM to rclone if the parent UI process dies unexpectedly.
    #[cfg(target_os = "linux")]
    {
        let parent_pid = unsafe { libc::getpid() };
        unsafe {
            cmd.pre_exec(move || {
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                if libc::getppid() != parent_pid {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::BrokenPipe,
                        "Parent UI process exited before exec",
                    ));
                }
                Ok(())
            });
        }
    }

    if *cancel_rx.borrow() {
        let _ = sender
            .send(RunnerEvent::Finished {
                exit_code: None,
                cancelled: true,
            })
            .await;
        return;
    }

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(err) => {
            let _ = sender
                .send(RunnerEvent::FailedToStart(format!(
                    "Gagal menjalankan rclone: {err}"
                )))
                .await;
            return;
        }
    };

    let pid = child.id().unwrap_or(0);
    let _ = sender
        .send(RunnerEvent::Started {
            pid,
            command_preview: preview,
            dry_run: request.dry_run,
        })
        .await;

    let (line_tx, mut line_rx) = tokio::sync::mpsc::channel::<ParsedLine>(512);

    if let Some(stderr) = child.stderr.take() {
        let tx = line_tx.clone();
        tokio::spawn(drain_stream_lines(stderr, tx));
    }

    if let Some(stdout) = child.stdout.take() {
        let tx = line_tx.clone();
        tokio::spawn(drain_stream_lines(stdout, tx));
    }
    drop(line_tx);

    let mut sender_lines = sender.clone();
    let forwarder = tokio::spawn(async move {
        while let Some(parsed) = line_rx.recv().await {
            if sender_lines.send(RunnerEvent::Line(parsed)).await.is_err() {
                break;
            }
        }
    });

    let mut cancelled = false;
    let status = tokio::select! {
        res = child.wait() => res.ok(),
        _ = async {
            while !*cancel_rx.borrow() {
                if cancel_rx.changed().await.is_err() {
                    std::future::pending::<()>().await;
                }
            }
        } => {
            cancelled = true;
            if pid > 0 {
                #[cfg(target_os = "linux")]
                unsafe {
                    libc::kill(pid as libc::pid_t, libc::SIGTERM);
                }
            }
            match tokio::time::timeout(Duration::from_secs(3), child.wait()).await {
                Ok(res) => res.ok(),
                Err(_) => {
                    let _ = child.kill().await;
                    child.wait().await.ok()
                }
            }
        }
    };

    let _ = forwarder.await;
    let exit_code = status.and_then(|s| s.code());
    let _ = sender
        .send(RunnerEvent::Finished {
            exit_code,
            cancelled,
        })
        .await;
}

async fn drain_stream_lines<R>(reader: R, tx: tokio::sync::mpsc::Sender<ParsedLine>)
where
    R: tokio::io::AsyncRead + Unpin,
{
    let mut buf_reader = BufReader::new(reader);
    let mut raw = Vec::new();
    while let Ok(n) = buf_reader.read_until(b'\n', &mut raw).await {
        if n == 0 {
            break;
        }
        while matches!(raw.last(), Some(b'\n' | b'\r')) {
            raw.pop();
        }
        let line = String::from_utf8_lossy(&raw);
        if tx.send(parse_rclone_line(&line)).await.is_err() {
            break;
        }
        raw.clear();
    }
}
