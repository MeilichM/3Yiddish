//! Relay the shared local client's latest preview without building up a second queue.
use super::{Result, Update, Value, mpsc};
use three_yiddish_client::PreviewFeed;

pub(super) async fn relay(
    request: impl Future<Output = Result<Value>>,
    feed: PreviewFeed,
    tx: &mpsc::UnboundedSender<Update>,
) -> Result<Value> {
    let mut tick = tokio::time::interval(std::time::Duration::from_millis(40));
    tokio::pin!(request);
    loop {
        tokio::select! {
            reply=&mut request=>return reply,
            _=tick.tick()=>if let Some(text)=feed.take(){let _=tx.send(Update::Preview(text));},
        }
    }
}

/// Reveal only newly arrived graphemes over a few redraws. The final answer
/// replaces this view immediately and is always stored in full.
#[derive(Default)]
pub(super) struct Preview {
    text: String,
    first: usize,
    since: Option<std::time::Instant>,
}
impl Preview {
    pub fn push(&mut self, text: String) {
        let shown = self.visible();
        self.first = if text.starts_with(shown) {
            shown.len()
        } else {
            0
        };
        self.text = text;
        self.since = Some(std::time::Instant::now());
    }
    pub fn visible(&self) -> &str {
        use unicode_segmentation::UnicodeSegmentation;
        let Some(start) = self.since else {
            return &self.text;
        };
        let step = start.elapsed().as_millis() / 50 + 1;
        if step >= 4 {
            return &self.text;
        }
        let added = &self.text[self.first..];
        let count = added.graphemes(true).count();
        let shown = (count * usize::try_from(step).unwrap_or(4)).div_ceil(4);
        let end = added
            .grapheme_indices(true)
            .nth(shown)
            .map_or(self.text.len(), |(i, _)| self.first + i);
        &self.text[..end]
    }
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}
/// Each submission has its own reply channel. Dropping the receiver cancels
/// the pending request and discards queued previews, even across rapid retries.
pub(super) struct Pending {
    replies: tokio::sync::mpsc::UnboundedReceiver<super::Update>,
    index: usize,
    owned: bool,
    pub started: std::time::Instant,
}

impl Pending {
    pub fn start(s: &mut super::Screen, path: std::path::PathBuf, owned: bool) -> super::Job {
        let (send, replies) = tokio::sync::mpsc::unbounded_channel();
        s.pending = Some(Self {
            replies,
            index: s.plain_log.len() - 1,
            owned,
            started: std::time::Instant::now(),
        });
        super::Job::Transcribe(path, send)
    }

    pub fn next(&mut self) -> Option<super::Update> {
        use tokio::sync::mpsc::error::TryRecvError;
        match self.replies.try_recv() {
            Ok(update) => Some(update),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                Some(super::Update::Done(Err("Transcription interrupted".into())))
            }
        }
    }

    pub fn cancel(s: &mut super::Screen) {
        let Some(job) = s.pending.take() else { return };
        s.busy = false;
        s.preview.clear();
        s.notice = "Cancelled · Audio kept".into();
        if s.attachment.is_none()
            && job.index + 1 == s.plain_log.len()
            && let Some(voice) = s.voices.remove(&job.index)
        {
            s.plain_log.pop();
            s.attachment = Some(voice.path.clone());
            s.own_take = job.owned;
            s.voices.insert(super::review::PREVIEW, voice);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, routing::post};
    #[tokio::test]
    async fn preview_precedes_completion_and_legacy_json_still_works() {
        let gate = std::sync::Arc::new(tokio::sync::Notify::new());
        let wait = gate.clone();
        let router = Router::new()
            .route(
                "/v1/audio/transcriptions",
                post(move || async move {
                    crate::service::progress::response(|tx| async move {
                        crate::service::progress::partial(&tx, "גוט");
                        wait.notified().await;
                        Ok(serde_json::json!({"text":"גוט מארגן"}))
                    })
                }),
            )
            .route(
                "/old/v1/audio/transcriptions",
                post(|| async { axum::Json(serde_json::json!({"text":"old"})) }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let client = reqwest::Client::new();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let request = super::super::transcribe_wav(&client, &url, vec![1], Some(&tx));
        let first = async {
            assert!(matches!(rx.recv().await,Some(Update::Preview(s)) if s=="גוט"));
            gate.notify_one();
        };
        let (answer, ()) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            tokio::join!(request, first)
        })
        .await
        .unwrap();
        assert_eq!(answer.unwrap()["text"], "גוט מארגן");
        assert_eq!(
            super::super::transcribe_wav(&client, &format!("{url}/old"), vec![1], Some(&tx))
                .await
                .unwrap()["text"],
            "old"
        );
        server.abort();
    }
}
