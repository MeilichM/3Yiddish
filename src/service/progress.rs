//! Opt-in progress frames for the local TUI. Standard API responses stay unchanged.
use super::{Result, Value, json};
use axum::{
    body::Body,
    http::{HeaderMap, header},
    response::{IntoResponse, Response},
};
use tokio::sync::mpsc;

pub(crate) type Feed = mpsc::Sender<String>;
pub(super) fn requested(headers: &HeaderMap) -> bool {
    headers
        .get(header::ACCEPT)
        .is_some_and(|v| v == "application/x-ndjson")
}
pub(crate) fn partial(tx: &Feed, text: &str) {
    // A preview supersedes earlier previews. Never stall inference on a slow display.
    let _ = tx.try_send(format!("{}\n", json!({"preview":text})));
}
pub(crate) fn response<F: Future<Output = Result<Value>> + Send + 'static>(
    work: impl FnOnce(Feed) -> F,
) -> Response {
    let (tx, rx) = mpsc::channel(4);
    let task = work(tx.clone());
    tokio::spawn(async move {
        let frame = match task.await {
            Ok(result) => json!({"result":result}),
            Err(error) => json!({"error":error.1,"status":error.0.as_u16()}),
        };
        let _ = tx.send(format!("{frame}\n")).await;
    });
    let stream = futures_util::stream::unfold(rx, |mut rx| async move {
        rx.recv()
            .await
            .map(|line| (Ok::<_, std::convert::Infallible>(line), rx))
    });
    (
        [(header::CONTENT_TYPE, "application/x-ndjson")],
        Body::from_stream(stream),
    )
        .into_response()
}
