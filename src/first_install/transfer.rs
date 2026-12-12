//! Sample only the current operation's private, bounded curl records.
//! Paths, response headers and installer output never become progress fields.
use super::*;
use crate::{PayloadTransfer, TransferState};
use std::{
    fs,
    io::Read,
    os::unix::{ffi::OsStrExt, fs::OpenOptionsExt},
    panic::{AssertUnwindSafe, catch_unwind, resume_unwind},
};
use tokio::time::Instant;

pub(super) struct Observer {
    root: tempfile::TempDir,
    host: HostEnv,
    id: u32,
    last: Option<PayloadTransfer>,
}

mod budget;
use budget::Budget;

fn download_timeout(attempt: Option<u32>) -> Error {
    match attempt {
        Some(id) => Error::TimedOut.with_install_diagnostic(InstallDiagnostic {
            step: InstallStep::DownloadPayload,
            tool: Some(InstallTool::Curl),
            transfer_id: Some(id),
            exit_code: None,
            installer_exit_code: None,
        }),
        None => Error::TimedOut.install_step(InstallStep::RunInstaller),
    }
}

impl Observer {
    pub(super) fn prepare(host: &HostEnv) -> Option<Self> {
        let root = tempfile::Builder::new()
            .permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700))
            .tempdir()
            .ok()?;
        root.path().to_str()?;
        let host = crate::cli::with_search_dirs(host.clone(), &[root.path().into()]).ok()?;
        let curl = root.path().join("curl");
        fs::write(&curl, include_bytes!("curl-observer.sh")).ok()?;
        fs::set_permissions(curl, std::os::unix::fs::PermissionsExt::from_mode(0o700)).ok()?;
        Some(Self {
            root,
            host,
            id: 1,
            last: None,
        })
    }

    pub(super) async fn run(
        mut self,
        installer: Installation,
        shutdown: &Arc<Shutdown>,
        mut stopping: watch::Receiver<bool>,
        deadline: Instant,
        progress: &mut impl FnMut(ProgressEvent<CliInstallPhase>),
    ) -> Result<(), Error> {
        let (stop, receiver) = watch::channel(*stopping.borrow());
        let host = self.host.clone();
        let now = Instant::now();
        if deadline <= now && !*stopping.borrow() {
            return Err(Error::TimedOut.install_step(InstallStep::RunInstaller));
        }
        let (stall, pause) = crate::options::download_policy();
        let mut budget = Budget::new(now, deadline, stall, pause);
        let work = command(
            InstallStep::RunInstaller,
            &host,
            installer,
            shutdown,
            receiver,
            budget.fixed_timeout(),
        );
        tokio::pin!(work);
        loop {
            tokio::select! {
                biased;
                _ = crate::operation::cancelled(&mut stopping) => {
                    stop.send_replace(true);
                    return work.await.map(|_| ());
                }
                result = &mut work => {
                    if !matches!(result, Err(Error::Shutdown(_))) {
                        self.sample(progress, true);
                    }
                    return result.map(|_| ()).map_err(|e|self.attribute(e));
                }
                _ = tokio::time::sleep_until(budget.next_sample()) => {
                    // Never drop a running command (including on callback unwind).
                    if let Err(panic) = catch_unwind(AssertUnwindSafe(||self.sample(progress,false))) {
                        stop.send_replace(true);
                        let result = work.await;
                        if matches!(result, Err(Error::Shutdown(crate::shutdown::ShutdownError::Unconfirmed))) {
                            return result.map(|_| ());
                        }
                        resume_unwind(panic);
                    }
                    if budget.expired(Instant::now(), self.last) {
                        stop.send_replace(true);
                        return match work.await {
                            Err(Error::Shutdown(crate::shutdown::ShutdownError::Stopping))
                                if !*stopping.borrow() => Err(download_timeout(budget.stalled_id())),
                            result => result.map(|_| ()),
                        };
                    }
                }
            }
        }
    }

    // The last completed transfer is relevant only if no subsequent attempt
    // started and the reviewed script exited exactly as that failure dictates.
    fn terminal_failure(&self, outer: i32) -> Option<InstallDiagnostic> {
        if self.id <= 1 || self.root.path().join(self.id.to_string()).exists() {
            return None;
        }
        let id = self.id - 1;
        let dir = self.root.path().join(id.to_string());
        if !fs::symlink_metadata(&dir).ok()?.is_dir() {
            return None;
        }
        let exit_code = number(&dir.join("status"))?;
        if !(1..126).contains(&exit_code)
            || number(&dir.join("expected-exit"))? != u64::try_from(outer).ok()?
        {
            return None;
        }
        Some(InstallDiagnostic {
            step: InstallStep::DownloadPayload,
            tool: Some(InstallTool::Curl),
            transfer_id: Some(id),
            exit_code: Some(exit_code as i32),
            installer_exit_code: Some(outer),
        })
    }

    fn attribute(&self, mut error: Error) -> Error {
        if let Error::InstallContext { diagnostic, .. } = &mut error
            && let Some(code) = diagnostic.exit_code
            && let Some(payload) = self.terminal_failure(code)
        {
            *diagnostic = payload;
        }
        error
    }

    fn sample(
        &mut self,
        progress: &mut impl FnMut(ProgressEvent<CliInstallPhase>),
        finished: bool,
    ) {
        let prior = self.last.take();
        while self.id <= 16 {
            let dir = self.root.path().join(self.id.to_string());
            if !fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
                break;
            }
            let status = number(&dir.join("status"));
            let state = match status {
                Some(0) => TransferState::Completed,
                Some(_) => TransferState::Failed,
                None if finished => break,
                None => TransferState::Active,
            };
            let bytes = if status.is_some() {
                number(&dir.join("size"))
            } else {
                output_size(&dir)
            };
            if let Some(received_bytes) = bytes {
                let total_bytes = read(&dir.join("headers"), 65536)
                    .and_then(|data| content_length(&data))
                    .filter(|&n| {
                        n >= received_bytes
                            && (state != TransferState::Completed || n == received_bytes)
                    });
                let transfer = PayloadTransfer {
                    id: self.id,
                    // Shell signal statuses are not downloader exit codes.
                    exit_code: status.filter(|code| *code < 126).map(|code| code as i32),
                    state,
                    received_bytes,
                    total_bytes,
                };
                self.last = Some(transfer);
                if prior != Some(transfer) {
                    progress(ProgressEvent {
                        transfer: Some(transfer),
                        ..event(InstallStep::DownloadPayload)
                    });
                }
            }
            if status.is_none() {
                break;
            }
            self.id += 1;
            self.last = None;
        }
    }
}

