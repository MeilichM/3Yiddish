//! Only synthetic data and a private, single-item queue. No batch is due.
use axum::{
    Json, Router,
    routing::{get, post},
};
use serde_json::json;
use std::{fs, time::Duration};
use three_yiddish_client::{
    LocalService,
    companion::{Companion, local_transcript},
};

#[tokio::test]
async fn terminal_consent_does_not_include_the_app() {
    let home = std::env::temp_dir().join(format!("3y-share-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&home).unwrap();
    let helper = Companion::new(env!("CARGO_BIN_EXE_3yiddish").into(), Some(home.clone())).unwrap();
    let share = |action: &str| {
        let output = helper.command().args(["share", action]).output().unwrap();
        assert!(output.status.success());
        String::from_utf8(output.stdout).unwrap()
    };
    let queue = three_yiddish::share::Queue::at(home.join("state/share-queue"));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let service = LocalService::new(
        reqwest::Client::builder().no_proxy().build().unwrap(),
        &format!("http://{}", listener.local_addr().unwrap()),
    );
    let app = Router::new()
        .route(
            "/v1/audio/transcriptions",
            post(|| async { Json(json!({"text":"אַ גוטן", "model":"synthetic"})) }),
        )
        .route(
            "/v1/status",
            get(|| async { Json(json!({"compute":{"mode":"cpu"}})) }),
        );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let audio = three_yiddish::asr::wav(&vec![0.0; 1600]).unwrap();
    let run = || {
        local_transcript(
            Some(helper.clone()),
            &service,
            "private.wav",
            audio.clone(),
            false,
        )
    };
    assert!(share("--app-ready").is_empty());
    share("on");
    assert!(share("--app-ready").is_empty());
    run().await.unwrap();
    assert!(queue.items().is_empty());
    assert!(share("include-app").contains("Local app sharing: on"));
    run().await.unwrap();
    for _ in 0..100 {
        if !queue.items().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    let items = queue.items();
    assert_eq!(items.len(), 1);
    assert_eq!(fs::read(&items[0].audio).unwrap(), audio);
    let facts = &items[0].facts;
    assert_eq!(facts["text"], "אַ גוטן");
    assert_eq!(facts["engine"], "cpu");
    assert_eq!(facts["seconds"], 0.1);
    assert!(!facts.to_string().contains("private.wav"));
    fs::write(home.join("state/playground-on"), "").unwrap();
    assert!(share("--app-ready").is_empty());
    share("off");
    assert!(queue.items().is_empty());
    server.abort();
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn playground_enrollment_respects_later_opt_out_and_owner_mode() {
    let home = std::env::temp_dir().join(format!("3y-enroll-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&home).unwrap();
    let helper = Companion::new(env!("CARGO_BIN_EXE_3yiddish").into(), Some(home.clone())).unwrap();
    let run = |args: [&str; 2]| {
        let result = helper.command().args(args).output().unwrap();
        assert!(result.status.success());
        String::from_utf8(result.stdout).unwrap().trim().to_owned()
    };
    let answer = home.join("state/share");
    let accepted = home.join("state/contribute-accepted");
    let owner = home.join("state/playground-on");
    assert_eq!(run(["playground", "enrollment"]), "required-2");
    assert!(!answer.exists() && !accepted.exists());
    fs::write(&owner, "").unwrap();
    assert_eq!(run(["playground", "accept-v2"]), "ready");
    assert!(!answer.exists() && !accepted.exists());
    fs::remove_file(owner).unwrap();
    assert_eq!(run(["playground", "accept-v2"]), "ready");
    assert_eq!(fs::read_to_string(&answer).unwrap().trim(), "yes");
    assert_eq!(fs::read_to_string(&accepted).unwrap(), "2");
    run(["share", "off"]);
    assert_eq!(run(["playground", "enrollment"]), "ready");
    assert_eq!(run(["playground", "accept-v2"]), "ready");
    assert_eq!(fs::read_to_string(&answer).unwrap().trim(), "no");
    fs::remove_dir_all(home).unwrap();
}
