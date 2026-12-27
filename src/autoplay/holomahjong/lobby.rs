//! HoloMahjong lobby traffic observed by the proxy, shared with the
//! autoplay queue task.
//!
//! Full-auto drives the running game client's own ranked-match UI. The proxy
//! only observes the client's lobby traffic to coordinate those clicks:
//!
//! - the 4-player rank header gates the room choices,
//! - opening the Rank Match screen triggers `/mahjong/getmahjongplayingcount`,
//! - `DescribeMatchmakingBody` WebSocket pushes report ticket progress and
//!   cancellation/timeout,
//! - blue-api home requests and `/dsm/describe_battle` show the client has
//!   left the result screen and is back in OutGame.

use crate::config::HoloRoom;
use crate::schema::HttpHeader;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub type SharedHoloLobby = Arc<HoloLobbyState>;

/// Rooms a 4-player rank code can queue in. Rank codes are 1-based:
/// 1-3 = D..D++, 4-6 = C..C++, 7-9 = B..B++, 10-12 = A..A++,
/// 13-15 = S..S++, 16 = L.
pub fn rooms_for_grade(grade: u32) -> Vec<HoloRoom> {
    let grade = grade.clamp(1, 16);
    let mut out = Vec::new();
    if grade <= 6 {
        out.push(HoloRoom::Bronze);
    }
    if (4..=9).contains(&grade) {
        out.push(HoloRoom::Silver);
    }
    if (7..=12).contains(&grade) {
        out.push(HoloRoom::Gold);
    }
    if (10..=15).contains(&grade) {
        out.push(HoloRoom::Platinum);
    }
    if grade >= 13 {
        out.push(HoloRoom::Radiant);
    }
    out
}

/// Latest `DescribeMatchmakingBody` push from the platform WebSocket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoloMatchState {
    /// Monotonic version, bumped on every push so waiters can spot a new one.
    pub version: u64,
    pub ticket_id: String,
    pub status: String,
    pub status_message: String,
    pub battle_session_id: Option<String>,
}

/// Whether a `DescribeMatchmakingBody` status means a ticket is still live.
pub fn is_active_match_status(status: &str) -> bool {
    matches!(
        status.trim().to_ascii_uppercase().as_str(),
        "" | "DUMMY" | "STARTING" | "PREPARING" | "SEARCHING" | "ACCEPTING" | "PLACING"
    )
}

/// Whether a status ends a queue attempt without producing a battle (the
/// client shows its failure dialog and returns to the Rank Match screen).
pub fn is_failed_match_status(status: &str) -> bool {
    matches!(
        status.trim().to_ascii_uppercase().as_str(),
        "TIMED_OUT"
            | "TIMEDOUT"
            | "TIMEOUT"
            | "TERMINATED"
            | "CANCELED"
            | "CANCELLED"
            | "ERROR"
            | "FAILED"
    )
}

pub struct HoloLobbyState {
    four_player_grade: Mutex<Option<u32>>,
    grade_cache: Mutex<Option<PathBuf>>,
    match_state: Mutex<Option<HoloMatchState>>,
    match_seq: AtomicU64,
    rank_match_screen_seq: AtomicU64,
    home_activity_seq: AtomicU64,
    describe_battle_at: Mutex<Option<Instant>>,
}

impl Default for HoloLobbyState {
    fn default() -> Self {
        Self {
            four_player_grade: Mutex::new(None),
            grade_cache: Mutex::new(None),
            match_state: Mutex::new(None),
            match_seq: AtomicU64::new(0),
            rank_match_screen_seq: AtomicU64::new(0),
            home_activity_seq: AtomicU64::new(0),
            describe_battle_at: Mutex::new(None),
        }
    }
}

impl HoloLobbyState {
    /// Persist the observed 4-player rank code so the dialog can still gate
    /// rooms before the game makes its next API request.
    pub fn set_grade_cache(&self, path: PathBuf) {
        *self
            .grade_cache
            .lock()
            .expect("holo lobby grade cache poisoned") = Some(path);
    }

    /// Capture the player's 4-player rank code from the game API's request
    /// headers (`x-caravanwa-mahjongfourplayergrade`, 1..=16 = D..L).
    pub fn note_blue_api_headers(&self, headers: &[HttpHeader]) {
        let Some(value) = Self::header(headers, "x-caravanwa-mahjongfourplayergrade") else {
            return;
        };
        let Ok(grade) = value.trim().parse::<u32>() else {
            return;
        };
        if grade == 0 {
            return;
        }
        *self
            .four_player_grade
            .lock()
            .expect("holo lobby grade poisoned") = Some(grade);
        let cache = self
            .grade_cache
            .lock()
            .expect("holo lobby grade cache poisoned")
            .clone();
        if let Some(path) = cache {
            let _ = std::fs::write(path, grade.to_string());
        }
    }

