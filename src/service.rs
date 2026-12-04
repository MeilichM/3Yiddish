use crate::asr::Compute;
use crate::config::Config;
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Multipart, Request, State},
    http::{StatusCode, header::AUTHORIZATION},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::sync::Semaphore;

const MAX_TEXT: usize = 16_000;
const MAX_AUDIO: usize = 25 * 1024 * 1024;
/// The installed model's version and its loaded engine.
type LoadedEngine = (String, Arc<crate::asr::Engine>);
#[derive(Clone)]
pub struct App {
    pub(crate) config: Config,
    pub(crate) phone: crate::phone::PairHub,
    client: reqwest::Client,
    token: Option<String>,
    pub(crate) permits: Arc<Semaphore>,
    /// In-process Transcribe engine for the installed model (version, engine); reloaded when
    /// the model store's current version changes.
    asr: Arc<std::sync::Mutex<Option<LoadedEngine>>>,
    /// The user's GPU/CPU choice (true = GPU), read once at startup and changed by
    /// `POST /v1/compute`.
    gpu_chosen: Arc<AtomicBool>,
    /// This binary has GPU support and the GPU has not failed during this run.
    gpu_ok: Arc<AtomicBool>,
    /// Where the choice is saved.
    compute_file: std::path::PathBuf,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ComputeRequest {
    mode: String,
}
#[derive(Debug)]
pub struct Error(StatusCode, String);
impl Error {
    fn bad(message: &str) -> Self {
        Self(StatusCode::BAD_REQUEST, message.into())
    }
    fn upstream(message: &str) -> Self {
        Self(StatusCode::BAD_GATEWAY, message.into())
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.0, self.1)
    }
}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        (
            self.0,
            Json(json!({"error":{"message":self.1,"type":"three_yiddish_error"}})),
        )
            .into_response()
    }
}
type Result<T> = std::result::Result<T, Error>;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpeechRequest {
    pub input: String,
    pub model: Option<String>,
    pub voice: Option<String>,
    pub response_format: Option<String>,
}
fn validate_text(text: &str) -> Result<()> {
    if text.trim().is_empty() || text.chars().count() > MAX_TEXT {
        return Err(Error::bad("Text must contain 1..16000 characters"));
    }
    Ok(())
}
impl App {
    /// The phone pairing, for the program that runs the service to close when it stops.
    pub fn phone_hub(&self) -> crate::phone::PairHub {
        self.phone.clone()
    }
    pub fn new(config: Config) -> anyhow::Result<Self> {
        let token = config.token()?;
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(config.timeout_seconds))
            .connect_timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        Ok(Self {
            config,
            phone: Default::default(),
            client,
            token,
            permits: Arc::new(Semaphore::new(4)),
            asr: Default::default(),
            gpu_chosen: Arc::new(AtomicBool::new(crate::asr::preferred() == Compute::Gpu)),
            gpu_ok: Arc::new(AtomicBool::new(crate::asr::gpu_usable())),
            compute_file: crate::paths::compute(),
        })
    }
    async fn speak(&self, input: SpeechRequest) -> Result<Response> {
        validate_text(&input.input)?;
        if input.input.chars().count() > 2000 {
            return Err(Error::bad("Speak input is limited to 2000 characters"));
        }
        let endpoint = self.config.speak.as_ref().ok_or_else(|| {
            Error(
                StatusCode::SERVICE_UNAVAILABLE,
                "Speak is not configured".into(),
            )
        })?;
        if endpoint.placeholder() {
            return Err(Error(
                StatusCode::SERVICE_UNAVAILABLE,
                "Speak model is a placeholder".into(),
            ));
        }
        if input.model.as_ref().is_some_and(|m| m != &endpoint.model) {
            return Err(Error::bad("Unknown Speak model"));
        }
        if input.voice.as_deref().unwrap_or("default") != "default"
            || input.response_format.as_deref().unwrap_or("wav") != "wav"
        {
            return Err(Error::bad(
                "This Speak model supports voice=default and response_format=wav",
            ));
        }
        let mut request=self.client.post(&endpoint.url).json(&json!({"model":endpoint.model,"input":input.input,"voice":"default","response_format":"wav"}));
        if let Some(key) = endpoint.key().map_err(|_| {
            Error(
                StatusCode::SERVICE_UNAVAILABLE,
                "Speak credential missing".into(),
            )
        })? {
            request = request.bearer_auth(key);
        }
        let mut response = request
            .send()
            .await
            .map_err(|_| Error::upstream("Speak endpoint could not be reached or timed out"))?;
        if !response.status().is_success() {
            if matches!(
                response.status(),
                StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY
            ) {
                let detail: Value = response.json().await.unwrap_or(Value::Null);
                let message = detail["detail"]
                    .as_str()
                    .unwrap_or("Speak rejected this text; check the input");
                return Err(Error::bad(&message.chars().take(240).collect::<String>()));
            }
            return Err(Error::upstream(&format!(
                "Speak endpoint returned HTTP {}",
                response.status().as_u16()
            )));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| Error::upstream("Could not read Speak audio"))?
        {
            if bytes.len() + chunk.len() > MAX_AUDIO {
                return Err(Error::upstream("Speak audio exceeds 25 MiB"));
            }
            bytes.extend_from_slice(&chunk);
        }
        if bytes.len() < 44 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
            return Err(Error::upstream("Speak returned invalid WAV audio"));
        }
        normalize_speech_volume(&mut bytes);
        Ok((
            [
                ("content-type", "audio/wav"),
                ("content-disposition", "attachment; filename=3yiddish.wav"),
            ],
            bytes,
        )
            .into_response())
    }

    /// What transcription runs on: the user's choice, or the CPU when the GPU is not usable.
    fn compute(&self) -> Compute {
        if self.gpu_chosen.load(Ordering::Relaxed) && self.gpu_ok.load(Ordering::Relaxed) {
            Compute::Gpu
        } else {
            Compute::Cpu
        }
    }

    fn compute_status(&self) -> Value {
        json!({"mode": self.compute().name(), "gpu_available": self.gpu_ok.load(Ordering::Relaxed)})
    }

    /// Switch between GPU and CPU and remember it. The loaded engine is only dropped here; the
    /// next transcription loads the new one, and one already running finishes on its own.
    fn set_compute(&self, mode: &str) -> Result<Value> {
        let compute =
            Compute::parse(mode).ok_or_else(|| Error::bad("mode must be \"gpu\" or \"cpu\""))?;
        if compute == Compute::Gpu && !self.gpu_ok.load(Ordering::Relaxed) {
            return Err(Error(
                StatusCode::CONFLICT,
                "No usable GPU on this computer; Transcribe stays on the CPU".into(),
            ));
        }
        crate::asr::remember_at(&self.compute_file, compute).map_err(|e| {
            Error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Cannot save the GPU/CPU choice: {e}"),
            )
        })?;
        self.gpu_chosen
            .store(compute == Compute::Gpu, Ordering::Relaxed);
        // Never wait for a model that is loading: `local_engine` also reloads on a mismatch.
        if let Ok(mut slot) = self.asr.try_lock()
            && slot.as_ref().is_some_and(|(_, e)| e.compute() != compute)
        {
            *slot = None;
        }
        Ok(self.compute_status())
    }

    /// The engine for the installed model, loading or reloading it when the version or the
    /// GPU/CPU choice changed.
    fn local_engine(
        &self,
    ) -> std::result::Result<Option<(String, Arc<crate::asr::Engine>)>, String> {
        let Some((version, model, vad)) = crate::model::current(&crate::paths::models()) else {
            return Ok(None);
        };
        let mut slot = self
            .asr
            .lock()
            .map_err(|_| "Transcribe engine poisoned".to_owned())?;
        let compute = self.compute();
        if slot
            .as_ref()
            .is_none_or(|(v, e)| *v != version || e.compute() != compute)
        {
            let engine = crate::asr::Engine::load(&model, vad.as_deref(), compute)
                .map_err(|e| e.to_string())?;
            if engine.compute() != compute {
                // The engine fell back to the CPU: stop offering the GPU for this run.
                self.gpu_ok.store(false, Ordering::Relaxed);
            }
            *slot = Some((version, Arc::new(engine)));
        }
        Ok(slot.clone())
    }

    /// Run the installed model on a recording: the answer, and the engine that ran it (read
    /// afterwards: a graphics card that fails moves the work to the CPU midway).
    async fn transcribe_on(
        &self,
        (version, engine): LoadedEngine,
        bytes: Vec<u8>,
    ) -> Result<(Value, &'static str)> {
        let gpu_ok = self.gpu_ok.clone();
        let (text, compute) = tokio::task::spawn_blocking(move || {
            let pcm = crate::asr::decode(bytes)?;
            let before = engine.compute();
            let text = engine.transcribe(&pcm);
            if engine.compute() != before {
                // First use failed on the GPU and the engine moved to the CPU.
                gpu_ok.store(false, Ordering::Relaxed);
            }
            text.map(|text| (text, engine.compute()))
        })
        .await
        .map_err(|_| Error::upstream("Transcribe engine crashed"))?
        .map_err(|e| Error::bad(&e.to_string()))?;
        Ok((
            json!({"text": text, "language": "yi", "model": format!("3Yiddish-Transcribe {version}")}),
            compute.name(),
        ))
    }

    /// The playground's draft: always our own installed model, even where a transcription
    /// endpoint is configured (that one answers only when no model is installed). Returns the
    /// text and what wrote it: `{"name": ..., "engine": "gpu" | "cpu" | "endpoint"}`.
    pub(crate) async fn draft(&self, bytes: Vec<u8>) -> Result<(String, Value)> {
        let (answer, engine) = match self
            .local_engine()
            .map_err(|e| Error(StatusCode::SERVICE_UNAVAILABLE, e))?
        {
            Some(loaded) => self.transcribe_on(loaded, bytes).await?,
            None => (self.transcribe(bytes).await?, "endpoint"),
        };
        Ok((
            answer["text"].as_str().unwrap_or_default().to_owned(),
            json!({"name": answer["model"], "engine": engine}),
        ))
    }

    pub(crate) async fn transcribe(&self, bytes: Vec<u8>) -> Result<Value> {
        if bytes.is_empty() || bytes.len() > MAX_AUDIO {
            return Err(Error::bad("Audio must contain 1 byte..25 MiB"));
        }
        // A configured transcription endpoint wins; otherwise the installed model runs in-process.
        if self.config.transcribe.is_none()
            && let Some(loaded) = self
                .local_engine()
                .map_err(|e| Error(StatusCode::SERVICE_UNAVAILABLE, e))?
        {
            return Ok(self.transcribe_on(loaded, bytes).await?.0);
        }
        let endpoint = self.config.transcribe.as_ref().ok_or_else(|| {
            Error(
                StatusCode::SERVICE_UNAVAILABLE,
                "No Transcribe model yet: click the arrow at the top of the app, or run `3yiddish model pull`"
                    .into(),
            )
        })?;
        if endpoint.placeholder() {
            return Err(Error(
                StatusCode::SERVICE_UNAVAILABLE,
                "Transcribe model is a placeholder".into(),
            ));
        }
        let part = reqwest::multipart::Part::bytes(bytes)
            .file_name("recording.wav")
            .mime_str("application/octet-stream")
            .map_err(|_| Error::bad("Invalid audio"))?;
        let form = reqwest::multipart::Form::new()
            .part("file", part)
            .text("model", endpoint.model.clone())
            .text("language", "yi");
        let mut request = self.client.post(&endpoint.url).multipart(form);
        if let Some(key) = endpoint.key().map_err(|_| {
            Error(
                StatusCode::SERVICE_UNAVAILABLE,
                "ASR credential missing".into(),
            )
        })? {
            request = request.bearer_auth(key);
        }
        let response = request
            .send()
            .await
            .map_err(|_| Error::upstream("ASR endpoint could not be reached or timed out"))?;
        if !response.status().is_success() {
            return Err(Error::upstream(&format!(
                "ASR endpoint returned HTTP {}",
                response.status().as_u16()
            )));
        }
        // The provider response is bounded before deserialization.
        let mut response = response;
        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| Error::upstream("Could not read ASR response"))?
        {
            if body.len() + chunk.len() > 1024 * 1024 {
                return Err(Error::upstream("ASR response exceeds limit"));
            }
            body.extend_from_slice(&chunk);
        }
        let result: Value = serde_json::from_slice(&body)
            .map_err(|_| Error::upstream("ASR returned invalid JSON"))?;
        let text = result
            .get("text")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::upstream("ASR returned no transcript"))?;
        Ok(json!({"text":text,"language":"yi","model":endpoint.model}))
    }
}
// Raise quiet PCM16 speech without clipping, changing timing, or amplifying silence.
fn normalize_speech_volume(bytes: &mut [u8]) {
    let mut offset = 12usize;
    let mut pcm16 = false;
    let mut data = None;
    while offset + 8 <= bytes.len() {
        let size = u32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap()) as usize;
        let start = offset + 8;
        let Some(end) = start.checked_add(size).filter(|end| *end <= bytes.len()) else {
            return;
        };
        match &bytes[offset..offset + 4] {
            b"fmt " if size >= 16 => {
                pcm16 = bytes[start..start + 2] == 1u16.to_le_bytes()
                    && bytes[start + 14..start + 16] == 16u16.to_le_bytes();
            }
            b"data" => data = Some(start..end),
            _ => {}
        }
        offset = end + (size & 1);
    }
    if !pcm16 {
        return;
    }
    let Some(range) = data else {
        return;
    };
    let samples = &mut bytes[range];
    let peak = samples
        .as_chunks::<2>()
        .0
        .iter()
        .map(|s| i32::from(i16::from_le_bytes([s[0], s[1]])).abs())
        .max()
        .unwrap_or(0);
    if peak == 0 || peak >= 22936 {
        return;
    }
    let gain = (22936.0 / f64::from(peak)).min(32.0);
    for sample in samples.as_chunks_mut::<2>().0 {
        let value = f64::from(i16::from_le_bytes([sample[0], sample[1]]));
        let adjusted = (value * gain).round().clamp(-32768.0, 32767.0) as i16;
        sample.copy_from_slice(&adjusted.to_le_bytes());
    }
}
async fn protect(State(app): State<App>, request: Request, next: Next) -> Response {
    if let Some(expected) = &app.token {
        let given = request
            .headers()
            .get(AUTHORIZATION)
            .and_then(|h| h.to_str().ok())
            .and_then(|s| s.strip_prefix("Bearer "));
        if given != Some(expected.as_str()) {
            return Error(StatusCode::UNAUTHORIZED, "Service token required".into())
                .into_response();
        }
    }
    let Ok(_permit) = app.permits.clone().try_acquire_owned() else {
        return Error(
            StatusCode::TOO_MANY_REQUESTS,
            "Service is busy; retry later".into(),
        )
        .into_response();
    };
    next.run(request).await
}
async fn audio(mut multipart: Multipart) -> Result<(Vec<u8>, Option<String>)> {
    let mut file = None;
    let mut model = None;
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|_| Error::bad("Invalid multipart upload"))?
    {
        match field.name() {
            Some("file") => {
                if file.is_some() {
                    return Err(Error::bad("Supply exactly one audio file"));
                }
                file = Some(
                    field
                        .bytes()
                        .await
                        .map_err(|_| Error::bad("Cannot read audio upload"))?
                        .to_vec(),
                );
            }
            Some("model") => {
                model = Some(
                    field
                        .text()
                        .await
                        .map_err(|_| Error::bad("Invalid model alias"))?,
                );
            }
            Some("language") => {
                if field
                    .text()
                    .await
                    .map_err(|_| Error::bad("Invalid language"))?
                    != "yi"
                {
                    return Err(Error::bad("Only language=yi is supported"));
                }
            }
            _ => return Err(Error::bad("Unknown multipart field")),
        }
    }
    Ok((file.ok_or_else(|| Error::bad("Missing file field"))?, model))
}
pub fn router(app: App) -> Router {
    let protected = Router::new()
        .route("/v1/status",get(|State(app):State<App>|async move {Json(json!({
            "name":"3Yiddish", "version":env!("CARGO_PKG_VERSION"),
            "components":{
                "transcribe":{"status":match &app.config.transcribe{Some(e) if e.placeholder()=>"placeholder",Some(_)=>"configured-not-probed",None=>"not-configured"}},
                "speak":{"status":match &app.config.speak{Some(e) if e.placeholder()=>"placeholder",Some(_)=>"configured-not-probed",None=>"not-configured"}}
            },
            "compute":app.compute_status(),
            "model_fetching":"explicit-hf-helper","inference":"local-only"
        }))}))
        .route("/v1/compute",post(|State(app):State<App>,Json(input):Json<ComputeRequest>|async move {app.set_compute(&input.mode).map(Json)}))
        .route("/v1/audio/speech",post(|State(app):State<App>,Json(input):Json<SpeechRequest>|async move {app.speak(input).await}))
        .route("/v1/audio/transcriptions",post(|State(app):State<App>,form:Multipart|async move {let(bytes,_)=audio(form).await?;app.transcribe(bytes).await.map(Json)}))
        .merge(crate::phone::controller(app.clone()))
        .route_layer(middleware::from_fn_with_state(app.clone(),protect));
    Router::new()
        .route(
            "/healthz",
            get(|| async {
                Json(json!({"status":"ok","service":"3Yiddish","backends_verified":false}))
            }),
        )
        .merge(protected)
        .layer(DefaultBodyLimit::max(MAX_AUDIO + 64 * 1024))
        .with_state(app)
}

