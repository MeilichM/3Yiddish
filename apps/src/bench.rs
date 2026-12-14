//! Stage only picker-granted inputs. The CLI receives generated filenames.
use super::{AppWindow, State, Update, engine::companion, panel, tools};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Read,
    path::Path,
};

#[derive(Default)]
pub(super) struct Bench {
    reference: Vec<Value>,
    audio: BTreeMap<String, File>,
    model: Option<(String, File)>,
    vad: Option<(String, File)>,
    compute: Option<&'static str>,
    summary: bool,
}

fn references(input: File) -> Result<Vec<Value>> {
    let mut bytes = Vec::new();
    input
        .take(super::client::LIMIT + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= super::client::LIMIT,
        "Reference exceeds 25 MiB"
    );
    let items: Vec<Value> = serde_json::from_slice(&bytes)
        .context("Choose a gold.json array with audio and gold text")?;
    ensure!(!items.is_empty(), "Empty reference list");
    for row in &items {
        let name = row["audio"].as_str().context("Missing audio filename")?;
        ensure!(
            !name.is_empty() && !name.contains(['/', '\\', '\0']) && !matches!(name, "." | ".."),
            "Use plain audio filenames in the reference"
        );
        ensure!(row["gold"].is_string(), "Missing gold text for {name}");
    }
    Ok(items)
}

fn copy(mut input: File, path: &Path) -> Result<()> {
    std::io::copy(&mut input, &mut File::create_new(path)?)?;
    Ok(())
}

impl Bench {
    fn missing(&self) -> Option<&str> {
        self.reference
            .iter()
            .filter_map(|row| row["audio"].as_str())
            .find(|name| !self.audio.contains_key(*name))
    }

    fn prepare(mut self, dir: &Path, cmd: &mut std::process::Command) -> Result<()> {
        ensure!(
            !self.reference.is_empty() && self.missing().is_none(),
            "Choose all referenced audio"
        );
        let mut names = BTreeMap::new();
        for (i, row) in self.reference.iter_mut().enumerate() {
            let name = row["audio"].as_str().context("Invalid reference")?;
            if let Some(input) = self.audio.remove(name) {
                let target = format!("clip-{i}");
                copy(input, &dir.join(&target))?;
                names.insert(name.to_owned(), target);
            }
            row["audio"] = names.get(name).context("Missing clip")?.clone().into();
        }
        let gold = dir.join("gold.json");
        fs::write(&gold, serde_json::to_vec(&self.reference)?)?;
        cmd.arg("bench").arg(gold).arg(dir);
        if let Some(compute) = self.compute {
            cmd.args(["--compute", compute]);
        }
        if self.summary {
            cmd.arg("--summary");
        }
        for (flag, name, selected) in [
            ("--model", "model.gguf", self.model),
            ("--vad", "vad.bin", self.vad),
        ] {
            if let Some((_, input)) = selected {
                let path = dir.join(name);
                copy(input, &path)?;
                cmd.arg(flag).arg(path);
            }
        }
        Ok(())
    }
}

pub(super) fn readings(n: usize) -> String {
    if n == 1 {
        "1 reading".into()
    } else {
        format!("{n} readings")
    }
}

impl State {
    pub(super) fn review_bench(&self, u: &AppWindow) {
        let b = &self.bench;
        let mut buttons = vec![];
        let detail = if b.reference.is_empty() {
            "Compare local transcription with a reference list. Choose gold.json first, then the matching recordings.".to_owned()
        } else if let Some(name) = b.missing() {
            buttons.push("Choose recordings");
            format!("{} · Still needed: {name}", readings(b.reference.len()))
        } else {
            buttons.extend(["Run benchmark", "Benchmark options", "Choose recordings"]);
            format!(
                "{} · {} · {}\nModel: {}\nVoice detection: {}\nRuns on this device using temporary copies. No hosted credits.",
                readings(b.reference.len()),
                match b.compute {
                    Some("cpu") => "CPU",
                    Some("gpu") => "GPU",
                    _ => "Device default",
                },
                if b.summary { "Summary" } else { "Full report" },
                b.model.as_ref().map_or("Device default", |v| &v.0),
                b.vad.as_ref().map_or("Default", |v| &v.0)
            )
        };
        buttons.extend(["Choose gold JSON", "Close"]);
        panel(u, "Offline benchmark", &detail, "", &buttons);
    }

    pub(super) fn open_bench(
        &self,
        u: &AppWindow,
        op: i32,
        open: impl FnOnce() -> Result<Vec<(String, File)>> + Send + 'static,
    ) {
        self.named_job(u, "Opening benchmark files", async move {
            let files = tokio::task::spawn_blocking(open).await??;
            Ok(Update::BenchFiles(op, files))
        });
    }

    pub(super) fn bench_files(
        &mut self,
        u: &AppWindow,
        op: i32,
        files: Vec<(String, File)>,
    ) -> Result<()> {
        if op == 24 {
            let mut picked = BTreeMap::new();
            for (name, file) in files {
                ensure!(
                    self.bench
                        .reference
                        .iter()
                        .any(|r| r["audio"].as_str() == Some(&name)),
                    "No reference for {name}"
                );
                ensure!(
                    picked.insert(name, file).is_none(),
                    "Duplicate recording names"
                );
            }
            self.bench.audio.extend(picked);
        } else {
            let (name, file) = files.into_iter().next().context("Choose a file")?;
            match op {
                23 => {
                    self.job(u, async move {
                        let rows = tokio::task::spawn_blocking(move || references(file)).await??;
                        Ok(Update::Reference(Bench {
                            reference: rows,
                            ..Default::default()
                        }))
                    });
                    return Ok(());
                }
                25 => {
                    ensure!(
                        name.to_lowercase().ends_with(".gguf"),
                        "Choose a GGUF model"
                    );
                    self.bench.model = Some((name, file));
                }
                26 => self.bench.vad = Some((name, file)),
                _ => anyhow::bail!("Invalid benchmark input"),
            }
        }
        self.review_bench(u);
        Ok(())
    }

