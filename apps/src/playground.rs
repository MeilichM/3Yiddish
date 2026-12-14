//! The terminal's Record, Review and List pages use one local controller.
use super::*;
use client::playground::{Reply, Request};
#[path = "../../src/freebench/review.rs"]
mod review;
use review::{Mark, Review, Take, words};
use std::time::Instant;
use unicode_segmentation::UnicodeSegmentation;

pub(super) const CONSENT_TITLE: &str = "Help test Yiddish speech to text";

pub(super) fn consent(u: &AppWindow) {
    panel(u, CONSENT_TITLE, "", "", &[]);
    u.set_results(concat!(
        "Say something in your own words. An idea is shown if you want one. The app writes down what it heard. Tap any word to fix it, or mark the take correct.\n\n",
        "Your takes stay on this device until you press Send. What you send is used to test, and maybe later to improve, Yiddish speech to text. It may be published as a test set under any name you choose.\n\n",
        "Accepting also turns on terminal sharing. Recordings and files you transcribe in the terminal, their transcripts, and technical details are sent to 3Yiddish. They are kept privately for testing and possible improvements.\n\n",
        "This leaves your separate local app sharing choice unchanged. To stop sharing, open Commands → Contribute → Sharing or run 3yiddish share off."
    ).into());
}

#[derive(Default)]
pub(super) struct Book {
    items: Vec<Take>,
    next: Option<Instant>,
    pending: Option<mpsc::Receiver<Result<Reply>>>,
    goal: usize,
    contributor: bool,
    width: usize,
    index: usize,
    from_list: bool,
    marks: Vec<Mark>,
    span: (usize, usize),
    editing: Option<usize>,
    recording: Option<Vec<u8>>,
}

