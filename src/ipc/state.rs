//! Shared state held by Tauri as `tauri::State<AppState>`.
//!
//! `AppState` owns the long-lived handles every IPC command and forwarder
//! needs: a clone of each `event_bus` `Sender`, the live `AppConfig`, the
//! log session directory, and the runtime handle that lets commands
//! start / stop the capture backend on demand.
//!
//! Snapshots vs streams: the `*_bus` channels are the canonical event
//! stream, but a frontend that opens a window mid-game needs a one-shot
//! "what's the current state?" answer. To serve that, the IPC forwarder
//! task mirrors every status event into the `bot_status` /
//! `capture_control.status` slots, and the `get_status` command reads
//! them back. Commands that *change* state (set_active_bot,
//! start/stop_capture) also write the snapshot synchronously so a
//! follow-up `get_status` is always consistent with the action that just
//! succeeded.

use crate::autoplay::AutoplayContext;
use crate::bot::{PythonRuntime, ServerMessages};
use crate::config::AppConfig;
use crate::event_bus::{
    BotResponseBus, BotStatusBus, CaptureStatusBus, EngineReplyBus, MjaiBus, NotifyBus,
    PostTrackerBus,
};
use crate::game_state::GameTracker;
use crate::logger::Session;
use crate::schema::{BotStatus, CaptureStatus};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use tokio::sync::{oneshot, Mutex, Notify, RwLock};

/// Per-running-capture-backend control handle.
///
/// `stop` is `Some` while the backend task is alive; sending `()`
/// triggers graceful shutdown and the task exits. After exit the
/// supervisor sets `stop = None` and updates `status`.
///
/// `force_close` is shared with the hudsucker handler when MITM is the
/// active backend; calling `notify_waiters()` kicks every in-flight
/// WebSocket flow so the game client actually disconnects (graceful
/// shutdown alone only blocks new connections — existing flows would
/// otherwise drain naturally). The Chromium backend ignores it.
pub struct CaptureControl {
    pub status: CaptureStatus,
    pub stop: Option<oneshot::Sender<()>>,
    pub force_close: Arc<Notify>,
}

