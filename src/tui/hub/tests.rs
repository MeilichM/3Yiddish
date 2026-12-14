use super::*;
use ratatui::{Terminal, backend::TestBackend};

fn screen() -> Screen {
    let mut s = Screen::default();
    s.hub.enabled = true;
    s.hub.hosted = true;
    s
}

fn render(s: &mut Screen, w: u16, h: u16) -> (String, Vec<Hit>) {
    let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
    let mut hits = vec![];
    term.draw(|f| {
        hits = draw_plain(f, s);
        draw(s, f);
    })
    .unwrap();
    (super::super::tests::rendered_text(&term), hits)
}
fn press(s: &mut Screen, code: KeyCode) {
    input(s, Event::Key(KeyEvent::new(code, KeyModifiers::NONE)));
}

#[test]
fn hosted_start_and_signed_out_send_keep_local_service_asleep() {
    for (w, h) in [(24, 10), (39, 12), (40, 16), (86, 22), (150, 40)] {
        let mut s = screen();
        let (start, mut rx) = oneshot::channel();
        s.hub.local_start = Some(start);
        s.model_update = Some("first".into());
        s.input = "hello".into();
        let (ui, hits) = render(&mut s, w, h);
        assert!(
            !ui.contains("Hosted") && !ui.contains("Sign in") && !ui.contains("speech model"),
            "{ui}"
        );
        for a in [Click::Account, Click::Service] {
            let hit = hits.iter().find(|x| x.action == a).unwrap();
            assert!(hit.area.y <= 2 && hit.area.right() <= w);
        }
        submit(&mut s, None);
        assert!(!s.busy && s.hub.opened() && s.input == "hello");
        assert!(render(&mut s, w, h).0.contains("JTech"), "{w}");
        press(&mut s, KeyCode::Esc);
        assert!(rx.try_recv().is_err());
        choose(&mut s, Local);
        assert!(rx.try_recv().is_ok() && !s.hub.hosted);
        assert_eq!(s.input, "hello");
    }
}

#[test]
fn account_keeps_balance_off_header_and_requires_revoke_confirmation() {
    let mut s = screen();
    s.hub
        .apply(Reply::Balance("example".into(), 1234), false)
        .unwrap();
    let (header, _) = render(&mut s, 100, 24);
    assert!(!header.contains("@example") && !header.contains("credits"));
    choose(&mut s, Account);
    let (page, _) = render(&mut s, 100, 24);
    assert!(
        page.contains("credits")
            && page.contains("Credit history")
            && page.contains("Earn credits")
    );
    choose(&mut s, All);
    press(&mut s, KeyCode::Enter);
    assert!(s.hub.work.is_none() && s.hub.account.is_some());
    let items = commands(&s);
    for a in [Devices, Privacy, Job, Archive, Clip, Files, History, Logout] {
        assert!(items.iter().any(|(_, item)| *item == a));
    }
}

#[test]
fn route_tracks_payload_without_relabeling_a_draft() {
    let mut s = screen();
    s.hub.account = Some(("example".into(), Some(1)));
    choose(&mut s, Speech);
    assert_eq!(s.hub.operation(true), client::Operation::SpeechEnglish);
    assert_eq!(s.hub.operation(false), client::Operation::TextEnglish);
    choose(&mut s, Yiddish);
    assert_eq!(s.hub.operation(false), client::Operation::TextYiddish);
    assert_eq!(s.hub.operation(true), client::Operation::Transcribe);
    choose(&mut s, Private);
    s.attachment = Some("note.wav".into());
    choose(&mut s, Local);
    assert!(s.hub.hosted && s.hub.is_private());
}

#[tokio::test]
async fn cancelled_paid_request_remembers_only_the_job_and_preserves_the_take() {
    let mut s = screen();
    s.attachment = Some("take.wav".into());
    s.own_take = true;
    s.busy = true;
    let (tx, reply) = oneshot::channel();
    let (job, queued) = sync::channel();
    s.hub.submission = Some(Submission {
        started: std::time::Instant::now(),
        task: tokio::spawn(std::future::pending()),
        reply,
        queued,
        source: Source::Audio("take.wav".into()),
        private: true,
    });
    job.send("job1".into()).unwrap();
    cancel(&mut s);
    assert!(tx.send(Ok(json!({"text":"late"}))).is_err());
    assert_eq!(s.hub.job_id, "job1");
    assert!(s.own_take && !s.busy && s.plain_log.is_empty());
    assert_eq!(s.attachment.as_deref(), Some(Path::new("take.wav")));
    assert!(render(&mut s, 80, 24).0.contains("Check job status"));
    press(&mut s, KeyCode::Enter);
    assert_eq!(s.hub.panel.as_ref().unwrap().value(), "job1");
}

