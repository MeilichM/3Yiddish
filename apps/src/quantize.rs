//! Convert a local model with the packaged CLI. Never install or replace an input.
use super::{AppWindow, State, Update, engine::companion, panel, tools};
use anyhow::{Context, Result, ensure};
use std::{path::Path, process::Command};

#[cfg(target_os = "android")]
type Source = String;
#[cfg(not(target_os = "android"))]
type Source = std::path::PathBuf;

#[derive(Default)]
pub(super) struct Conversion {
    source: Option<(String, Source)>,
    matrix: Option<(String, Source)>,
    preset: String,
    #[cfg(target_os = "android")]
    ready: Option<tempfile::TempDir>,
}

fn convert(
    cmd: &mut Command,
    input: &Path,
    matrix: Option<&Path>,
    preset: &str,
    dir: &Path,
) -> Result<String> {
    let output = dir.join("model.gguf");
    cmd.args(["model", "quantize"])
        .arg(input)
        .arg(&output)
        .arg("--preset")
        .arg(preset);
    if let Some(matrix) = matrix {
        cmd.arg("--imatrix").arg(matrix);
    }
    let report = tools::output(cmd).map_err(|error| {
        let text = error.to_string();
        if text.starts_with("Cannot open input GGUF") {
            anyhow::anyhow!("Choose a readable F16 or F32 GGUF file")
        } else {
            anyhow::anyhow!("{}", text.replace(&format!("{}/", dir.display()), ""))
        }
    })?;
    ensure!(
        output.metadata()?.len() > 0,
        "The model conversion returned an empty file"
    );
    Ok(report)
}

impl Conversion {
    fn show(&self, u: &AppWindow) {
        let mut choices = Vec::new();
        if self.source.is_some() && !self.preset.is_empty() {
            choices.push("Create smaller copy");
        }
        choices.extend([
            "Source GGUF",
            "Quantization preset",
            if self.matrix.is_some() {
                "Remove importance matrix"
            } else {
                "Add importance matrix"
            },
            "Close",
        ]);
        panel(
            u,
            "Quantize GGUF",
            "Use a trusted F16 or F32 file. Conversion runs locally and can require several GiB of memory and free space. The current model stays active.",
            "",
            &choices,
        );
        let mut info = vec![];
        if let Some((name, _)) = &self.source {
            info.push(format!("Source · {name}"));
        }
        if !self.preset.is_empty() {
            info.push(format!("Preset · {}", self.preset));
        }
        if let Some((name, _)) = &self.matrix {
            info.push(format!("3YIM · {name}"));
        }
        u.set_results(info.join("\n").into());
    }

    pub(super) fn picked(
        &mut self,
        u: &AppWindow,
        op: i32,
        name: String,
        source: Source,
    ) -> Result<()> {
        if op == 31 {
            ensure!(
                name.to_ascii_lowercase().ends_with(".gguf"),
                "Choose a GGUF file"
            );
            self.source = Some((name, source));
        } else {
            self.matrix = Some((name, source));
        }
        self.show(u);
        Ok(())
    }
}

