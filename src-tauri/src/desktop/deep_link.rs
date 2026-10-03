//! Narrow `hanamesh://` ingress owned by the desktop shell.
//!
//! Three hosts are answered — `bound` (OAuth/binding callback), `restart` (rc.13, asked for
//! by the HanaMesh market when a plugin change needs a DSH restart). Everything else is rejected and
//! logged as `HANAMESH_DEEP_LINK_REJECTED`; the shape fence (no credentials, no port, no path, no
//! fragment) is unchanged.
//!
//! Both are *OS-level* entries: another app, a browser, or `open hanamesh://restart`. A custom-scheme
//! navigation started **inside** the DSH iframe never reaches here — WKWebView does not hand it to the
//! OS — so the in-shell restart button speaks the inbound iframe postMessage bridge instead
//! (`{type:'hanamesh://restart'}`, handled in `src/layout/components/iframe.tsx`). Both paths end in
//! the same place: the frontend's `store.harness.restart()`, which is the shell's only restart chain
//! that also tears down and reloads the iframe (`workflow::restart` alone would leave the webview
//! pointing at the old generation, since nothing subscribes to `dsh-status-updated`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_deep_link::DeepLinkExt;

const BOUND_EVENT: &str = "hanamesh-bound";
const RESTART_EVENT: &str = "hanamesh-restart";
const MARKET_EVENT: &str = "hanamesh-market-status";
const MARKET_URL_MAX_BYTES: usize = 512;

#[derive(Clone, Debug, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketSnapshot {
    revision: u64,
    sequence: u64,
    package_name: Option<String>,
    status: String,
}

#[derive(Default)]
pub struct DeepLinkState {
    pending: AtomicBool,
    restart_pending: AtomicBool,
    market: Mutex<MarketSnapshot>,
    delivery_lock: tokio::sync::Mutex<()>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
enum DeepLinkAction {
    Bound,
    Restart,
    Market(String),
    MarketUnsupported,
}

fn package_name_valid(name: &str) -> bool {
    static PATTERN: OnceLock<regex::Regex> = OnceLock::new();
    PATTERN
        .get_or_init(|| {
            regex::Regex::new(r"^(?:@[a-z0-9][a-z0-9._-]*/)?[a-z0-9][a-z0-9._-]*$")
                .expect("fixed package regex")
        })
        .is_match(name)
}

fn valid_percent_encoding(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len()
                || !bytes[index + 1].is_ascii_hexdigit()
                || !bytes[index + 2].is_ascii_hexdigit()
            {
                return false;
            }
            index += 3;
        } else {
            index += 1;
        }
    }
    true
}

fn is_market_attempt(raw: &str) -> bool {
    url::Url::parse(raw)
        .ok()
        .and_then(|url| {
            url.host_str()
                .map(|host| host.eq_ignore_ascii_case("market"))
        })
        .unwrap_or_else(|| raw.starts_with("hanamesh://market"))
}

/// Bound/restart retain their frozen opaque-query shape; market has an exact single-key shape.
fn classify(raw: &str) -> Option<DeepLinkAction> {
    let url = url::Url::parse(raw).ok()?;
    if url.scheme() != "hanamesh"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.fragment().is_some()
        || !url.path().is_empty()
    {
        return None;
    }
    match url.host_str()? {
        "bound" => Some(DeepLinkAction::Bound),
        "restart" => Some(DeepLinkAction::Restart),
        "market" => {
            if raw.len() > MARKET_URL_MAX_BYTES || !raw.starts_with("hanamesh://market?") {
                return None;
            }
            let query = url.query()?;
            let encoded = query.strip_prefix("package=")?;
            if encoded.is_empty() || encoded.contains('&') || !valid_percent_encoding(encoded) {
                return None;
            }
            let mut pairs = url.query_pairs();
            let (key, name) = pairs.next()?;
            if key != "package" || pairs.next().is_some() || !package_name_valid(&name) {
                return None;
            }
            if name.len() > 214 {
                return None;
            }
            if name.len() > 200 {
                return Some(DeepLinkAction::MarketUnsupported);
            }
            Some(DeepLinkAction::Market(name.into_owned()))
        }
        _ => None,
    }
}