impl Book {
    fn record(&self, u: &AppWindow) {
        let p = u.global::<Takes>();
        let done = self
            .items
            .iter()
            .filter(|t| matches!(t.status.as_str(), "correct" | "fixed"))
            .count();
        let unsent = self
            .items
            .iter()
            .filter(|t| t.sent.is_none() && matches!(t.status.as_str(), "correct" | "fixed"))
            .count();
        p.set_send_label(if !self.contributor || unsent == 0 {
            "".into()
        } else if unsent == 1 {
            "Send 1 take".into()
        } else {
            format!("Send {unsent} takes").into()
        });
        let mut title = format!("Take {}", done + 1);
        if self.goal > 0 {
            title.push_str(&format!(" of {}", self.goal));
            if done >= self.goal {
                title = format!("The set of {} is complete. More is fine.", self.goal);
            }
        }
        p.set_title(title.into());
        p.set_fraction(if self.goal == 0 {
            0.
        } else {
            (done as f32 / self.goal as f32).min(1.)
        });
        p.set_page("Record".into());
    }
    fn list(&self, u: &AppWindow) {
        let p = u.global::<Takes>();
        p.set_entries(ModelRc::new(VecModel::from(
            self.items
                .iter()
                .map(|t| {
                    let status = match t.status.as_str() {
                        "pending" => "To review",
                        "fixed" => "Fixed",
                        "correct" => "Correct",
                        _ => "Tossed",
                    };
                    let text = if t.final_text.is_empty() {
                        &t.draft
                    } else {
                        &t.final_text
                    };
                    SharedString::from(format!(
                        "{}   ·   {}   ·   {:.1}s     {}",
                        t.n, status, t.seconds, text
                    ))
                })
                .collect::<Vec<_>>(),
        )));
        p.set_page("List".into());
    }
    fn open(&mut self, u: &AppWindow, index: usize, list: bool) -> Result<()> {
        let t = self.items.get(index).context("No such take")?;
        self.index = index;
        self.from_list = list;
        self.marks = review::check(&t.draft, t.marks.clone())?;
        let p = u.global::<Takes>();
        p.set_title(format!("Take {}   ·   {:.1}s", t.n, t.seconds).into());
        p.set_from_list(list);
        p.set_typed(t.typed || t.draft.trim().is_empty());
        p.set_text(if t.typed {
            t.final_text.as_str().into()
        } else {
            "".into()
        });
        self.review(u);
        Ok(())
    }
    pub(super) fn reflow(&mut self, u: &AppWindow) {
        if u.global::<Takes>().get_page() == "Review"
            && self.width != (u.window().size().width as f32 / u.window().scale_factor()) as usize
        {
            self.review(u);
        }
    }
    fn review(&mut self, u: &AppWindow) {
        let p = u.global::<Takes>();
        let draft = &self.items[self.index].draft;
        let width = (u.window().size().width as f32 / u.window().scale_factor()) as usize;
        self.width = width;
        let mut rows = Vec::new();
        let mut row = Vec::new();
        let mut space = 0;
        for (i, w) in words(draft).into_iter().enumerate() {
            let cost = (30 + 10 * w.graphemes(true).count()).max(48);
            if !row.is_empty() && space + cost > width.saturating_sub(62) {
                row.reverse();
                rows.push(ModelRc::new(VecModel::from(std::mem::take(&mut row))));
                space = 0;
            }
            space += cost;
            row.push(TakeWord {
                index: i as i32,
                word: w.into(),
                marked: self.marks.iter().any(|m| (m.start..m.end).contains(&i)),
            });
        }
        row.reverse();
        rows.push(ModelRc::new(VecModel::from(row)));
        p.set_rows(ModelRc::new(VecModel::from(rows)));
        p.set_marks(ModelRc::new(VecModel::from(
            self.marks
                .iter()
                .map(|m| {
                    SharedString::from(format!(
                        "{}    {} → {}",
                        m.reason,
                        m.heard,
                        m.right.as_deref().unwrap_or(&m.heard)
                    ))
                })
                .collect::<Vec<_>>(),
        )));
        p.set_corrected(review::apply(draft, &self.marks).into());
        p.set_page("Review".into());
    }
    fn edit(&mut self, u: &AppWindow, start: usize, end: usize, existing: Option<usize>) {
        self.span = (start, end);
        self.editing = existing;
        let p = u.global::<Takes>();
        let m = existing.map(|i| &self.marks[i]);
        p.set_editing(m.is_some());
        p.set_gap(start == end);
        p.set_heard(
            words(&self.items[self.index].draft)[start..end]
                .join(" ")
                .into(),
        );
        p.set_right(m.and_then(|m| m.right.as_deref()).unwrap_or("").into());
        p.set_note(m.map_or("", |m| m.note.as_str()).into());
        p.set_reason(
            m.and_then(|m| {
                review::REASONS
                    .iter()
                    .filter(|s| **s != "dropped")
                    .position(|s| *s == m.reason)
            })
            .unwrap_or(0) as i32,
        );
        p.set_page("Mark".into());
    }
    fn save_mark(&mut self, u: &AppWindow) -> Result<()> {
        let p = u.global::<Takes>();
        let (start, end) = self.span;
        let reason = if start == end {
            "dropped"
        } else {
            review::REASONS
                .into_iter()
                .filter(|s| *s != "dropped")
                .nth(p.get_reason() as usize)
                .context("Pick a reason")?
        };
        let text = p
            .get_right()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        ensure!(
            !text.is_empty() || matches!(reason, "weird" | "fluency"),
            "Type what it should be."
        );
        ensure!(
            reason != "wrong" || text != p.get_heard().as_str(),
            "Change the word or pick another reason."
        );
        let note = if reason == "custom" {
            p.get_note().trim().to_string()
        } else {
            String::new()
        };
        ensure!(
            reason != "custom" || !note.is_empty(),
            "Say the reason in a few words."
        );
        let right = (!(reason == "fluency" && text.is_empty())).then_some(text);
        let mut marks = self.marks.clone();
        if let Some(i) = self.editing {
            marks.remove(i);
        }
        marks.push(Mark {
            start,
            end,
            reason: reason.into(),
            heard: String::new(),
            right,
            note,
        });
        self.marks = review::check(&self.items[self.index].draft, marks)?;
        self.review(u);
        Ok(())
    }
}
impl State {
    pub(super) fn enter_playground(&mut self, u: &AppWindow, accept: bool) -> Result<()> {
        let helper = match engine::companion() {
            Ok(helper) => helper,
            Err(_) if !accept && u.get_service() == "Local" => {
                close(u);
                self.take_request(u, Request::State);
                return Ok(());
            }
            Err(e) => return Err(e),
        };
        let start = self.managed.is_none() && !u.get_phone_active() && u.get_service() != "Local";
        if !accept {
            close(u);
        }
        self.job(u, async move {
            tokio::task::spawn_blocking(move || {
                let mut cmd = helper.command();
                let args = if accept {
                    ["playground", "accept-v2"]
                } else {
                    ["playground", "enrollment"]
                };
                match tools::output(cmd.args(args))?.as_str() {
                    "required-2" if !accept => Ok(Update::Consent),
                    "ready" => Ok(Update::PlaygroundReady(if start {
                        Some(Box::new(helper.start()?))
                    } else {
                        None
                    })),
                    _ => {
                        bail!("Update the app and companion to read the latest contribution terms")
                    }
                }
            })
            .await?
        });
        Ok(())
    }

