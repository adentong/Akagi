//! The separate History review window.
//!
//! One window (label `review`), fixed at 1600×900 and centred, reused for
//! every game: opening a game from the History list focuses the window
//! (creating it on first use) and points it at that game. The window loads
//! the same `index.html`; `main.tsx` branches on the label to mount the
//! review root (see `frontend/src/lib/window.ts`).
//!
//! Like the overlay, the window must be created on the main thread: on
//! Windows `WebviewWindowBuilder::build()` from a Tokio worker deadlocks (see
//! `overlay::reconcile`).

use std::sync::{Arc, Mutex};
use tauri::{
    AppHandle, Emitter, Manager, Runtime, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};
use tracing::{info, warn};

/// Window label; `capabilities/review.json` is scoped to it.
pub const LABEL: &str = "review";
/// Event telling an already-open review window to switch games.
pub const TARGET_EVENT: &str = "review-target";

/// Shared slot with the game id the review window should show.
pub type SharedTarget = Arc<Mutex<Option<String>>>;

const WIDTH: f64 = 1600.0;
const HEIGHT: f64 = 900.0;

pub fn get<R: Runtime>(app: &AppHandle<R>) -> Option<WebviewWindow<R>> {
    app.get_webview_window(LABEL)
}

/// Open or focus the review window on `game_id`. Schedules the work on the
/// main thread and returns immediately.
pub fn open<R: Runtime>(app: &AppHandle<R>, target: SharedTarget, game_id: String) {
    let handle = app.clone();
    if let Err(e) = app.run_on_main_thread(move || apply(&handle, &target, game_id)) {
        warn!("history: could not schedule review window on the main thread: {e}");
    }
}

fn apply<R: Runtime>(app: &AppHandle<R>, target: &SharedTarget, game_id: String) {
    if let Ok(mut slot) = target.lock() {
        *slot = Some(game_id.clone());
    }
    if let Some(w) = get(app) {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        if let Err(e) = app.emit_to(LABEL, TARGET_EVENT, &game_id) {
            warn!("history: could not tell the review window about {game_id}: {e}");
        }
        return;
    }
    match WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html".into()))
        .title("Review")
        .inner_size(WIDTH, HEIGHT)
        .resizable(false)
        .maximizable(false)
        .center()
        .build()
    {
        Ok(_) => info!("history: review window opened"),
        // The window reads `review_target` on mount, so no event is needed
        // for this first opening.
        Err(e) => warn!("history: could not open review window: {e}"),
    }
}

/// Close the review window, if open (called when the main window closes so
/// the app can exit).
pub fn close<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    if let Some(w) = get(app) {
        w.close()?;
    }
    Ok(())
}