impl DeepLinkState {
    fn market_snapshot(&self) -> MarketSnapshot {
        self.market
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    fn set_market_target(&self, name: String) -> u64 {
        let mut market = self
            .market
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        market.revision = market.revision.wrapping_add(1);
        market.sequence = market.sequence.wrapping_add(1);
        market.package_name = Some(name);
        market.status = "pending".into();
        market.revision
    }

    fn set_market_status(&self, revision: u64, status: &str) {
        let mut market = self
            .market
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if market.revision == revision {
            market.status = status.into();
            market.sequence = market.sequence.wrapping_add(1);
        }
    }

    fn reject_market(&self, status: &str) {
        let mut market = self
            .market
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        market.status = status.into();
        market.sequence = market.sequence.wrapping_add(1);
    }

    fn confirm_market_target(&self, revision: u64, receipt_package: &str) -> bool {
        let mut market = self
            .market
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if market.revision != revision || market.package_name.as_deref() != Some(receipt_package) {
            return false;
        }
        market.package_name = None;
        market.status = "delivered".into();
        market.sequence = market.sequence.wrapping_add(1);
        true
    }

    fn confirm_market_target_from_process(
        &self,
        revision: u64,
        receipt_package: &str,
        sent_generation: u64,
        current_generation: u64,
    ) -> bool {
        sent_generation == current_generation
            && self.confirm_market_target(revision, receipt_package)
    }
}

fn emit_market_status(app: &AppHandle, state: &DeepLinkState) {
    let _ = app.emit(MARKET_EVENT, state.market_snapshot());
}

fn accept(app: &AppHandle, raw: &str) {
    let Some(action) = classify(raw) else {
        log::warn!("HANAMESH_DEEP_LINK_REJECTED");
        if is_market_attempt(raw) {
            let state = app.state::<DeepLinkState>();
            state.reject_market("rejected");
            emit_market_status(app, &state);
            crate::utils::show_main_window(app);
        }
        return;
    };
    let state = app.state::<DeepLinkState>();
    match action {
        DeepLinkAction::Bound => {
            state.pending.store(true, Ordering::Release);
            log::info!("HANAMESH_BOUND_ACCEPTED");
            let _ = app.emit(BOUND_EVENT, ());
        }
        DeepLinkAction::Restart => {
            state.restart_pending.store(true, Ordering::Release);
            log::info!("HANAMESH_RESTART_ACCEPTED");
            let _ = app.emit(RESTART_EVENT, ());
        }
        DeepLinkAction::Market(name) => {
            state.set_market_target(name);
            log::info!("HANAMESH_MARKET_TARGET_ACCEPTED");
            emit_market_status(app, &state);
        }
        DeepLinkAction::MarketUnsupported => {
            state.reject_market("unsupported");
            log::info!("HANAMESH_MARKET_TARGET_UNSUPPORTED");
            emit_market_status(app, &state);
        }
    }
    crate::utils::show_main_window(app);
}

pub fn init(app: &AppHandle) {
    if let Ok(Some(urls)) = app.deep_link().get_current() {
        for url in urls {
            accept(app, url.as_str());
        }
    }
    let handle = app.clone();
    app.deep_link().on_open_url(move |event| {
        for url in event.urls() {
            accept(&handle, url.as_str());
        }
    });
}

#[tauri::command]
pub fn take_hanamesh_bound_pending(state: tauri::State<'_, DeepLinkState>) -> bool {
    state.pending.swap(false, Ordering::AcqRel)
}

/// Cold-start race guard, same as `bound`: a deep link that arrived before the React listener existed.
#[tauri::command]
pub fn take_hanamesh_restart_pending(state: tauri::State<'_, DeepLinkState>) -> bool {
    state.restart_pending.swap(false, Ordering::AcqRel)
}

#[tauri::command]
pub fn get_hanamesh_market_status(state: tauri::State<'_, DeepLinkState>) -> MarketSnapshot {
    state.market_snapshot()
}

fn delivery_process_from(
    status: crate::service::workflow::status::Status,
    process: Option<crate::service::workflow::ActiveProcess>,
) -> Option<crate::service::workflow::ActiveProcess> {
    if status == crate::service::workflow::status::Status::Running {
        process
    } else {
        None
    }
}

fn delivery_process() -> Option<crate::service::workflow::ActiveProcess> {
    delivery_process_from(
        crate::service::workflow::status::get_status(),
        crate::service::workflow::active_process(),
    )
}

async fn post_market_target(port: u16, package_name: &str) -> Result<String, &'static str> {
    let origin = format!("http://127.0.0.1:{port}");
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(|_| "failed")?;
    let response = client
        .post(format!("{origin}/hanamesh/library/target"))
        .header(reqwest::header::HOST, format!("127.0.0.1:{port}"))
        .header(reqwest::header::ORIGIN, &origin)
        .header("x-hanamesh-client", "workspace-v1")
        .json(&serde_json::json!({"packageName": package_name}))
        .send()
        .await
        .map_err(|_| "failed")?;
    let status = response.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Err("missing");
    }
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Err("unauthorized");
    }
    if status == reqwest::StatusCode::BAD_REQUEST {
        return Err("unsupported");
    }
    if status != reqwest::StatusCode::ACCEPTED {
        return Err("failed");
    }
    if response
        .content_length()
        .is_some_and(|length| length > 16_384)
    {
        return Err("failed");
    }
    let mut response = response;
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "failed")? {
        if body.len() + chunk.len() > 16_384 {
            return Err("failed");
        }
        body.extend_from_slice(&chunk);
    }
    let receipt: serde_json::Value = serde_json::from_slice(&body).map_err(|_| "failed")?;
    receipt
        .get("packageName")
        .and_then(serde_json::Value::as_str)
        .filter(|name| *name == package_name)
        .map(str::to_owned)
        .ok_or("failed")
}