fn read(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut data = Vec::new();
    file.take(limit + 1).read_to_end(&mut data).ok()?;
    (data.len() as u64 <= limit).then_some(data)
}

fn number(path: &Path) -> Option<u64> {
    let bytes = read(path, 20)?;
    std::str::from_utf8(&bytes).ok()?.parse().ok()
}

fn output_size(dir: &Path) -> Option<u64> {
    let name = read(&dir.join("path"), 4096)?;
    let path = Path::new(std::ffi::OsStr::from_bytes(&name));
    if !path.is_absolute() {
        return None;
    }
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => Some(meta.len()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(0),
        _ => None,
    }
}

fn content_length(data: &[u8]) -> Option<u64> {
    let headers = std::str::from_utf8(data).ok()?.strip_suffix("\r\n\r\n")?;
    let mut lines = headers.rsplit("\r\n\r\n").next()?.split("\r\n");
    let mut status = lines.next()?.split_ascii_whitespace();
    if !status.next()?.starts_with("HTTP/") || status.next()? != "200" {
        return None;
    }
    let mut length = None;
    for line in lines {
        let (key, value) = line.split_once(':')?;
        if key.trim() != key || key.eq_ignore_ascii_case("transfer-encoding") {
            return None;
        }
        if key.eq_ignore_ascii_case("content-length") {
            let value = value.trim();
            if length.is_some() || !value.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            length = Some(value.parse().ok()?);
        }
    }
    length.filter(|&n| n > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_complete_final_identity_length_is_usable() {
        assert_eq!(content_length(b"HTTP/1.1 302 Found\r\nContent-Length: 4\r\n\r\nHTTP/2 200\r\ncontent-length: 38\r\n\r\n"),Some(38));
        for input in [
            "HTTP/2 200\r\nContent-Length: 12",
            "HTTP/2 302\r\nContent-Length: 12\r\n\r\n",
            "HTTP/2 200\r\nContent-Length: 12\r\nContent-Length: 11\r\n\r\n",
            "HTTP/2 200\r\nContent-Length: 12\r\nTransfer-Encoding: chunked\r\n\r\n",
        ] {
            assert_eq!(content_length(input.as_bytes()), None);
        }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn cancellation_after_first_sample_reaps_the_installer() {
        let (_home, host) = super::super::tests::host();
        let observer = Observer::prepare(&host).unwrap();
        let root = observer.root.path().to_owned();
        let installer = commands::local(
            Path::new("/bin/sh"),
            &[
                "-c",
                r#"
            dir="${PATH#*:}"
            dir="${dir%%:*}/1"
            mkdir "$dir"
            printf %s "$HOME/file" > "$dir/path"
            printf data > "$HOME/file"
            sleep 30
        "#,
            ],
        );
        let (stop, stopping) = watch::channel(false);
        let shutdown = Arc::default();
        let mut active = false;
        let result = observer
            .run(
                installer,
                &shutdown,
                stopping,
                Instant::now() + Duration::from_secs(5),
                &mut |event| {
                    if event.transfer.unwrap().received_bytes == 4 {
                        active = true;
                        stop.send_replace(true);
                    }
                },
            )
            .await;
        assert!(active);
        assert!(matches!(
            result,
            Err(Error::Shutdown(crate::shutdown::ShutdownError::Stopping))
        ));
        assert!(!root.exists());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn only_a_matching_terminal_failure_explains_the_script_exit() {
        for (url, outer, payload) in [
            (
                "https://downloads.claude.ai/claude-code-releases/1/darwin-arm64/claude.zst",
                1,
                false,
            ),
            (
                "https://downloads.claude.ai/claude-code-releases/1/darwin-arm64/claude",
                1,
                true,
            ),
            (
                "https://downloads.claude.ai/claude-code-releases/1/darwin-arm64/claude",
                2,
                false,
            ),
            (
                "https://releases.openai.com/codex/releases/1/codex-package-aarch64-apple-darwin.tar.gz",
                60,
                false,
            ),
            (
                "https://github.com/openai/codex/releases/download/rust-v1/codex-package-x86_64-apple-darwin.tar.gz",
                60,
                true,
            ),
        ] {
            let (_home, host) = super::super::tests::host();
            let observer = Observer::prepare(&host).unwrap();
            // Replace every network invocation in the private test copy only.
            let adapter = observer.root.path().join("curl");
            let script = include_str!("curl-observer.sh").replace(
                "/usr/bin/curl",
                r#"/bin/sh -c 'printf 0; echo private-marker >&2; exit 60' fixture"#,
            );
            fs::write(&adapter, script).unwrap();
            let installer = commands::local(
                Path::new("/bin/sh"),
                &[
                    "-c",
                    r#""$1" -fsSL -o "$HOME/package" "$2"; exit "$3""#,
                    "fixture",
                    adapter.to_str().unwrap(),
                    url,
                    &outer.to_string(),
                ],
            );
            let (_stop, stopping) = watch::channel(false);
            let mut events = vec![];
            let error = observer
                .run(
                    installer,
                    &Arc::default(),
                    stopping,
                    Instant::now() + Duration::from_secs(5),
                    &mut |event| events.push(event),
                )
                .await
                .unwrap_err();
            assert!(
                events
                    .iter()
                    .all(|event| event.step == Some(InstallStep::DownloadPayload)
                        && event.phase == CliInstallPhase::Installing)
            );
            let event = events.last().unwrap().transfer.unwrap();
            assert_eq!(event.exit_code, Some(60));
            let response =
                serde_json::to_value(error.at_stage(crate::Stage::Install).response()).unwrap();
            assert_eq!(response["error"], "installer_failed");
            let facts = &response["install_diagnostic"];
            if payload {
                assert_eq!(
                    facts,
                    &serde_json::json!({"tool":"curl","step":"download_payload","exit_code":60,"installer_exit_code":outer,"transfer_id":1})
                );
            } else {
                assert_eq!(
                    facts,
                    &serde_json::json!({"tool":"sh","step":"run_installer","exit_code":outer})
                );
            }
            let json = serde_json::to_string(&(response, events)).unwrap();
            assert!(!json.contains("private-marker") && !json.contains(url));
        }
    }

    #[test]
    fn attempts_never_share_lengths_or_stale_files() {
        let (_home, host) = super::super::tests::host();
        let mut observer = Observer::prepare(&host).unwrap();
        let dir = observer.root.path().join("1");
        fs::create_dir(&dir).unwrap();
        let file = dir.join("artifact");
        fs::write(dir.join("path"), file.as_os_str().as_bytes()).unwrap();
        fs::write(
            dir.join("headers"),
            b"HTTP/2 200\r\nContent-Length: 9\r\n\r\n",
        )
        .unwrap();
        fs::write(&file, b"abc").unwrap();
        let mut observed = Vec::new();
        let mut push =
            |event: ProgressEvent<CliInstallPhase>| observed.push(event.transfer.unwrap());
        observer.sample(&mut push, false);
        observer.sample(&mut push, false);
        fs::write(dir.join("size"), "3").unwrap();
        fs::write(dir.join("status"), "18").unwrap();
        fs::write(dir.join("expected-exit"), "1").unwrap();
        let retry = observer.root.path().join("2");
        fs::create_dir(&retry).unwrap();
        fs::write(retry.join("size"), "15").unwrap();
        fs::write(retry.join("status"), "0").unwrap();
        observer.sample(&mut push, true);
        assert_eq!(observed.len(), 3);
        assert_eq!(observed[0].total_bytes, Some(9));
        assert_eq!(observed[1].state, TransferState::Failed);
        assert_eq!(observed[1].exit_code, Some(18));
        assert_eq!(observer.terminal_failure(1), None);
        let failure = observer.root.path().join("3");
        fs::create_dir(&failure).unwrap();
        fs::write(failure.join("status"), "22").unwrap();
        fs::write(failure.join("expected-exit"), "1").unwrap();
        observer.sample(&mut |_| {}, true);
        let diagnostic = observer.terminal_failure(1).unwrap();
        assert_eq!(diagnostic.transfer_id, Some(3));
        assert_eq!(diagnostic.exit_code, Some(22));
        assert_eq!(
            observed[2],
            PayloadTransfer {
                id: 2,
                exit_code: Some(0),
                state: TransferState::Completed,
                received_bytes: 15,
                total_bytes: None
            }
        );
    }
}

#[cfg(test)]
mod network_tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        thread,
    };

    fn serve(listener: TcpListener, stall: bool) {
        listener.set_nonblocking(true).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut connection = loop {
            if let Ok((stream, _)) = listener.accept() {
                break stream;
            }
            assert!(Instant::now() < deadline, "curl did not connect");
            thread::sleep(Duration::from_millis(5));
        };
        connection.set_nonblocking(false).unwrap();
        connection
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        for line in BufReader::new(&connection).lines() {
            if line.unwrap().is_empty() {
                break;
            }
        }
        connection
            .write_all(b"HTTP/1.0 200 OK\r\nConnection: close\r\n\r\n")
            .unwrap();
        for _ in 0..15 {
            if connection.write_all(&[0; 8192]).is_err() {
                break;
            }
            if stall {
                // A stalled transfer can end only when the installer is stopped.
                assert_eq!(connection.read(&mut [0]).unwrap(), 0);
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
    }

    #[test]
    fn slow_loopback_transfers_obey_stall_explicit_phase_and_total_limits() {
        let runtime = crate::runtime::blocking().unwrap();
        for (stall, pause, total, success) in [
            (false, true, None, true),
            (true, true, None, false),
            (false, false, None, false),
            (false, true, Some(Duration::from_millis(750)), false),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/claude", listener.local_addr().unwrap());
            let server = thread::spawn(move || serve(listener, stall));
            let (_home, mut host) = super::super::tests::host();
            host.vars.insert("NO_PROXY".into(), "*".into());
            let observer = Observer::prepare(&host).unwrap();
            let command = commands::local(
                &observer.root.path().join("curl"),
                &[
                    "-fsSL",
                    "-o",
                    host.home.join("package").to_str().unwrap(),
                    &url,
                ],
            );
            let shutdown = Arc::default();
            let (_stop, stopping) = watch::channel(false);
            let mut active = 0;
            let timeouts = crate::Timeouts {
                total,
                install: Duration::from_millis(750),
                download_stall: Some(Duration::from_millis(600)),
                pause_install_during_download: pause,
                ..Default::default()
            };
            let result = crate::options::scope(&timeouts, || {
                runtime.block_on(observer.run(
                    command,
                    &shutdown,
                    stopping,
                    Instant::now() + timeouts.install,
                    &mut |event| {
                        let transfer = event.transfer.unwrap();
                        assert_eq!(transfer.total_bytes, None);
                        if transfer.state == TransferState::Active && transfer.received_bytes > 0 {
                            active += 1;
                        }
                    },
                ))
            });
            server.join().unwrap();
            assert!(active > 0);
            if success {
                result.unwrap();
                assert!(active > 1);
            } else {
                let error = result.unwrap_err();
                assert!(matches!(error.root(), Error::TimedOut));
                let diagnostic = error.install_diagnostic().unwrap();
                assert_eq!(diagnostic.exit_code, None);
                assert_eq!(diagnostic.transfer_id, stall.then_some(1));
            }
        }
    }
}