#[cfg(test)]
mod authorization_tests {
    use super::*;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    #[test]
    fn speech_volume_boost_preserves_headers_silence_and_loud_audio() {
        fn wav(sample: i16) -> Vec<u8> {
            let mut bytes = b"RIFF".to_vec();
            bytes.extend_from_slice(&40u32.to_le_bytes());
            bytes.extend_from_slice(b"WAVEfmt ");
            bytes.extend_from_slice(&16u32.to_le_bytes());
            bytes.extend_from_slice(&1u16.to_le_bytes());
            bytes.extend_from_slice(&1u16.to_le_bytes());
            bytes.extend_from_slice(&16000u32.to_le_bytes());
            bytes.extend_from_slice(&32000u32.to_le_bytes());
            bytes.extend_from_slice(&2u16.to_le_bytes());
            bytes.extend_from_slice(&16u16.to_le_bytes());
            bytes.extend_from_slice(b"data");
            bytes.extend_from_slice(&4u32.to_le_bytes());
            bytes.extend_from_slice(&sample.to_le_bytes());
            bytes.extend_from_slice(&(-sample).to_le_bytes());
            bytes
        }
        let mut quiet = wav(800);
        let header = quiet[..44].to_vec();
        normalize_speech_volume(&mut quiet);
        assert_eq!(&quiet[..44], header);
        let raised = i16::from_le_bytes(quiet[44..46].try_into().unwrap());
        assert!((22000..=23000).contains(&raised));
        assert_eq!(
            i16::from_le_bytes(quiet[46..48].try_into().unwrap()),
            -raised
        );
        for sample in [0, 30000] {
            let mut bytes = wav(sample);
            let original = bytes.clone();
            normalize_speech_volume(&mut bytes);
            assert_eq!(bytes, original);
        }
        let mut malformed = wav(800);
        malformed[40..44].copy_from_slice(&u32::MAX.to_le_bytes());
        let original = malformed.clone();
        normalize_speech_volume(&mut malformed);
        assert_eq!(malformed, original);
    }

