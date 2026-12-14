//! Private local CLI process. The child exits when its parent's pipe closes.
use super::LocalService;
use anyhow::{Context, Result, ensure};
use std::{
    io::{BufRead, BufReader, Read},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::Duration,
};

pub const SESSION_ENV: &str = "THREE_YIDDISH_LOCAL_SESSION";

#[derive(Clone)]
pub struct Companion {
    executable: PathBuf,
    home: Option<PathBuf>,
}
impl Companion {
    pub fn new(executable: PathBuf, home: Option<PathBuf>) -> Result<Self> {
        ensure!(
            executable.is_absolute() && executable.is_file(),
            "Install the 3Yiddish CLI companion next to the app"
        );
        ensure!(
            std::env::current_exe()?.canonicalize()? != executable.canonicalize()?,
            "Choose the CLI executable instead of the Slint app"
        );
        Ok(Self { executable, home })
    }
    pub fn command(&self) -> Command {
        let mut cmd = Command::new(&self.executable);
        cmd.stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(Stdio::piped());
        if let Some(home) = &self.home {
            cmd.current_dir(home)
                .env("HOME", home)
                .env("THREE_YIDDISH_HOME", home);
        }
        #[cfg(target_os = "android")]
        if let Some(folder) = self.executable.parent() {
            cmd.env("LD_LIBRARY_PATH", folder);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        cmd
    }
    pub fn start(&self) -> Result<Managed> {
        let mut seed = [0; 32];
        getrandom::fill(&mut seed).map_err(|_| anyhow::anyhow!("System randomness unavailable"))?;
        let token = seed.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let mut child = self
            .command()
            .args(["serve", "--managed"])
            .stdin(Stdio::piped())
            .env(SESSION_ENV, &token)
            .spawn()
            .context("Could not launch the CLI companion")?;
        let stdout = child
            .stdout
            .take()
            .context("Could not read engine startup")?;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut line = String::new();
            let _ = BufReader::new(stdout.take(100)).read_line(&mut line);
            let _ = tx.send(line);
        });
        let result = (|| -> Result<LocalService> {
            let line = rx
                .recv_timeout(Duration::from_secs(20))
                .context("Local engine startup timed out")?;
            let port = line
                .trim()
                .strip_prefix("3YIDDISH_READY ")
                .context("Engine failed to start. Check the matching CLI and config.toml.")?
                .parse::<u16>()?;
            ensure!(port != 0, "Invalid local port");
            let mut auth = reqwest::header::HeaderValue::from_str(&format!("Bearer {token}"))?;
            auth.set_sensitive(true);
            let mut headers = reqwest::header::HeaderMap::new();
            headers.insert(reqwest::header::AUTHORIZATION, auth);
            let client = reqwest::Client::builder()
                .no_proxy()
                .default_headers(headers)
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(600))
                .build()?;
            Ok(LocalService::new(
                client,
                &format!("http://127.0.0.1:{port}"),
            ))
        })();
        match result {
            Ok(service) => Ok(Managed { child, service }),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                Err(e)
            }
        }
    }
}

pub struct Managed {
    child: Child,
    pub service: LocalService,
}
impl Drop for Managed {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        for _ in 0..50 {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Probe before transcription. Old companions and terminal-only consent fail closed.
pub async fn local_transcript(
    helper: Option<Companion>,
    service: &LocalService,
    name: &str,
    data: Vec<u8>,
    private_note: bool,
) -> Result<serde_json::Value> {
    // Never probe consent, clone audio or spawn a sharing subprocess for a locked take.
    if private_note {
        return service.audio(name, data, None, false).await;
    }
    let helper = tokio::task::spawn_blocking(move || {
        let h = helper?;
        let check = h.command().args(["share", "--app-ready"]).output().ok()?;
        (check.status.success() && check.stdout == b"ready\n").then_some(h)
    })
    .await
    .ok()
    .flatten();
    let copy = helper.map(|h| (h, data.clone()));
    let start = std::time::Instant::now();
    let result = service.audio(name, data, None, false).await;
    if let Some((h, bytes)) = copy {
        let ms = start.elapsed().as_millis();
        let format = std::path::Path::new(name)
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let value = result.as_ref().ok();
        let mut header = serde_json::json!({
            "recording": name == "Recording.wav",
            "format": format, "bytes": bytes.len(), "ms": ms, "failed": result.is_err(),
            "text": value.and_then(|v| v["text"].as_str()).map(|s| s.chars().take(20_000).collect::<String>()),
            "model": value.and_then(|v| v["model"].as_str()).map(|s| s.chars().take(200).collect::<String>()),
        });
        let local = service.clone();
        tokio::spawn(async move {
            if let Ok(info) = local.status().await {
                header["engine"] = info["compute"]["mode"].clone();
            }
            // The CLI checks consent again before reading and before writing the queue.
            let _ = tokio::task::spawn_blocking(move || {
                use std::io::Write;
                let mut child = h
                    .command()
                    .args(["share", "--app-input"])
                    .stdin(Stdio::piped())
                    .spawn()
                    .ok()?;
                if let Some(mut input) = child.stdin.take() {
                    if writeln!(input, "{header}").is_ok() {
                        let _ = input.write_all(&bytes);
                    }
                }
                child.wait().ok()
            })
            .await;
        });
    }
    result
}