impl State {
    pub(super) fn conversion(&mut self, u: &AppWindow, c: &str) -> Result<()> {
        match c {
            "Quantize GGUF" => {
                self.conversion = Conversion::default();
                self.conversion.show(u);
            }
            "Source GGUF" | "Add importance matrix" => {
                let op = if c == "Source GGUF" { 31 } else { 32 };
                #[cfg(target_os = "android")]
                super::android::call(op, "")?;
                #[cfg(not(target_os = "android"))]
                {
                    let mut picker = rfd::FileDialog::new().set_title(c);
                    if op == 31 {
                        picker = picker.add_filter("GGUF", &["gguf"]);
                    }
                    if let Some(path) = picker.pick_file() {
                        ensure!(path.is_file(), "Choose a file");
                        let name = path
                            .file_name()
                            .context("Missing filename")?
                            .to_string_lossy()
                            .into_owned();
                        self.conversion.picked(u, op, name, path)?;
                    }
                }
            }
            "Remove importance matrix" => {
                self.conversion.matrix = None;
                self.conversion.show(u);
            }
            "Quantization preset" => {
                let mut options = vec!["Use entered preset", "Back to conversion"];
                options.extend(env!("FRONTIER_PRESETS").split_whitespace());
                panel(
                    u,
                    c,
                    "Pick a preset or enter its CLI name. Some require a 3YIM importance matrix.",
                    "Preset name",
                    &options,
                );
                u.set_answer(self.conversion.preset.as_str().into());
            }
            "Back to conversion" => self.conversion.show(u),
            "Create smaller copy" => self.run_conversion(u)?,
            #[cfg(target_os = "android")]
            "Save GGUF" => {
                super::android::call(33, &format!("3Yiddish-{}.gguf", self.conversion.preset))?;
            }
            preset if u.get_panel() == "Quantization preset" => {
                let value = if preset == "Use entered preset" {
                    super::visible_answer(u).trim().to_owned()
                } else {
                    preset.to_owned()
                };
                ensure!(
                    !value.is_empty()
                        && value.len() <= 64
                        && value
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'_'),
                    "Enter a preset name"
                );
                self.conversion.preset = value;
                self.conversion.show(u);
            }
            _ => self.benchmark(u, c)?,
        }
        Ok(())
    }

    fn run_conversion(&self, u: &AppWindow) -> Result<()> {
        let mut cmd = companion()?.command();
        let preset = self.conversion.preset.clone();
        let (_, input) = self
            .conversion
            .source
            .as_ref()
            .context("Choose a source GGUF")?;
        let matrix = self.conversion.matrix.as_ref().map(|(_, file)| file);
        #[cfg(not(target_os = "android"))]
        {
            let Some(dest) = rfd::FileDialog::new()
                .add_filter("GGUF", &["gguf"])
                .set_file_name(format!("3Yiddish-{preset}.gguf"))
                .save_file()
            else {
                return Ok(());
            };
            ensure!(
                dest.extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("gguf"))
                    && !dest.try_exists()?,
                "Choose a new GGUF filename"
            );
            let input = input.clone();
            let matrix = matrix.cloned();
            self.job(u, async move {
                tokio::task::spawn_blocking(move || {
                    let dir = tempfile::tempdir_in(
                        dest.parent().context("Choose a destination folder")?,
                    )?;
                    let report = convert(&mut cmd, &input, matrix.as_deref(), &preset, dir.path())?;
                    std::fs::hard_link(dir.path().join("model.gguf"), &dest)
                        .context("Could not save the copy. Choose a new name on a local drive.")?;
                    Ok(Update::Report(format!(
                        "Saved {}\n{report}",
                        dest.display()
                    )))
                })
                .await?
            });
        }
        #[cfg(target_os = "android")]
        {
            use super::android;
            let provider = android::DocumentProvider::new()?;
            let input = input.clone();
            let matrix = matrix.cloned();
            let cache = android::call(21, "")?;
            self.named_job(u, "Converting model", async move {
                tokio::task::spawn_blocking(move || {
                    let mut input = provider.document(&input, false)?;
                    let matrix = matrix
                        .map(|uri| provider.document(&uri, false))
                        .transpose()?;
                    let dir = tempfile::tempdir_in(cache)?;
                    let source = dir.path().join("source.gguf");
                    std::io::copy(&mut input, &mut std::fs::File::create_new(&source)?)?;
                    let aux = dir.path().join("matrix.3yim");
                    let matrix = if let Some(mut file) = matrix {
                        std::io::copy(&mut file, &mut std::fs::File::create_new(&aux)?)?;
                        Some(aux.as_path())
                    } else {
                        None
                    };
                    let report = convert(&mut cmd, &source, matrix, &preset, dir.path())?;
                    std::fs::remove_file(source)?;
                    if let Some(path) = matrix {
                        std::fs::remove_file(path)?;
                    }
                    Ok(Update::Converted(dir, report))
                })
                .await?
            });
        }
        Ok(())
    }

    #[cfg(target_os = "android")]
    pub(super) fn converted(&mut self, u: &AppWindow, dir: tempfile::TempDir, report: String) {
        self.conversion.ready = Some(dir);
        panel(
            u,
            "Copy ready",
            "Save the new GGUF before closing this dialog.",
            "",
            &["Save GGUF", "Close"],
        );
        u.set_results(report.into());
    }

    #[cfg(target_os = "android")]
    pub(super) fn save_conversion(&self, u: &AppWindow, uri: &str) -> Result<()> {
        for (_, selected) in self
            .conversion
            .source
            .iter()
            .chain(self.conversion.matrix.iter())
        {
            ensure!(selected != uri, "Choose a new filename");
        }
        let path = self
            .conversion
            .ready
            .as_ref()
            .context("No converted model")?
            .path()
            .join("model.gguf");
        let provider = super::android::DocumentProvider::new()?;
        let uri = uri.to_owned();
        self.named_job(u, "Saving model", async move {
            tokio::task::spawn_blocking(move || {
                use std::io::Write;
                let mut input = std::fs::File::open(path)?;
                let mut output = provider.document(&uri, true)?;
                std::io::copy(&mut input, &mut output)?;
                output.flush()?;
                Ok(Update::ConversionSaved)
            })
            .await?
        });
        Ok(())
    }
}
