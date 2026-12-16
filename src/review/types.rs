//! Persisted shapes for the History tab and the review window.
//!
//! One file per game (`games/<id>.json`) holds the summary, the full mjai
//! event stream and the engine's replies for our decisions. Annotations live
//! in their own file (`notes/<id>.json`) so editing a note never rewrites a
//! game.

use crate::config::Platform;
use crate::schema::MjaiEvent;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Strip the built-in bot card prefix (`Akagi · `) from a show title and
/// return the model id when one is present.
pub fn model_from_title(title: &str) -> Option<String> {
    let title = title.trim();
    if title.is_empty() {
        return None;
    }
    let model = title.strip_prefix("Akagi · ").unwrap_or(title).trim();
    if model.is_empty() {
        None
    } else {
        Some(model.to_string())
    }
}

/// Prefer a named cloud/API model over placeholder `Local`/`Online` titles
/// when several replies from the same game advertise a model.
pub fn prefer_model(current: &mut Option<String>, candidate: String) {
    let replace = match current.as_deref() {
        None => true,
        Some("Local") | Some("Online") => candidate != "Local",
        Some(_) => false,
    };
    if replace {
        *current = Some(candidate);
    }
}

fn item_is_reach(item: &EngineItem) -> bool {
    item.action_type.as_deref() == Some("reach")
        || item.label.eq_ignore_ascii_case("riichi")
}

/// Whether the player chose the bot's top-recommended item for this decision.
/// A riichi declaration prefers the card's reach row over a plain discard of
/// the same tile (older records stored the discard row's index).
pub fn decision_matches_top(decision: &Decision) -> bool {
    if decision.replies.is_empty() {
        return false;
    }
    let chose_reach = decision
        .chosen
        .iter()
        .any(|ev| matches!(ev, MjaiEvent::Reach { .. }));
    decision.replies.iter().enumerate().all(|(ri, reply)| {
        let idx = if chose_reach {
            reply
                .items
                .iter()
                .position(item_is_reach)
                .or_else(|| decision.chosen_index.get(ri).copied().flatten())
        } else {
            decision.chosen_index.get(ri).copied().flatten()
        };
        idx == Some(0)
    })
}

/// Percent of decisions matching the bot's top choice, rounded to 1 decimal.
pub fn compute_match_rate(decisions: &[Decision]) -> Option<f64> {
    if decisions.is_empty() {
        return None;
    }
    let aligned = decisions
        .iter()
        .filter(|d| decision_matches_top(d))
        .count();
    let pct = aligned as f64 / decisions.len() as f64 * 100.0;
    Some((pct * 10.0).round() / 10.0)
}

/// One entry in the History list.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GameSummary {
    pub id: String,
    /// RFC 3339 local timestamps.
    pub started_at: String,
    pub ended_at: String,
    /// The platform setting at the time the game started.
    pub platform: Platform,
    pub num_players: u8,
    pub our_seat: Option<u8>,
    pub names: Vec<String>,
    pub final_scores: Option<Vec<i32>>,
    pub final_ranks: Option<Vec<u8>>,
    pub our_rank: Option<u8>,
    /// Name of the active bot that answered during the game.
    pub bot: String,
    /// Model that answered, taken from the bot card title (`Akagi · <model>`)
    /// when the bot exposed one. Older records omit this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Percentage (0–100, one decimal) of our decisions where the chosen move
    /// matched the bot's top suggestion. Older records omit this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub match_rate: Option<f64>,
    pub event_count: usize,
    pub decision_count: usize,
}

/// One row of a bot's `meta.show.items` list.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EngineItem {
    pub label: String,
    /// The mjai kind the item stands for (`dahai`, `reach`, `pon`, `chi`,
    /// `ankan`, `kakan`, `hora`, `ryukyoku`, `kita`, `none`), when the bot
    /// names one.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub action_type: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pais: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prob: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

/// One engine reply: what the bot recommended for the decision, and its list.
/// A reach turn has two replies: the declaration reply and the follow-up
/// discard choice.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EngineReply {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub action: MjaiEvent,
    pub items: Vec<EngineItem>,
}

/// The engine data attached to one of our decisions.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Decision {
    /// Index into `events` of the event that triggered the decision (our
    /// draw, or an opponent's discard for a claim window).
    pub step: usize,
    pub replies: Vec<EngineReply>,
    /// What was actually played in that window, in order (`reach` followed by
    /// `dahai` for a riichi declaration). Empty means the player passed.
    #[serde(default)]
    pub chosen: Vec<MjaiEvent>,
    /// For each reply, the index of the item that matches `chosen`, if the
    /// chosen move appears in the bot's list.
    #[serde(default)]
    pub chosen_index: Vec<Option<usize>>,
}

/// One recorded game as stored on disk.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GameFile {
    pub summary: GameSummary,
    pub events: Vec<MjaiEvent>,
    #[serde(default)]
    pub decisions: Vec<Decision>,
}

/// What the review window loads: the game plus its annotations.
#[derive(Debug, Clone, Serialize)]
pub struct GameDetail {
    #[serde(flatten)]
    pub game: GameFile,
    pub notes: BTreeMap<usize, String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decision(step: usize, chosen_index: Option<usize>) -> Decision {
        Decision {
            step,
            replies: vec![EngineReply {
                title: None,
                action: MjaiEvent::None,
                items: vec![EngineItem {
                    label: "Discard".into(),
                    action_type: Some("dahai".into()),
                    pais: vec!["1m".into()],
                    prob: None,
                    value: None,
                }],
            }],
            chosen: vec![MjaiEvent::None],
            chosen_index: vec![chosen_index],
        }
    }

    #[test]
    fn match_rate_rounds_to_one_decimal() {
        let decisions = vec![
            decision(1, Some(0)),
            decision(2, Some(0)),
            decision(3, Some(1)),
        ];
        assert_eq!(compute_match_rate(&decisions), Some(66.7));
        assert_eq!(compute_match_rate(&[]), None);
    }

    #[test]
    fn match_rate_prefers_reach_item_over_same_tile_discard() {
        let d = Decision {
            step: 1,
            replies: vec![EngineReply {
                title: None,
                action: MjaiEvent::None,
                items: vec![
                    EngineItem {
                        label: "Discard".into(),
                        action_type: Some("dahai".into()),
                        pais: vec!["6s".into()],
                        prob: Some(0.38),
                        value: None,
                    },
                    EngineItem {
                        label: "Riichi".into(),
                        action_type: Some("reach".into()),
                        pais: vec![],
                        prob: Some(0.30),
                        value: None,
                    },
                ],
            }],
            chosen: vec![
                MjaiEvent::Reach { actor: 0, pai: None },
                MjaiEvent::Dahai {
                    actor: 0,
                    pai: "6s".into(),
                    tsumogiri: false,
                },
            ],
            // Older records stored the matching discard row (0), but the
            // reach row is 1, so this was a deviation from the top choice.
            chosen_index: vec![Some(0)],
        };
        assert!(!decision_matches_top(&d));
    }
}