#[tokio::test]
async fn private_audio_is_not_in_either_saved_tab_or_bulk_export() {
    let mut s = screen();
    s.attachment = Some("private.wav".into());
    s.input = "typed draft".into();
    let p = Submission {
        started: std::time::Instant::now(),
        task: tokio::spawn(async {}),
        reply: oneshot::channel().1,
        queued: sync::channel().1,
        source: Source::Audio("private.wav".into()),
        private: true,
    };
    finish(&mut s, &p, json!({"text":"secret"})).unwrap();
    s.plain_log.push((false, "public".into()));
    s.tracks.insert(2, vec![]);
    assert_eq!(s.input, "typed draft");
    assert_eq!(
        sessions::format_export(&s, "txt", None).unwrap().trim(),
        "public"
    );
    for _ in 0..2 {
        let capture = Resume::capture(&s);
        let json = serde_json::to_string(&capture).unwrap();
        assert!(
            !json.contains("secret") && !json.contains("private.wav") && json.contains("public")
        );
        let tracks = if s.chat {
            capture.other_tracks
        } else {
            capture.tracks
        };
        assert!(tracks.contains_key(&0));
        switch_mode(&mut s);
    }
}

#[tokio::test]
async fn interrupted_login_cannot_apply_late_result() {
    let mut s = screen();
    let (tx, rx) = oneshot::channel::<()>();
    s.hub.panel = Some(Panel::new("Login", "Waiting"));
    s.hub.launch(
        async move {
            rx.await?;
            Ok(Reply::Balance("late".into(), 1))
        },
        true,
    );
    press(&mut s, KeyCode::Esc);
    let _ = tx.send(());
    tokio::task::yield_now().await;
    assert!(!poll(&mut s) && s.hub.account.is_none() && !s.hub.opened());
}

#[test]
fn signed_out_microphone_actions_keep_hosted_and_leave_mic_closed() {
    for action in 0..3 {
        let mut s = screen();
        match action {
            0 => super::super::reader::toggle(&mut s, false),
            1 => start_live(&mut s, false),
            _ => choose(&mut s, Dictate),
        }
        assert!(s.live.is_none() && s.recording.is_none() && s.hub.hosted);
        assert!(render(&mut s, 80, 24).0.contains("Sign in"));
    }
}

#[test]
fn chat_keeps_the_speech_route_and_drafts() {
    let mut s = screen();
    s.hub.account = Some(("example".into(), Some(1)));
    s.input = "draft".into();
    choose(&mut s, Speech);
    choose(&mut s, LocalChat);
    assert!(s.chat && s.hub.hosted && s.hub.speech);
    choose(&mut s, English);
    assert!(!s.chat && s.hub.hosted && !s.hub.speech);
    assert_eq!(s.input, "draft");
    choose(&mut s, Local);
    choose(&mut s, Yiddish);
    assert!(!s.hub.hosted);
    choose(&mut s, Speech);
    assert!(!s.hub.hosted && s.hub.opened());
    choose(&mut s, ConfirmSpeech);
    assert!(LiveHost::selected(&s).unwrap().english);
}

#[test]
fn dictated_text_stays_in_the_current_draft() {
    let mut s = screen();
    s.hub.hosted = false;
    s.busy = true;
    s.input = "existing".into();
    s.other_input = "other".into();
    let (tx, _) = mpsc::unbounded_channel();
    events::apply(&mut s, Update::Dictated(Ok("שלום".into())), &tx);
    assert_eq!(s.input, "existing שלום");
    assert_eq!(s.other_input, "other");
    assert!(s.plain_log.is_empty() && !s.busy);
}

