//! Narrow `hanamesh://` ingress owned by the desktop shell.
//!
//! Exactly two hosts are answered — `bound` (OAuth/binding callback) and `restart` (rc.13, asked for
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
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_deep_link::DeepLinkExt;

const BOUND_EVENT: &str = "hanamesh-bound";
const RESTART_EVENT: &str = "hanamesh-restart";

#[derive(Default)]
pub struct DeepLinkState {
    pending: AtomicBool,
    restart_pending: AtomicBool,
}

/// The only two deep links this shell accepts.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum DeepLinkAction {
    Bound,
    Restart,
}

/// Frozen shape: `hanamesh://<bound|restart>` with an optional opaque query and nothing else.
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
        _ => None,
    }
}

fn accept(app: &AppHandle, raw: &str) {
    let Some(action) = classify(raw) else {
        log::warn!("HANAMESH_DEEP_LINK_REJECTED: {raw}");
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

#[cfg(test)]
mod tests {
    use super::{classify, DeepLinkAction};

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
        assert_eq!(classify("hanamesh://restart"), Some(DeepLinkAction::Restart));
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
}