async fn deliver_market_target(
    process: crate::service::workflow::ActiveProcess,
    package_name: &str,
    current_process: impl Fn() -> Option<crate::service::workflow::ActiveProcess>,
) -> Result<String, &'static str> {
    if crate::service::workflow::probe_client_modules_ready(process.port)
        .await
        .is_err()
    {
        return Err("unavailable");
    }
    if current_process() != Some(process) {
        return Err("unavailable");
    }
    post_market_target(process.port, package_name).await
}

#[tauri::command]
pub async fn retry_hanamesh_market_target(
    app: AppHandle,
    state: tauri::State<'_, DeepLinkState>,
) -> Result<MarketSnapshot, String> {
    let _delivery = state.delivery_lock.lock().await;
    let snapshot = state.market_snapshot();
    let Some(package_name) = snapshot.package_name else {
        return Ok(state.market_snapshot());
    };
    let Some(process) = delivery_process() else {
        state.set_market_status(snapshot.revision, "unavailable");
        emit_market_status(&app, &state);
        return Ok(state.market_snapshot());
    };
    state.set_market_status(snapshot.revision, "sending");
    emit_market_status(&app, &state);
    match deliver_market_target(process, &package_name, delivery_process).await {
        Ok(receipt_package) => {
            if let Some(current) = delivery_process() {
                if !state.confirm_market_target_from_process(
                    snapshot.revision,
                    &receipt_package,
                    process.generation,
                    current.generation,
                ) {
                    state.set_market_status(snapshot.revision, "unavailable");
                }
            } else {
                state.set_market_status(snapshot.revision, "unavailable");
            }
        }
        Err(status) => state.set_market_status(snapshot.revision, status),
    }
    emit_market_status(&app, &state);
    Ok(state.market_snapshot())
}