#[test]
fn paid_failures_offer_recovery_and_never_resend() {
    let mut s = screen();
    s.hub.account = Some(("example".into(), Some(100)));
    s.hub.panel = Some(s.hub.failure(&client::PaidIssue::Credits.into()));
    assert!(render(&mut s, 80, 24).0.contains("Earn credits"));
    s.hub.panel = Some(
        s.hub.failure(
            &client::PaidIssue::Unconfirmed {
                job: Some("pending-1".into()),
                reason: "Offline".into(),
                sign_in: false,
            }
            .into(),
        ),
    );
    press(&mut s, KeyCode::Enter);
    assert_eq!(s.hub.panel.as_ref().unwrap().value(), "pending-1");
    s.hub.panel = Some(s.hub.failure(&client::PaidIssue::SignIn.into()));
    assert!(s.hub.account.is_none() && s.hub.account_icon().0 == "sign-in");
    assert!(!s.hub.submitting() && s.hub.work.is_none());
}

#[tokio::test]
async fn stopping_a_batch_completes_only_the_active_file() -> Result<()> {
    use axum::{Json, Router, routing::post};
    let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir(&dir)?;
    let path = dir.join("sample.wav");
    std::fs::write(&path, crate::asr::wav(&[0.; 800])?)?;
    let (send, mut received) = mpsc::unbounded_channel();
    let router = Router::new().route(
        "/v1/audio/transcriptions",
        post(move || async move {
            send.send(()).unwrap();
            Json(json!({"text":"first"}))
        }),
    );
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
    let mut s = screen();
    s.hub.hosted = false;
    s.hub.local_api = Some(client::LocalService::new(
        reqwest::Client::new(),
        &format!("http://{}", listener.local_addr()?),
    ));
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    choose(&mut s, Files);
    input(
        &mut s,
        Event::Paste(format!("{}\n{}", path.display(), path.display())),
    );
    press(&mut s, KeyCode::Enter);
    assert!(render(&mut s, 80, 24).0.contains("2 files"));
    assert!(!s.busy);
    choose(&mut s, StartFiles(true));
    cancel(&mut s);
    assert!(s.hub.batching());
    tokio::time::timeout(Duration::from_secs(5), async {
        while s.busy {
            tokio::task::yield_now().await;
            poll(&mut s);
        }
    })
    .await?;
    assert_eq!(s.plain_log.len(), 2, "{}", s.notice);
    assert_eq!(s.plain_log[1].1, "first");
    assert!(received.try_recv().is_ok() && received.try_recv().is_err());
    assert!(s.notice.contains("1 of 2") && Resume::capture(&s).plain_log.is_empty());
    server.abort();
    std::fs::remove_file(path)?;
    std::fs::remove_dir(dir)?;
    Ok(())
}

#[test]
fn unavailable_balance_does_not_prompt_for_another_login() {
    let mut s = screen();
    s.hub.apply(Reply::UnknownBalance, true).unwrap();
    assert_eq!(s.hub.account_icon().0, "profile");
    assert!(s.hub.summary().contains("unavailable"));
    assert!(commands(&s).iter().any(|(_, a)| *a == Logout));
}
#[test]
fn hosted_retry_requires_a_new_decision() {
    let mut s = screen();
    s.hub.account = Some(("tester".into(), Some(1)));
    retry(&mut s, 1);
    assert!(s.hub.opened() && !s.busy);
    choose(&mut s, Close);
    assert!(!s.hub.opened() && !s.hub.submitting());
}

#[test]
fn batch_paste_keeps_terminal_line_separators() {
    let mut panel = Panel::form("Batch", "", String::new(), "Review files", ReviewFiles);
    panel.input(Event::Paste("one.wav\rtwo.wav\r\nthree.wav".into()));
    assert_eq!(panel.value(), "one.wav\ntwo.wav\nthree.wav");
}

#[test]
fn service_badges_share_a_single_tab_stop() {
    let mut s = screen();
    s.hub.speech = true;
    s.hub.private = true;
    let (_, hits) = render(&mut s, 100, 24);
    s.focus = Some(Click::Service);
    crate::tui::navigation::advance(&mut s, &hits, false);
    assert_ne!(s.focus, Some(Click::Service));
}
