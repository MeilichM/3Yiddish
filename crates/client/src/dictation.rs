//! Desktop dictation uses the same helper and key names as the terminal.
pub const KEYS: &[&str] = &[
    "F9",
    "F1",
    "F2",
    "F3",
    "F4",
    "F5",
    "F6",
    "F7",
    "F8",
    "F10",
    "F11",
    "F12",
    "CapsLock",
    "ScrollLock",
    "Pause",
    "RightAlt",
    "RightCtrl",
    "Insert",
];

#[cfg(not(target_os = "android"))]
mod desktop {
    use crate::companion::Companion;
    use anyhow::{Context, Result, ensure};
    use std::{
        io::{BufRead, BufReader},
        process::{Child, Stdio},
        sync::mpsc,
        time::{Duration, Instant},
    };

    pub struct Helper {
        child: Child,
        events: mpsc::Receiver<String>,
        started: Instant,
        ready: bool,
    }

    impl Helper {
        pub fn start(cli: &Companion, key: &str) -> Result<Self> {
            ensure!(super::KEYS.contains(&key), "Choose a dictation key");
            let mut child = cli
                .command()
                .args(["dictate", "--managed", "--key", key])
                .stdin(Stdio::piped())
                .spawn()
                .context("Could not start desktop dictation")?;
            let output = child
                .stdout
                .take()
                .context("Missing dictation status pipe")?;
            let (tx, events) = mpsc::channel();
            std::thread::spawn(move || {
                for line in BufReader::new(output).lines().map_while(Result::ok) {
                    if line.starts_with("DICTATE ") && tx.send(line).is_err() {
                        break;
                    }
                }
            });
            Ok(Self {
                child,
                events,
                started: Instant::now(),
                ready: false,
            })
        }
        pub fn poll(&mut self) -> Result<Option<&'static str>> {
            ensure!(
                self.child.try_wait()?.is_none(),
                "Dictation stopped. Check for another helper or missing system permissions."
            );
            let mut status = None;
            for event in self.events.try_iter() {
                status = Some(match event.as_str() {
                    "DICTATE ready" => {
                        self.ready = true;
                        "Ready"
                    }
                    "DICTATE recording" => "Recording",
                    "DICTATE processing" => "Transcribing",
                    "DICTATE mic" => "Check microphone",
                    "DICTATE failed" => "Check local model",
                    "DICTATE typing" => "Cannot insert text",
                    _ => continue,
                });
            }
            ensure!(
                self.ready || self.started.elapsed() < Duration::from_secs(10),
                "Dictation did not start"
            );
            Ok(status)
        }
    }
    impl Drop for Helper {
        fn drop(&mut self) {
            drop(self.child.stdin.take());
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
#[cfg(not(target_os = "android"))]
pub use desktop::Helper;