    // A late phone response must never change the take under the editor.
    pub(super) fn poll_book(&mut self, u: &AppWindow) {
        let p = u.global::<Takes>();
        let b = &mut self.book;
        if !matches!(p.get_page().as_str(), "Record" | "List")
            || u.get_busy()
            || u.get_recording()
            || b.recording.is_some()
        {
            b.pending = None;
            return;
        }
        if let Some(rx) = &b.pending {
            let result = match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return,
                value => value,
            };
            b.pending = None;
            if let Ok(Ok(Reply::State(mut v))) = result
                && let Ok(items) = serde_json::from_value::<Vec<Take>>(v["items"].take())
            {
                if let Some(idea) = v["idea"].as_str() {
                    p.set_idea(idea.into());
                }
                if b.items != items {
                    b.items = items;
                    if p.get_page() == "List" {
                        b.list(u)
                    } else {
                        b.record(u)
                    }
                }
            }
        }
        if b.next.is_some_and(|at| Instant::now() < at) {
            return;
        }
        let (tx, rx) = mpsc::channel();
        b.pending = Some(rx);
        b.next = Some(Instant::now() + Duration::from_secs(3));
        let service = self.local.clone();
        self.rt.spawn(async move {
            let _ = tx.send(client::playground::request(&service, Request::State).await);
        });
    }
    pub(super) fn take_request(&mut self, u: &AppWindow, request: Request) {
        self.book.pending = None;
        self.book.next = None;
        let service = self.local.clone();
        self.job(u, async move {
            Ok(Update::Play(
                client::playground::request(&service, request).await,
            ))
        });
    }
    pub(super) fn recorded(&mut self, u: &AppWindow, data: Vec<u8>) {
        self.book.recording = Some(data.clone());
        self.take_request(u, Request::Record(data));
    }
    fn leave_book(&mut self, u: &AppWindow) {
        self.player = None;
        self.book = Default::default();
        let p = u.global::<Takes>();
        p.set_page("".into());
        p.set_retry(false);
        p.set_text("".into());
        p.set_name("".into());
        p.set_send_label("".into());
        p.set_right("".into());
        p.set_note("".into());
    }
    pub(super) fn take_reply(&mut self, u: &AppWindow, r: Result<Reply>) -> Result<()> {
        let p = u.global::<Takes>();
        let b = &mut self.book;
        match r {
            Err(e) => {
                if p.get_page().is_empty() {
                    panel(
                        u,
                        "Playground",
                        &e.to_string(),
                        "",
                        &[
                            "Local engine",
                            "Owner playground",
                            "Open Playground",
                            "Close",
                        ],
                    );
                } else {
                    p.set_retry(b.recording.is_some());
                    return Err(e);
                }
            }
            Ok(Reply::Sent(v)) => {
                p.set_send_label("".into());
                b.contributor = false;
                b.record(u);
                u.info(format!("Sent {} · {} left", v["sent"], v["left"]).into());
                self.take_request(u, Request::State);
            }
            Ok(Reply::State(mut v)) => {
                let items: Vec<Take> = serde_json::from_value(v["items"].take())?;
                if let Some(data) = &b.recording {
                    // An interrupted upload can still have created a pending take.
                    if let Some(i) = items.iter().position(|t| {
                        t.status == "pending" && !b.items.iter().any(|old| old.n == t.n)
                    }) {
                        b.recording = None;
                        p.set_retry(false);
                        b.items = items;
                        return b.open(u, i, false);
                    }
                    let data = data.clone();
                    self.take_request(u, Request::Record(data));
                    return Ok(());
                }
                b.items = items;
                b.goal = v["goal"].as_u64().context("Missing Playground goal")? as usize;
                b.contributor = b.goal == 0 && v["can_send"] == true && v["demo"] == false;
                p.set_name(v["name"].as_str().unwrap_or("").into());
                p.set_idea(v["idea"].as_str().unwrap_or("").into());
                close(u);
                if let Some(i) = b.items.iter().rposition(|t| t.status == "pending") {
                    b.open(u, i, false)?
                } else {
                    b.record(u)
                }
            }
            Ok(Reply::Recorded(v)) => {
                p.set_retry(true);
                let take: Take = serde_json::from_value(v)?;
                b.recording = None;
                p.set_retry(false);
                b.items.push(take);
                b.open(u, b.items.len() - 1, false)?;
            }
            Ok(Reply::Reviewed(v)) => {
                let take: Take = serde_json::from_value(v)?;
                ensure!(take.n == b.items[b.index].n, "Unexpected take");
                b.items[b.index] = take;
                self.player = None;
                if b.from_list { b.list(u) } else { b.record(u) }
            }
            Ok(Reply::Removed(n)) => {
                b.items.retain(|t| t.n != n);
                self.player = None;
                b.record(u);
            }
            Ok(Reply::Audio(bytes)) => self.player = Some(audio::play(bytes)?),
            Ok(Reply::Idea(idea)) => p.set_idea(idea.into()),
        }
        Ok(())
    }
    pub(super) fn play_action(&mut self, u: &AppWindow, c: &str, i: usize) -> Result<()> {
        if u.get_busy() || u.get_recording() {
            return Ok(());
        }
        let p = u.global::<Takes>();
        let b = &mut self.book;
        let page = p.get_page();
        let take = || b.items[b.index].n;
        match c {
            "Back" => match page.as_str() {
                "Mark" | "Delete" | "Toss" => b.review(u),
                "List" => b.record(u),
                "Review" => {
                    self.player = None;
                    b.list(u)
                }
                "Discard" | "Send" => b.record(u),
                _ if b.recording.is_some() => p.set_page("Discard".into()),
                _ => self.leave_book(u),
            },
            "Ask send" if b.contributor && !p.get_send_label().is_empty() => {
                p.set_page("Send".into())
            }
            "Send" if b.contributor && page == "Send" && !p.get_send_label().is_empty() => {
                let name = p.get_name().trim().to_string();
                ensure!(
                    (1..=40).contains(&name.chars().count()),
                    "Give a name, up to 40 letters (any name will do)"
                );
                self.take_request(u, Request::Send(name))
            }
            "Discard" => self.leave_book(u),
            "Idea" => self.take_request(u, Request::Idea),
            "Retry" => self.take_request(u, Request::State),
            "List" => b.list(u),
            "Open" => {
                b.pending = None;
                b.next = None;
                b.open(u, i, true)?
            }
            "Word" => {
                if let Some(j) = b.marks.iter().position(|m| (m.start..m.end).contains(&i)) {
                    let m = &b.marks[j];
                    b.edit(u, m.start, m.end, Some(j))
                } else {
                    b.edit(u, i, i + 1, None)
                }
            }
            "Mark" => {
                let m = &b.marks[i];
                b.edit(u, m.start, m.end, Some(i))
            }
            "Before" | "After" => {
                let at = if c == "Before" { b.span.0 } else { b.span.1 };
                let j = b.marks.iter().position(|m| m.start == at && m.end == at);
                b.edit(u, at, at, j);
            }
            "Extend" => {
                let (start, end) = b.span;
                ensure!(
                    end < words(&b.items[b.index].draft).len(),
                    "End of the draft"
                );
                b.span.1 += 1;
                p.set_heard(words(&b.items[b.index].draft)[start..=end].join(" ").into());
            }
            "Unmark" => {
                if let Some(j) = b.editing {
                    b.marks.remove(j);
                }
                b.review(u)
            }
            "Apply" => b.save_mark(u)?,
            "Type" => {
                if !p.get_typed() && p.get_text().is_empty() {
                    p.set_text(p.get_corrected());
                }
                p.set_typed(!p.get_typed())
            }
            "Listen" => {
                let n = take();
                self.take_request(u, Request::Audio(n))
            }
            "Delete" | "Toss" => p.set_page(c.into()),
            "Remove" => {
                let n = take();
                let tag = b.items[b.index].revision();
                self.take_request(u, Request::Remove(n, tag))
            }
            "Save" | "Confirm toss" => {
                let n = take();
                let typed = p.get_typed().then(|| p.get_text().to_string());
                let review = Review {
                    marks: b.marks.clone(),
                    typed,
                    toss: c == "Confirm toss",
                };
                let tag = b.items[b.index].revision();
                self.take_request(u, Request::Review(n, tag, serde_json::to_value(review)?))
            }
            _ => {}
        }
        Ok(())
    }
}
