//! Local controller only. The CLI service owns the recordings and review store.
use crate::LocalService;
use anyhow::Result;
use serde_json::Value;

pub fn revision(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    use std::fmt::Write;
    let mut tag = String::from("\"");
    for byte in Sha256::digest(data) {
        write!(tag, "{byte:02x}").unwrap();
    }
    tag.push('"');
    tag
}

pub enum Request {
    State,
    Send(String),
    Idea,
    Record(Vec<u8>),
    Review(u32, String, Value),
    Remove(u32, String),
    Audio(u32),
}

pub enum Reply {
    State(Value),
    Sent(Value),
    Idea(String),
    Recorded(Value),
    Reviewed(Value),
    Removed(u32),
    Audio(Vec<u8>),
}

pub async fn request(service: &LocalService, mut action: Request) -> Result<Reply> {
    let base = format!("{}/playground", service.base);
    let client = &service.client;
    let req = match action {
        Request::Send(ref name) => client
            .post(format!("{base}/send"))
            .timeout(std::time::Duration::from_secs(660))
            .json(&serde_json::json!({"name":name})),
        Request::State => client.get(format!("{base}/state")),
        Request::Idea => client.post(format!("{base}/idea")),
        Request::Record(ref mut data) => client
            .post(format!("{base}/takes"))
            .header("content-type", "audio/wav")
            .body(std::mem::take(data)),
        Request::Review(n, ref tag, ref review) => client
            .post(format!("{base}/takes/{n}"))
            .header("if-match", tag)
            .json(review),
        Request::Remove(n, ref tag) => client
            .delete(format!("{base}/takes/{n}"))
            .header("if-match", tag),
        Request::Audio(n) => client.get(format!("{base}/audio/{n}")),
    };
    let response = LocalService::execute(req).await?;
    Ok(match action {
        Request::Send(_) => Reply::Sent(response.json().await?),
        Request::State => Reply::State(response.json().await?),
        Request::Idea => Reply::Idea(crate::field(&response.json().await?, "idea")?.to_owned()),
        Request::Record(_) => Reply::Recorded(response.json().await?),
        Request::Review(..) => Reply::Reviewed(response.json().await?),
        Request::Remove(n, _) => Reply::Removed(n),
        Request::Audio(_) => Reply::Audio(response.bytes().await?.to_vec()),
    })
}