impl Default for CaptureControl {
    fn default() -> Self {
        Self {
            status: CaptureStatus::Stopped,
            stop: None,
            force_close: Arc::new(Notify::new()),
        }
    }
}

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<RwLock<AppConfig>>,
    pub config_path: Arc<PathBuf>,
    pub log_session: Arc<Session>,

    pub mjai_bus: MjaiBus,
    /// Events re-emitted after the tracker applied them. The bot manager
    /// runs off this rather than `mjai_bus` — see `event_bus::TrackedEvent`.
    pub post_tracker_bus: PostTrackerBus,
    pub bot_response_bus: BotResponseBus,
    pub bot_status_bus: BotStatusBus,
    /// Engine replies for the history recorder (every reply, including the
    /// reach follow-up, anchored to its trigger event).
    pub engine_reply_bus: EngineReplyBus,
    /// Recorded games + annotations (`<config_dir>/review/`).
    pub review_store: crate::review::ReviewStore,
    /// Game id the review window should currently show. Written by
    /// `review_open_game`, read by the window on mount and on `review-target`.
    pub review_target: Arc<std::sync::Mutex<Option<String>>>,
    pub capture_status_bus: CaptureStatusBus,
    pub notify_bus: NotifyBus,
    /// Toasts the inference server's response `message` notices. Shared by
    /// the `native_api_*` commands and the built-in bot, so a code is shown
    /// once per game whichever endpoint returned it.
    pub server_messages: ServerMessages,

    /// Latest BotStatus seen on the bus. Forwarder writes; commands read.
    pub bot_status: Arc<RwLock<BotStatus>>,
    pub capture_control: Arc<Mutex<CaptureControl>>,
    /// Live game-state mirror. Autoplay and the bot read this to reason
    /// about the current hand.
    pub game_tracker: Arc<Mutex<GameTracker>>,

    /// Bundled-or-system Python + uv. `None` on dev boxes lacking both —
    /// install/sync commands surface a friendly error instead of panicking.
    /// The bot manager still starts: the built-in native bot needs no Python,
    /// and only a `mjai_bot/*` subprocess bot fails to spawn without a runtime.
    pub runtime: Option<PythonRuntime>,
    /// Names of bots whose `uv sync` is currently in flight. Both the
    /// `sync_bot_deps` command and `BotManager::spawn_runner` acquire-or-bail
    /// so two parallel syncs against the same venv can't trample each other.
    pub syncs_in_flight: Arc<Mutex<HashSet<String>>>,
    /// Set to `true` once a `BotManager` has been spawned for this process.
    /// Used by `update_config` to start the manager on a runtime
    /// false→true flip of `bot.enabled` (e.g. when the first-run wizard
    /// finishes) without ever spawning twice. There is no off-switch:
    /// once started, the manager runs for the lifetime of the process.
    pub bot_manager_started: Arc<AtomicBool>,
    /// Shared with the chromium capture backend (which writes the page
    /// handle on Majsoul WS open) and the `AutoplayManager` (which reads
    /// it to dispatch input). Always present; `enabled = false` in
    /// config simply suppresses the manager spawn — the context still
    /// exists so a runtime toggle works without re-plumbing.
    pub autoplay_context: Arc<AutoplayContext>,
    /// Set to `true` once an `AutoplayManager` has been spawned for this
    /// process. Used by `update_config` to start the manager on a
    /// runtime false→true flip of `autoplay.enabled` without re-spawning.
    pub autoplay_manager_started: Arc<AtomicBool>,
    /// Serialises in-app update operations. `check_for_update` and
    /// `apply_update` both `try_lock()` it so the user mashing buttons
    /// can't race two HTTP fetches or — worse — two binary swaps.
    pub updater_lock: Arc<Mutex<()>>,
    /// Result of the last successful `check_for_update`, and the ONLY
    /// input `apply_update` acts on. The webview never round-trips an
    /// `UpdateInfo` back to us — fields like `asset_url` and
    /// `meta_source` are security policy inputs, and a compromised
    /// frontend must not get to assert them.
    pub pending_update: Arc<RwLock<Option<crate::updater::UpdateInfo>>>,
}

impl AppState {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        config: AppConfig,
        config_path: PathBuf,
        log_session: Arc<Session>,
        mjai_bus: MjaiBus,
        post_tracker_bus: PostTrackerBus,
        bot_response_bus: BotResponseBus,
        bot_status_bus: BotStatusBus,
        engine_reply_bus: EngineReplyBus,
        capture_status_bus: CaptureStatusBus,
        notify_bus: NotifyBus,
        game_tracker: Arc<Mutex<GameTracker>>,
        runtime: Option<PythonRuntime>,
    ) -> Self {
        let review_root = config_path
            .parent()
            .map(|p| p.join("review"))
            .unwrap_or_else(|| PathBuf::from("review"));
        let autoplay_context = Arc::new(AutoplayContext::new());
        if let Some(dir) = config_path.parent() {
            autoplay_context
                .holo_lobby
                .set_grade_cache(dir.join("holo_four_player_grade.txt"));
        }
        Self {
            config: Arc::new(RwLock::new(config)),
            config_path: Arc::new(config_path),
            log_session,
            mjai_bus,
            post_tracker_bus,
            bot_response_bus,
            bot_status_bus,
            engine_reply_bus,
            review_store: crate::review::ReviewStore::new(review_root),
            review_target: Arc::new(std::sync::Mutex::new(None)),
            capture_status_bus,
            server_messages: ServerMessages::new(notify_bus.clone()),
            notify_bus,
            bot_status: Arc::new(RwLock::new(BotStatus::Idle)),
            capture_control: Arc::new(Mutex::new(CaptureControl::default())),
            game_tracker,
            runtime,
            syncs_in_flight: Arc::new(Mutex::new(HashSet::new())),
            bot_manager_started: Arc::new(AtomicBool::new(false)),
            autoplay_context,
            autoplay_manager_started: Arc::new(AtomicBool::new(false)),
            updater_lock: Arc::new(Mutex::new(())),
            pending_update: Arc::new(RwLock::new(None)),
        }
    }
}
