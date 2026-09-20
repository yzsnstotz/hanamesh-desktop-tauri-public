//! Narrow `hanamesh://bound` ingress owned by the desktop shell.

use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_deep_link::DeepLinkExt;

const EVENT: &str = "hanamesh-bound";

#[derive(Default)]
pub struct DeepLinkState {
    pending: AtomicBool,
}

fn is_bound_url(raw: &str) -> bool {
    let Ok(url) = url::Url::parse(raw) else {
        return false;
    };
    url.scheme() == "hanamesh"
        && url.host_str() == Some("bound")
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.fragment().is_none()
        && url.path().is_empty()
}

fn accept(app: &AppHandle, raw: &str) {
    if !is_bound_url(raw) {
        log::warn!("HANAMESH_DEEP_LINK_REJECTED: {raw}");
        return;
    }
    app.state::<DeepLinkState>()
        .pending
        .store(true, Ordering::Release);
    log::info!("HANAMESH_BOUND_ACCEPTED");
    let _ = app.emit(EVENT, ());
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

#[cfg(test)]
mod tests {
    use super::is_bound_url;

    #[test]
    fn accepts_only_the_frozen_bound_shape() {
        assert!(is_bound_url("hanamesh://bound"));
        assert!(is_bound_url("hanamesh://bound?state=opaque"));
        assert!(!is_bound_url("https://bound"));
        assert!(!is_bound_url("hanamesh://other"));
        assert!(!is_bound_url("hanamesh://user@bound"));
        assert!(!is_bound_url("hanamesh://bound/path"));
        assert!(!is_bound_url("hanamesh://bound#fragment"));
    }
}
