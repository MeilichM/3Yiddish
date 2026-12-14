//! Drive the existing eval command. Only the selected suite is copied to scratch space.
use super::{AppWindow, State, Update, engine::companion, panel, tools};
use anyhow::{Context, Result, ensure};
use std::{fs, io::Read};

const STANDARD: &[u8] = include_bytes!("../../docs/evaluation/schmooze-suite.toml");

#[derive(Default)]
pub(super) struct Evaluation {
    suite: Option<(String, Vec<u8>)>,
    scales: String,
    worker: Option<(u16, String)>,
    report: Option<serde_json::Value>,
}

fn scales(input: &str) -> Result<String> {
    input
        .split(',')
        .map(|s| {
            let n = s
                .trim()
                .parse::<f32>()
                .context("Enter numbers separated by commas")?;
            ensure!(n.is_finite(), "Each scale must be finite");
            Ok(n.to_string())
        })
        .collect::<Result<Vec<_>>>()
        .map(|v| v.join(","))
}

// A temporary config supports devices with no CLI config file. Keep the
// destination fixed to loopback and never accept a credential or arbitrary URL.
fn temporary_config(port: u16, model: &str) -> Result<String> {
    ensure!(
        port != 0 && !model.is_empty() && !model.chars().any(char::is_control),
        "Enter a port and model name"
    );
    let model = serde_json::to_string(model)?;
    let endpoint =
        format!("url = \"http://127.0.0.1:{port}/v1/chat/completions\"\nmodel = {model}");
    Ok(format!(
        r#"listen = "127.0.0.1:8793"
knowledge_path = ""
default_reasoner = "local"
native_reasoners = ["local"]
[schmooze]
{endpoint}
[reasoners.local]
{endpoint}
"#
    ))
}

impl State {
    pub(super) fn eval_suite(
        &self,
        u: &AppWindow,
        open: impl FnOnce() -> Result<(String, fs::File)> + Send + 'static,
    ) {
        self.named_job(u, "Opening evaluation suite", async move {
            tokio::task::spawn_blocking(move || {
                let (name, file) = open()?;
                ensure!(
                    name.to_lowercase().ends_with(".toml"),
                    "Choose a TOML suite"
                );
                let mut data = Vec::new();
                file.take(super::client::LIMIT + 1).read_to_end(&mut data)?;
                ensure!(
                    data.len() as u64 <= super::client::LIMIT,
                    "Suite exceeds 25 MiB"
                );
                Ok(Update::Suite(name, data))
            })
            .await?
        });
    }