    /// A fresh-install app whose GPU/CPU choice lives in a temporary file, with the GPU
    /// present or not as the test says (whatever this binary was built with).
    fn compute_app(gpu: bool) -> (App, std::path::PathBuf) {
        let cfg =
            Config::load_or_default(std::path::Path::new("/nonexistent/config.toml")).unwrap();
        let mut app = App::new(cfg).unwrap();
        let dir = std::env::temp_dir().join(format!("3y-service-{}", uuid::Uuid::new_v4()));
        app.compute_file = dir.join("state").join("compute");
        app.gpu_ok = Arc::new(AtomicBool::new(gpu));
        app.gpu_chosen = Arc::new(AtomicBool::new(gpu));
        (app, dir)
    }

    async fn call(router: &Router, request: Request) -> (StatusCode, Value) {
        let response = router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    fn set_compute(body: &str) -> Request {
        Request::builder()
            .method("POST")
            .uri("/v1/compute")
            .header("content-type", "application/json")
            .body(axum::body::Body::from(body.to_owned()))
            .unwrap()
    }

    fn status() -> Request {
        Request::builder()
            .uri("/v1/status")
            .body(axum::body::Body::empty())
            .unwrap()
    }

    #[tokio::test]
    async fn compute_switches_and_is_remembered() {
        let (app, dir) = compute_app(true);
        let file = app.compute_file.clone();
        let router = router(app);
        let (code, body) = call(&router, status()).await;
        assert_eq!(code, StatusCode::OK);
        assert_eq!(
            body["compute"],
            json!({"mode": "gpu", "gpu_available": true})
        );
        assert!(!file.exists(), "automatic until the user chooses");

        let (code, body) = call(&router, set_compute(r#"{"mode":"cpu"}"#)).await;
        assert_eq!(code, StatusCode::OK);
        assert_eq!(body, json!({"mode": "cpu", "gpu_available": true}));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "cpu");
        let (_, body) = call(&router, status()).await;
        assert_eq!(body["compute"]["mode"], "cpu");

        let (code, body) = call(&router, set_compute(r#"{"mode":"gpu"}"#)).await;
        assert_eq!(code, StatusCode::OK);
        assert_eq!(body, json!({"mode": "gpu", "gpu_available": true}));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "gpu");

        let (code, body) = call(&router, set_compute(r#"{"mode":"fast"}"#)).await;
        assert_eq!(code, StatusCode::BAD_REQUEST);
        assert_eq!(body["error"]["type"], "three_yiddish_error");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "gpu");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn compute_refuses_gpu_when_there_is_none() {
        let (app, dir) = compute_app(false);
        let file = app.compute_file.clone();
        let router = router(app);
        let (_, body) = call(&router, status()).await;
        assert_eq!(
            body["compute"],
            json!({"mode": "cpu", "gpu_available": false})
        );
        let (code, body) = call(&router, set_compute(r#"{"mode":"gpu"}"#)).await;
        assert_eq!(code, StatusCode::CONFLICT);
        assert_eq!(body["error"]["type"], "three_yiddish_error");
        assert!(body["error"]["message"].as_str().unwrap().contains("GPU"));
        assert!(!file.exists(), "a refused choice is not saved");
        let (code, body) = call(&router, set_compute(r#"{"mode":"cpu"}"#)).await;
        assert_eq!(code, StatusCode::OK);
        assert_eq!(body, json!({"mode": "cpu", "gpu_available": false}));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "cpu");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn compute_falls_back_for_the_run_without_saving() {
        // What `local_engine` and `transcribe` do when the engine reports a GPU failure.
        let (app, dir) = compute_app(true);
        let file = app.compute_file.clone();
        app.gpu_ok.store(false, Ordering::Relaxed);
        let router = router(app);
        let (_, body) = call(&router, status()).await;
        assert_eq!(
            body["compute"],
            json!({"mode": "cpu", "gpu_available": false})
        );
        assert!(!file.exists(), "the driver may be fixed by the next run");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn compute_route_requires_the_service_token() {
        let (mut app, _dir) = compute_app(true);
        app.token = Some("fixture-service-token-at-least-24-characters".into());
        let file = app.compute_file.clone();
        let (code, _) = call(&router(app), set_compute(r#"{"mode":"cpu"}"#)).await;
        assert_eq!(code, StatusCode::UNAUTHORIZED);
        assert!(!file.exists());
    }

    #[tokio::test]
    async fn private_endpoints_require_token_but_health_is_public() {
        // The built-in defaults, exactly what a fresh install runs with.
        let cfg =
            Config::load_or_default(std::path::Path::new("/nonexistent/config.toml")).unwrap();
        let mut app = App::new(cfg).unwrap();
        app.token = Some("fixture-service-token-at-least-24-characters".into());
        let router = router(app);
        let unauthorized = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/status")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unauthorized.status(), StatusCode::UNAUTHORIZED);
        let health = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/healthz")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(health.status(), StatusCode::OK);
        let authorized = router
            .oneshot(
                Request::builder()
                    .uri("/v1/status")
                    .header(
                        AUTHORIZATION,
                        "Bearer fixture-service-token-at-least-24-characters",
                    )
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(authorized.status(), StatusCode::OK);
        let body = authorized.into_body().collect().await.unwrap().to_bytes();
        let status: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(status["components"]["speak"]["status"], "not-configured");
    }
}