    fn pick_bench(&mut self, _u: &AppWindow, op: i32) -> Result<()> {
        #[cfg(target_os = "android")]
        super::android::call(op, "")?;
        #[cfg(not(target_os = "android"))]
        {
            let dialog = rfd::FileDialog::new();
            let paths = match op {
                24 => dialog.pick_files(),
                _ => dialog
                    .add_filter(
                        "Benchmark file",
                        &[match op {
                            23 => "json",
                            25 => "gguf",
                            _ => "bin",
                        }],
                    )
                    .pick_file()
                    .map(|p| vec![p]),
            };
            if let Some(paths) = paths {
                self.open_bench(_u, op, move || {
                    paths
                        .into_iter()
                        .map(|p| {
                            ensure!(p.is_file(), "Choose regular files");
                            Ok((
                                p.file_name()
                                    .context("Missing filename")?
                                    .to_string_lossy()
                                    .into_owned(),
                                File::open(p)?,
                            ))
                        })
                        .collect()
                });
            }
        }
        Ok(())
    }

    pub(super) fn benchmark(&mut self, u: &AppWindow, c: &str) -> Result<()> {
        match c {
            "Offline benchmark" => self.review_bench(u),
            "Choose gold JSON" => self.pick_bench(u, 23)?,
            "Choose recordings" => self.pick_bench(u, 24)?,
            "Choose benchmark model" => self.pick_bench(u, 25)?,
            "Choose voice detector" => self.pick_bench(u, 26)?,
            "Benchmark options" => panel(
                u,
                c,
                "Overrides apply only to this run. Choose trusted model files.",
                "",
                &[
                    "Benchmark on CPU",
                    "Benchmark on GPU",
                    "Choose benchmark model",
                    "Choose voice detector",
                    if self.bench.summary {
                        "Include readings"
                    } else {
                        "Summary only"
                    },
                    "Reset options",
                    "Offline benchmark",
                ],
            ),
            "Run benchmark" => {
                let helper = companion()?;
                let mut cmd = helper.command();
                #[cfg(target_os = "android")]
                let dir = tempfile::tempdir_in(super::android::call(21, "")?)?;
                #[cfg(not(target_os = "android"))]
                let dir = tempfile::tempdir()?;
                let b = std::mem::take(&mut self.bench);
                panel(
                    u,
                    "Offline benchmark",
                    "Local model · No hosted credits",
                    "",
                    &["Offline benchmark", "Close"],
                );
                self.job(u, async move {
                    tokio::task::spawn_blocking(move || {
                        // Check before consuming any non-seekable picker streams.
                        if b.model.is_none()
                            && tools::output(helper.command().args(["model", "list"]))?
                                == "No Transcribe models installed."
                        {
                            return Ok(Update::NeedsModel(b));
                        }
                        b.prepare(dir.path(), &mut cmd)?;
                        let output = tools::output(&mut cmd).map_err(|e| {
                            if e.to_string().starts_with("No model installed") {
                                anyhow::anyhow!("Select a GGUF file in Benchmark options.")
                            } else {
                                e
                            }
                        })?;
                        let report: Value = serde_json::from_str(&output)?;
                        Ok(Update::Benchmark(report))
                    })
                    .await?
                });
            }
            "Export benchmark" => self.export_json(u, u.get_results().to_string())?,
            _ => {
                match c {
                    "Benchmark on CPU" => self.bench.compute = Some("cpu"),
                    "Benchmark on GPU" => self.bench.compute = Some("gpu"),
                    "Summary only" => self.bench.summary = true,
                    "Include readings" => self.bench.summary = false,
                    "Reset options" => {
                        self.bench.model = None;
                        self.bench.vad = None;
                        self.bench.compute = None;
                        self.bench.summary = false;
                    }
                    _ => anyhow::bail!("Unknown command"),
                }
                self.review_bench(u);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stages_only_picked_audio_and_keeps_repeated_readings() {
        let dir = tempfile::tempdir().unwrap();
        let manifest = dir.path().join("in.json");
        let read = |data: &str| {
            fs::write(&manifest, data).unwrap();
            references(File::open(&manifest).unwrap())
        };
        assert!(read(r#"[{"audio":"../outside.wav","gold":"x"}]"#).is_err());
        let mut b = Bench {
            reference: read(
                r#"[{"n":1,"audio":"א.wav","gold":"א"},{"n":2,"audio":"א.wav","gold":"ב"}]"#,
            )
            .unwrap(),
            compute: Some("cpu"),
            summary: true,
            ..Default::default()
        };
        assert_eq!(b.missing(), Some("א.wav"));
        fs::write(&manifest, b"selected").unwrap();
        b.audio
            .insert("א.wav".into(), File::open(manifest).unwrap());
        let mut cmd = std::process::Command::new("3yiddish-cli");
        b.prepare(dir.path(), &mut cmd).unwrap();
        let args: Vec<_> = cmd.get_args().map(|v| v.to_str().unwrap()).collect();
        assert_eq!(args[0], "bench");
        assert_eq!(&args[3..], ["--compute", "cpu", "--summary"]);
        let rows: Value = serde_json::from_slice(&fs::read(args[1]).unwrap()).unwrap();
        assert_eq!(rows[0]["audio"], rows[1]["audio"]);
        assert_eq!(rows[1]["gold"], "ב");
        assert_eq!(fs::read(dir.path().join("clip-0")).unwrap(), b"selected");
    }
}