#[cfg(test)]
mod tests {
    use super::{
        classify, deliver_market_target, delivery_process_from, is_market_attempt,
        post_market_target, DeepLinkAction, DeepLinkState,
    };
    use crate::service::workflow::{status::Status, ActiveProcess};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    };
    use std::time::Duration;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[derive(Default)]
    struct ProbeRequests {
        root: AtomicUsize,
        module: AtomicUsize,
        target_post: AtomicUsize,
    }

    async fn market_probe_server(
        module_ready: bool,
        switch_to: Option<(Arc<Mutex<Option<ActiveProcess>>>, ActiveProcess)>,
    ) -> (u16, Arc<ProbeRequests>, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let requests = Arc::new(ProbeRequests::default());
        let recorded = Arc::clone(&requests);
        let server = tokio::spawn(async move {
            while let Ok(Ok((mut stream, _))) =
                tokio::time::timeout(Duration::from_millis(350), listener.accept()).await
            {
                let mut request = [0; 8192];
                let count = stream.read(&mut request).await.expect("read");
                let first_line = String::from_utf8_lossy(&request[..count]);
                let (status, body) = if first_line.starts_with("GET / HTTP/1.1") {
                    recorded.root.fetch_add(1, Ordering::SeqCst);
                    (
                        "200 OK",
                        r#"<script>globalThis["__DSH_BOOT__"] = {"entries":[{"url":"/plugins/test/client.js"}]}</script>"#,
                    )
                } else if first_line.starts_with("GET /plugins/test/client.js HTTP/1.1") {
                    recorded.module.fetch_add(1, Ordering::SeqCst);
                    if let Some((current, next)) = &switch_to {
                        *current.lock().expect("process lock") = Some(*next);
                    }
                    if module_ready {
                        ("200 OK", "export const clientReady = true;")
                    } else {
                        ("404 Not Found", "module not ready")
                    }
                } else if first_line.starts_with("POST /hanamesh/library/target HTTP/1.1") {
                    recorded.target_post.fetch_add(1, Ordering::SeqCst);
                    ("202 Accepted", r#"{"packageName":"dsh-pet"}"#)
                } else {
                    ("404 Not Found", "unexpected route")
                };
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(response.as_bytes()).await.expect("write");
            }
        });
        (port, requests, server)
    }

    #[tokio::test]
    async fn root_200_with_client_module_unready_keeps_target_and_never_posts() {
        let (port, requests, server) = market_probe_server(false, None).await;
        let process = ActiveProcess {
            pid: 910,
            port,
            generation: 11,
        };
        let result = deliver_market_target(process, "dsh-pet", || Some(process)).await;
        server.await.expect("server");
        assert_eq!(requests.target_post.load(Ordering::SeqCst), 0);
        assert_eq!(requests.root.load(Ordering::SeqCst), 1);
        assert_eq!(requests.module.load(Ordering::SeqCst), 1);
        assert_eq!(result, Err("unavailable"));
    }

    #[tokio::test]
    async fn ready_modules_allow_a_same_generation_target_receipt() {
        let (port, requests, server) = market_probe_server(true, None).await;
        let process = ActiveProcess {
            pid: 911,
            port,
            generation: 12,
        };
        let result = deliver_market_target(process, "dsh-pet", || Some(process)).await;
        server.await.expect("server");
        assert_eq!(requests.root.load(Ordering::SeqCst), 1);
        assert_eq!(requests.module.load(Ordering::SeqCst), 1);
        assert_eq!(requests.target_post.load(Ordering::SeqCst), 1);
        assert_eq!(result, Ok("dsh-pet".to_string()));
    }

    #[tokio::test]
    async fn process_generation_change_during_probe_never_posts_to_old_port() {
        let current = Arc::new(Mutex::new(None));
        let next = ActiveProcess {
            pid: 913,
            port: 34991,
            generation: 14,
        };
        let (port, requests, server) =
            market_probe_server(true, Some((Arc::clone(&current), next))).await;
        let old = ActiveProcess {
            pid: 912,
            port,
            generation: 13,
        };
        *current.lock().expect("process lock") = Some(old);
        let result =
            deliver_market_target(old, "dsh-pet", || *current.lock().expect("process lock")).await;
        server.await.expect("server");
        assert_eq!(requests.root.load(Ordering::SeqCst), 1);
        assert_eq!(requests.module.load(Ordering::SeqCst), 1);
        assert_eq!(requests.target_post.load(Ordering::SeqCst), 0);
        assert_eq!(result, Err("unavailable"));
    }

    #[test]
    fn accepts_only_the_frozen_bound_shape() {
        assert_eq!(classify("hanamesh://bound"), Some(DeepLinkAction::Bound));
        assert_eq!(
            classify("hanamesh://bound?state=opaque"),
            Some(DeepLinkAction::Bound)
        );
        assert_eq!(classify("https://bound"), None);
        assert_eq!(classify("hanamesh://other"), None);
        assert_eq!(classify("hanamesh://user@bound"), None);
        assert_eq!(classify("hanamesh://bound/path"), None);
        assert_eq!(classify("hanamesh://bound#fragment"), None);
    }

    #[test]
    fn accepts_only_the_frozen_restart_shape() {
        assert_eq!(
            classify("hanamesh://restart"),
            Some(DeepLinkAction::Restart)
        );
        assert_eq!(
            classify("hanamesh://restart?from=market"),
            Some(DeepLinkAction::Restart)
        );
        assert_eq!(classify("https://restart"), None);
        assert_eq!(classify("hanamesh://restart:8080"), None);
        assert_eq!(classify("hanamesh://user@restart"), None);
        assert_eq!(classify("hanamesh://restart/now"), None);
        assert_eq!(classify("hanamesh://restart#fragment"), None);
        assert_eq!(classify("hanamesh://restarts"), None);
    }

    #[test]
    fn accepts_only_one_valid_market_package() {
        assert_eq!(
            classify("hanamesh://market?package=a"),
            Some(DeepLinkAction::Market("a".into()))
        );
        assert_eq!(
            classify("hanamesh://market?package=hello"),
            Some(DeepLinkAction::Market("hello".into()))
        );
        assert_eq!(
            classify("hanamesh://market?package=%40scope%2Fname"),
            Some(DeepLinkAction::Market("@scope/name".into()))
        );
        for raw in [
            "hanamesh://market",
            "hanamesh://market?package=",
            "hanamesh://market?=hello",
            "hanamesh://market?%70ackage=hello",
            "hanamesh://market?package=hello&package=world",
            "hanamesh://market?package=hello&x=1",
            "hanamesh://user@market?package=hello",
            "hanamesh://user:pass@market?package=hello",
            "hanamesh://market:80?package=hello",
            "hanamesh://market/path?package=hello",
            "hanamesh://market?package=hello#f",
            "hanamesh://market?package=%ZZ",
            "hanamesh://market?package=UPPER",
            "hanamesh://MARKET?package=hello",
        ] {
            assert_eq!(classify(raw), None, "unexpected accepted market shape");
        }
    }

    #[test]
    fn market_length_and_url_limit_are_explicit() {
        assert_eq!(
            classify(&format!("hanamesh://market?package={}", "a".repeat(200))),
            Some(DeepLinkAction::Market("a".repeat(200)))
        );
        let scoped = format!("@a/{}", "a".repeat(197));
        let scoped_url = format!("hanamesh://market?package=%40a%2F{}", "a".repeat(197));
        assert_eq!(scoped.len(), 200);
        assert!(scoped_url.len() >= 230 && scoped_url.len() <= 512);
        assert_eq!(classify(&scoped_url), Some(DeepLinkAction::Market(scoped)));
        assert_eq!(
            classify(&format!("hanamesh://market?package={}", "a".repeat(201))),
            Some(DeepLinkAction::MarketUnsupported)
        );
        assert_eq!(
            classify(&format!("hanamesh://market?package={}", "a".repeat(214))),
            Some(DeepLinkAction::MarketUnsupported)
        );
        assert_eq!(
            classify(&format!("hanamesh://market?package={}", "a".repeat(215))),
            None
        );
        assert_eq!(
            classify(&format!("hanamesh://market?package={}", "a".repeat(1024))),
            None
        );
        assert_eq!(
            classify(&format!("hanamesh://market?package={}", "%61".repeat(200))),
            None
        );
    }

    #[test]
    fn latest_target_survives_old_receipts_and_failure() {
        let state = DeepLinkState::default();
        let old = state.set_market_target("first".into());
        assert!(!state.confirm_market_target(old, "wrong"));
        state.set_market_status(old, "failed");
        assert_eq!(
            state.market_snapshot().package_name.as_deref(),
            Some("first")
        );
        let new = state.set_market_target("second".into());
        assert!(!state.confirm_market_target(old, "first"));
        assert_eq!(
            state.market_snapshot().package_name.as_deref(),
            Some("second")
        );
        assert!(state.confirm_market_target(new, "second"));
        assert!(state.market_snapshot().package_name.is_none());
    }

    #[test]
    fn old_process_generation_cannot_confirm_target() {
        let state = DeepLinkState::default();
        let revision = state.set_market_target("dsh-pet".into());
        assert!(!state.confirm_market_target_from_process(revision, "dsh-pet", 4, 5));
        assert_eq!(
            state.market_snapshot().package_name.as_deref(),
            Some("dsh-pet")
        );
        assert!(state.confirm_market_target_from_process(revision, "dsh-pet", 5, 5));
    }

    #[test]
    fn rejected_market_shapes_are_visible_without_changing_bound() {
        assert!(is_market_attempt("hanamesh://user@market?package=dsh-pet"));
        assert!(is_market_attempt("hanamesh://MARKET?package=dsh-pet"));
        assert!(is_market_attempt("hanamesh://market:80?package=dsh-pet"));
        assert!(!is_market_attempt("hanamesh://bound?source=market"));
        assert!(!is_market_attempt("hanamesh://restart"));
    }

    #[test]
    fn delivery_requires_running_owned_process_and_uses_its_port() {
        let owned = ActiveProcess {
            pid: 987,
            port: 34987,
            generation: 9,
        };
        assert_eq!(delivery_process_from(Status::Running, None), None);
        assert_eq!(delivery_process_from(Status::Starting, Some(owned)), None);
        assert_eq!(
            delivery_process_from(Status::Running, Some(owned)),
            Some(owned)
        );
    }

    #[tokio::test]
    async fn target_post_uses_exact_loopback_headers_and_matching_receipt() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("accept");
            let mut request = vec![0; 4096];
            let count = stream.read(&mut request).await.expect("read");
            let sent = String::from_utf8_lossy(&request[..count]);
            assert!(sent.starts_with("POST /hanamesh/library/target HTTP/1.1"));
            assert!(sent.contains(&format!("host: 127.0.0.1:{port}\r\n")));
            assert!(sent.contains(&format!("origin: http://127.0.0.1:{port}\r\n")));
            assert!(sent.contains("x-hanamesh-client: workspace-v1\r\n"));
            let body = r#"{"packageName":"dsh-pet"}"#;
            let response = format!("HTTP/1.1 202 Accepted\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            stream.write_all(response.as_bytes()).await.expect("write");
        });
        assert_eq!(
            post_market_target(port, "dsh-pet").await,
            Ok("dsh-pet".into())
        );
        server.await.expect("server");
    }

    #[tokio::test]
    async fn redirect_is_never_followed() {
        let redirect = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let destination = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let redirect_port = redirect.local_addr().expect("addr").port();
        let destination_port = destination.local_addr().expect("addr").port();
        let server = tokio::spawn(async move {
            let (mut stream, _) = redirect.accept().await.expect("accept");
            let mut request = [0; 2048];
            let _ = stream.read(&mut request).await.expect("read");
            let response = format!("HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{destination_port}/outside\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            stream.write_all(response.as_bytes()).await.expect("write");
        });
        assert_eq!(
            post_market_target(redirect_port, "dsh-pet").await,
            Err("failed")
        );
        server.await.expect("server");
        assert!(
            tokio::time::timeout(Duration::from_millis(300), destination.accept())
                .await
                .is_err()
        );
    }
}
