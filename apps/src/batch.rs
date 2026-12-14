//! Batch input remains on disk until the user confirms the service and file list.
use super::{AppWindow, State, Update, client, hosted, panel};
use anyhow::{Context, Result, ensure};
use std::{collections::VecDeque, io::Read};

#[cfg(target_os = "android")]
type Source = String;
#[cfg(not(target_os = "android"))]
type Source = std::path::PathBuf;
#[derive(Default)]
pub(super) struct Batch {
    pending: VecDeque<(String, Source)>,
    total: usize,
    active: bool,
    stopped: bool,
    pub(super) private_note: bool,
}

impl State {
    pub(super) fn select_batch(&mut self, u: &AppWindow) -> Result<()> {
        ensure!(
            self.current().file.is_none(),
            "Remove or send the current recording first"
        );
        ensure!(
            u.get_mode() != "Chat",
            "Switch to Transcribe or Speech to English first"
        );
        if u.get_service() == "Local" {
            ensure!(
                u.get_mode() != "Speech to English",
                "Speech to English requires Hosted"
            )
        }
        #[cfg(target_os = "android")]
        super::android::call(16, "")?;
        #[cfg(not(target_os = "android"))]
        if let Some(paths) = rfd::FileDialog::new()
            .add_filter("Audio", super::AUDIO_EXTENSIONS)
            .pick_files()
        {
            let files = paths
                .into_iter()
                .map(|path| {
                    let name = path
                        .file_name()
                        .context("Invalid file")?
                        .to_string_lossy()
                        .into_owned();
                    Ok((name, path))
                })
                .collect::<Result<_>>()?;
            self.review_batch(u, files)?;
        }
        Ok(())
    }
    pub(super) fn review_batch(
        &mut self,
        u: &AppWindow,
        files: Vec<(String, Source)>,
    ) -> Result<()> {
        ensure!(!files.is_empty(), "Select audio files");
        let names = files
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let pending = VecDeque::from(files);
        let total = pending.len();
        let service = if u.get_service() == "Hosted" {
            "Hosted · Each file uses credits"
        } else {
            "Local · No hosted credits"
        };
        let mode = if u.get_mode() == "Speech to English" {
            "Speech to English"
        } else {
            "Transcribe"
        };
        panel(
            u,
            "Review batch",
            &format!("{mode} · {total} selected\n{service}"),
            "",
            &["Start batch", "Start private batch", "Close"],
        );
        u.set_results(names.into());
        self.batch = Batch {
            pending,
            total,
            active: false,
            stopped: false,
            private_note: false,
        };
        Ok(())
    }
    pub(super) fn next_file(&mut self, u: &AppWindow) -> Result<()> {
        // Keep the current item until its transcript has reached the session.
        if self.batch.active {
            self.batch.pending.pop_front();
        }
        let done = self.batch.total - self.batch.pending.len();
        if self.batch.stopped || self.batch.pending.is_empty() {
            let total = self.batch.total;
            let stopped = self.batch.stopped && done < total;
            self.batch = Batch::default();
            super::close(u);
            u.info(
                if stopped {
                    format!("Batch stopped · {done} of {total} complete")
                } else {
                    format!("Batch complete · {total} of {total}")
                }
                .into(),
            );
            return Ok(());
        };
        let (name, source) = self.batch.pending[0].clone();
        let service = if u.get_service() == "Hosted" {
            self.balance.invalidate();
            Some(hosted()?)
        } else {
            None
        };
        let english = u.get_mode() == "Speech to English";
        #[cfg(target_os = "android")]
        let provider = super::android::DocumentProvider::new()?;
        let n = done + 1;
        panel(
            u,
            "Transcribing",
            &format!("{n} of {} · {name}", self.batch.total),
            "",
            &["Stop after this file"],
        );
        let local = self.local.clone();
        let helper = super::engine::companion().ok();
        let private_note = self.batch.private_note;
        self.batch.active = true;
        self.response_job(u, "Transcribing", async move {
            #[cfg(target_os = "android")]
            let confirmed_name = name.clone();
            let read = tokio::task::spawn_blocking(move || -> Result<Vec<u8>> {
                #[cfg(target_os = "android")]
                let file = {
                    let (current, file) = provider.open(&source)?;
                    ensure!(
                        current == confirmed_name,
                        "The filename changed. Select it again."
                    );
                    file
                };
                #[cfg(not(target_os = "android"))]
                let file = std::fs::File::open(source).context("Cannot open this recording.")?;
                let mut data = Vec::new();
                file.take(client::LIMIT + 1)
                    .read_to_end(&mut data)
                    .context("Cannot read this recording.")?;
                ensure!(!data.is_empty(), "This recording is empty.");
                ensure!(
                    data.len() as u64 <= client::LIMIT,
                    "Choose audio up to 25 MiB per file."
                );
                Ok(data)
            })
            .await?;
            let data = match read {
                Ok(bytes) => bytes,
                Err(error) => return Ok(Update::BatchReadFailed(error)),
            };
            let value = if let Some(h) = service {
                h.transcribe(&name, data.clone(), english, private_note)
                    .await?
            } else {
                client::companion::local_transcript(
                    helper,
                    &local,
                    &name,
                    data.clone(),
                    private_note,
                )
                .await?
            };
            Ok(Update::Transcript(name, value, Some(data)))
        });
        Ok(())
    }
    pub(super) fn stop_batch(&mut self, u: &AppWindow) -> bool {
        if !self.batch.active {
            return false;
        }
        self.batch.stopped = true;
        panel(
            u,
            "Stopping",
            "The current request will finish. No more files will be sent.",
            "",
            &[],
        );
        true
    }
    pub(super) fn batch_failed(&mut self, u: &AppWindow) {
        if let Some(mut detail) = self.failed_file() {
            if u.get_service() == "Hosted" {
                detail.push_str("\nCheck your balance before retrying.");
            }
            panel(u, "Batch stopped", &detail, "", &["Close"]);
        }
    }
    pub(super) fn failed_file(&mut self) -> Option<String> {
        if self.batch.active
            && let Some((name, _)) = self.batch.pending.front()
        {
            let done = self.batch.total - self.batch.pending.len();
            let mut detail = format!("File {} of {} · {name}", done + 1, self.batch.total);
            if done > 0 {
                detail.push_str(&format!("\n{done} completed in this session."));
            }
            self.batch = Batch::default();
            return Some(detail);
        }
        None
    }
}