    pub fn four_player_grade(&self) -> Option<u32> {
        let mut guard = self
            .four_player_grade
            .lock()
            .expect("holo lobby grade poisoned");
        if guard.is_none() {
            if let Some(path) = self
                .grade_cache
                .lock()
                .expect("holo lobby grade cache poisoned")
                .clone()
            {
                if let Ok(text) = std::fs::read_to_string(path) {
                    if let Ok(grade) = text.trim().parse::<u32>() {
                        if grade > 0 {
                            *guard = Some(grade);
                        }
                    }
                }
            }
        }
        *guard
    }

    /// Observe any request to the HoloMahjong blue API. Home/out-of-game
    /// requests after a result screen are how full-auto knows the client has
    /// returned to the lobby; opening the Rank Match dialog additionally
    /// calls `/mahjong/getmahjongplayingcount`.
    pub fn note_blue_api_request(&self, url: &str) {
        self.home_activity_seq.fetch_add(1, Ordering::Relaxed);
        if url.contains("/mahjong/getmahjongplayingcount") {
            self.rank_match_screen_seq.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Observe a server→client `aptk.ws` text push. Matchmaking progress
    /// arrives as `MsgType:DescribeMatchmakingBody`; its JSON carries the
    /// ticket id, status (`SEARCHING`, `COMPLETED`, `TIMED_OUT`, ...),
    /// message, and battle session id when complete.
    pub fn note_ws_text(&self, text: &str) {
        let Some(start) = text.find('{') else {
            return;
        };
        if !text[..start].contains("MsgType:DescribeMatchmakingBody") {
            return;
        }
        let Ok(v) = serde_json::from_str::<Value>(text[start..].trim()) else {
            return;
        };
        let Some(status) = v.get("status").and_then(Self::json_string) else {
            return;
        };
        let ticket_id = v
            .get("ticket_id")
            .and_then(Self::json_string)
            .unwrap_or_default();
        let status_message = v
            .get("status_message")
            .and_then(Self::json_string)
            .unwrap_or_default();
        let battle_session_id = v
            .get("battle_session_id")
            .and_then(Self::json_string)
            .filter(|s| !s.is_empty());
        let version = self.match_seq.fetch_add(1, Ordering::Relaxed) + 1;
        *self
            .match_state
            .lock()
            .expect("holo lobby match state poisoned") = Some(HoloMatchState {
            version,
            ticket_id,
            status,
            status_message,
            battle_session_id,
        });
    }

    pub fn match_state(&self) -> Option<HoloMatchState> {
        self.match_state
            .lock()
            .expect("holo lobby match state poisoned")
            .clone()
    }

    pub fn match_state_seq(&self) -> u64 {
        self.match_seq.load(Ordering::Relaxed)
    }

    pub fn rank_match_screen_seq(&self) -> u64 {
        self.rank_match_screen_seq.load(Ordering::Relaxed)
    }

    pub fn home_activity_seq(&self) -> u64 {
        self.home_activity_seq.load(Ordering::Relaxed)
    }

    /// The client queried its active battle sessions, which happens when
    /// OutGame enters. Counts as home-screen activity.
    pub fn note_describe_battle(&self) {
        *self
            .describe_battle_at
            .lock()
            .expect("holo lobby describe battle poisoned") = Some(std::time::Instant::now());
        self.home_activity_seq.fetch_add(1, Ordering::Relaxed);
    }

    pub fn describe_battle_at(&self) -> Option<std::time::Instant> {
        *self
            .describe_battle_at
            .lock()
            .expect("holo lobby describe battle poisoned")
    }

    fn header(headers: &[HttpHeader], name: &str) -> Option<String> {
        headers
            .iter()
            .find(|h| h.name.eq_ignore_ascii_case(name))
            .map(|h| h.value.clone())
            .filter(|v| !v.is_empty())
    }

    fn json_string(v: &Value) -> Option<String> {
        match v {
            Value::String(s) if !s.is_empty() => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(pairs: &[(&str, &str)]) -> Vec<HttpHeader> {
        pairs
            .iter()
            .map(|(name, value)| HttpHeader {
                name: (*name).to_string(),
                value: (*value).to_string(),
            })
            .collect()
    }

    #[test]
    fn rooms_follow_the_rank_tiers() {
        assert_eq!(rooms_for_grade(1), vec![HoloRoom::Bronze]); // D
        assert_eq!(rooms_for_grade(3), vec![HoloRoom::Bronze]); // D++
        assert_eq!(rooms_for_grade(4), vec![HoloRoom::Bronze, HoloRoom::Silver]); // C
        assert_eq!(rooms_for_grade(6), vec![HoloRoom::Bronze, HoloRoom::Silver]); // C++
        assert_eq!(rooms_for_grade(7), vec![HoloRoom::Silver, HoloRoom::Gold]); // B
        assert_eq!(rooms_for_grade(9), vec![HoloRoom::Silver, HoloRoom::Gold]); // B++
        assert_eq!(
            rooms_for_grade(10),
            vec![HoloRoom::Gold, HoloRoom::Platinum]
        ); // A
        assert_eq!(
            rooms_for_grade(12),
            vec![HoloRoom::Gold, HoloRoom::Platinum]
        ); // A++
        assert_eq!(
            rooms_for_grade(13),
            vec![HoloRoom::Platinum, HoloRoom::Radiant]
        ); // S
        assert_eq!(
            rooms_for_grade(15),
            vec![HoloRoom::Platinum, HoloRoom::Radiant]
        ); // S++
        assert_eq!(rooms_for_grade(16), vec![HoloRoom::Radiant]); // L
    }

    #[test]
    fn four_player_grade_comes_from_the_blue_api_header() {
        let state = HoloLobbyState::default();
        assert_eq!(state.four_player_grade(), None);
        state.note_blue_api_headers(&headers(&[
            ("x-caravanwa-mahjongthreeplayergrade", "1"),
            ("x-caravanwa-mahjongfourplayergrade", "9"),
        ]));
        assert_eq!(state.four_player_grade(), Some(9));
        assert_eq!(
            rooms_for_grade(state.four_player_grade().unwrap()),
            vec![HoloRoom::Silver, HoloRoom::Gold]
        );
    }

    #[test]
    fn matchmaking_ws_push_updates_state_and_version() {
        let state = HoloLobbyState::default();
        let searching = "MsgType:DescribeMatchmakingBody\r\n\
                         Service:matchsvr\r\n\
                         SessionId:213\r\n\r\n\
                         {\"ticket_id\":\"ticket-1\",\"status\":\"SEARCHING\",\
                         \"status_message\":\"all 1 player(s) prepared\",\
                         \"battle_session_id\":\"\"}";
        state.note_ws_text(searching);
        let first = state.match_state().expect("match state stored");
        assert_eq!(first.version, 1);
        assert_eq!(first.ticket_id, "ticket-1");
        assert_eq!(first.status, "SEARCHING");
        assert!(is_active_match_status(&first.status));
        assert_eq!(first.battle_session_id, None);

        let completed = "Service:matchsvr\r\nMsgType:DescribeMatchmakingBody\r\n\
                         SessionId:213\r\n\r\n\
                         {\"ticket_id\":\"ticket-1\",\"status\":\"COMPLETED\",\
                         \"status_message\":\"matchmaking completed\",\
                         \"battle_session_id\":\"battle-1\"}";
        state.note_ws_text(completed);
        let second = state.match_state().expect("match state updated");
        assert_eq!(second.version, 2);
        assert_eq!(state.match_state_seq(), 2);
        assert_eq!(second.status, "COMPLETED");
        assert_eq!(second.battle_session_id.as_deref(), Some("battle-1"));
    }

    #[test]
    fn terminal_statuses_are_classified() {
        assert!(is_failed_match_status("TIMED_OUT"));
        assert!(is_failed_match_status("canceled"));
        assert!(is_failed_match_status("TERMINATED"));
        assert!(!is_failed_match_status("SEARCHING"));
        assert!(is_active_match_status("PREPARING"));
    }

    #[test]
    fn lobby_activity_markers_track_rank_screen_and_home() {
        let state = HoloLobbyState::default();
        state.note_blue_api_request(
            "https://jp-prd-blue-api.holo-jong.com/mahjong/getmahjongplayingcount",
        );
        assert_eq!(state.rank_match_screen_seq(), 1);
        assert_eq!(state.home_activity_seq(), 1);
        state.note_blue_api_request("https://jp-prd-blue-api.holo-jong.com/profile/getprofileinfo");
        assert_eq!(state.rank_match_screen_seq(), 1);
        assert_eq!(state.home_activity_seq(), 2);
        state.note_describe_battle();
        assert_eq!(state.home_activity_seq(), 3);
        assert!(state.describe_battle_at().is_some());
    }
}