    pub(super) fn show_evaluation(&mut self, u: &AppWindow, event: Update) -> Result<()> {
        match event {
            Update::Suite(name, data) => {
                self.eval.suite = Some((name, data));
                self.evaluation(u, "Chat evaluation")?;
            }
            Update::Evaluated(report) => {
                let runs = report["runs"]
                    .as_array()
                    .context("Missing evaluation runs")?;
                let mut lines = Vec::new();
                for run in runs {
                    lines.push(format!(
                        "Scale {} · {} of {} passed · {} for review",
                        run["lora_scale"], run["passed"], run["checked"], run["review"]
                    ));
                }
                panel(
                    u,
                    "Evaluation results",
                    "Automatic checks cover script, length and expected answers. Review fluency separately.",
                    "",
                    &[
                        "Review replies",
                        "Export evaluation",
                        "Chat evaluation",
                        "Close",
                    ],
                );
                u.set_results(lines.join("\n\n").into());
                self.eval.report = Some(report);
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn evaluation(&mut self, u: &AppWindow, c: &str) -> Result<()> {
        match c {
            "Chat evaluation" => {
                let suite = self
                    .eval
                    .suite
                    .as_ref()
                    .map_or("Schmooze", |s| s.0.as_str());
                let target = self.eval.worker.as_ref().map_or_else(
                    || "CLI configuration".to_owned(),
                    |(port, model)| format!("{model} · localhost:{port}"),
                );
                panel(
                    u,
                    c,
                    &format!(
                        "{suite} · {target}\nSends suite prompts to the configured local chat worker. Enter LoRA scales separated by commas."
                    ),
                    "Scales",
                    &[
                        "Run evaluation",
                        "Local chat worker",
                        "Choose TOML suite",
                        "Standard suite",
                        "Close",
                    ],
                );
                u.set_answer(
                    if self.eval.scales.is_empty() {
                        "1"
                    } else {
                        &self.eval.scales
                    }
                    .into(),
                );
            }
            "Local chat worker" => {
                self.eval.scales = super::visible_answer(u).to_string();
                panel(
                    u,
                    c,
                    "Use a local chat completions server for this evaluation. Enter its port followed by the model name. This override skips knowledge retrieval.",
                    "Port and model, e.g. 8081 local",
                    &[
                        "Use this worker",
                        "Use CLI configuration",
                        "Chat evaluation",
                    ],
                );
                if let Some((port, model)) = &self.eval.worker {
                    u.set_answer(format!("{port} {model}").into());
                }
            }
            "Use this worker" => {
                let answer = super::visible_answer(u);
                let (port, model) = answer
                    .trim()
                    .split_once(' ')
                    .context("Enter a port followed by the model name")?;
                let port = port.parse().context("Enter a port from 1 to 65535")?;
                let model = model.trim();
                temporary_config(port, model)?;
                self.eval.worker = Some((port, model.to_owned()));
                self.evaluation(u, "Chat evaluation")?;
            }
            "Use CLI configuration" => {
                self.eval.worker = None;
                self.evaluation(u, "Chat evaluation")?;
            }
            "Standard suite" => {
                self.eval.scales = super::visible_answer(u).to_string();
                self.eval.suite = None;
                self.evaluation(u, "Chat evaluation")?;
            }
            "Choose TOML suite" => {
                self.eval.scales = super::visible_answer(u).to_string();
                #[cfg(target_os = "android")]
                super::android::call(27, "")?;
                #[cfg(not(target_os = "android"))]
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Chat suite", &["toml"])
                    .pick_file()
                {
                    self.eval_suite(u, move || {
                        let name = path
                            .file_name()
                            .context("Choose a file")?
                            .to_string_lossy()
                            .into_owned();
                        Ok((name, fs::File::open(path)?))
                    });
                }
            }
            "Run evaluation" => {
                let values = scales(&super::visible_answer(u))?;
                self.eval.scales = values.clone();
                let mut cmd = companion()?.command();
                #[cfg(target_os = "android")]
                let dir = tempfile::tempdir_in(super::android::call(21, "")?)?;
                #[cfg(not(target_os = "android"))]
                let dir = tempfile::tempdir()?;
                let suite = self
                    .eval
                    .suite
                    .as_ref()
                    .map_or_else(|| STANDARD.to_vec(), |v| v.1.clone());
                let worker = self.eval.worker.clone();
                panel(
                    u,
                    "Chat evaluation",
                    "Local chat worker",
                    "",
                    &["Chat evaluation", "Close"],
                );
                self.job(u, async move {
                    tokio::task::spawn_blocking(move || {
                        let input = dir.path().join("suite.toml");
                        let output = dir.path().join("report.json");
                        fs::write(&input, suite)?;
                        if let Some((port, model)) = worker {
                            let config = dir.path().join("config.toml");
                            fs::write(&config, temporary_config(port, &model)?)?;
                            cmd.arg("--config").arg(config);
                        }
                        cmd.arg("eval")
                            .arg("--suite")
                            .arg(input)
                            .arg(format!("--scales={values}"))
                            .arg("--output")
                            .arg(&output);
                        tools::output(&mut cmd).map_err(|err| {
                            if err.to_string().starts_with("Cannot read config") {
                                anyhow::anyhow!("Choose Local chat worker to set up a connection.")
                            } else {
                                err
                            }
                        })?;
                        Ok(Update::Evaluated(serde_json::from_slice(&fs::read(
                            output,
                        )?)?))
                    })
                    .await?
                });
            }
            "Review replies" | "Export evaluation" => {
                let report = self
                    .eval
                    .report
                    .as_ref()
                    .context("Run an evaluation first")?;
                if c == "Export evaluation" {
                    self.export_json(u, serde_json::to_string_pretty(report)?)?;
                } else {
                    let mut lines = Vec::new();
                    for run in report["runs"].as_array().context("No runs")? {
                        for row in run["results"].as_array().context("No results")? {
                            let failures = row["failures"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(|v| v.as_str())
                                .collect::<Vec<_>>()
                                .join(" · ");
                            lines.push(format!(
                                "Scale {} · {} · {}\n{}\n{}\n{}",
                                run["lora_scale"],
                                row["id"].as_str().unwrap_or_default(),
                                row["status"].as_str().unwrap_or_default(),
                                row["prompt"].as_str().unwrap_or_default(),
                                row["reply"].as_str().unwrap_or_default(),
                                failures
                            ));
                        }
                    }
                    panel(
                        u,
                        c,
                        "",
                        "",
                        &["Export evaluation", "Chat evaluation", "Close"],
                    );
                    u.set_results(lines.join("\n\n").into());
                }
            }
            _ => anyhow::bail!("Unknown command"),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_scales_and_keeps_worker_on_loopback() {
        assert_eq!(scales(" 0, 0.50, 1 ").unwrap(), "0,0.5,1");
        for invalid in ["", "1,", "NaN", "inf", "0,--config"] {
            assert!(scales(invalid).is_err());
        }
        assert!(temporary_config(0, "chat").is_err());
        assert!(temporary_config(9011, "chat\nother=1").is_err());
        let cfg = temporary_config(9011, "chat").unwrap();
        assert_eq!(
            cfg.matches("http://127.0.0.1:9011/v1/chat/completions")
                .count(),
            2
        );
    }
}
