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

/// Bumped when derived decision data changes (for example, how abortive draws
/// and preempted claim windows are classified, or a new summary metric).
/// Older records are re-derived when listed or loaded.
pub const REVIEW_REVISION: u8 = 3;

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

/// The item index the player chose for reply `ri`. A riichi declaration
/// prefers the card's reach row over a plain discard of the same tile (older
/// records stored the discard row's index).
fn chosen_item_index(decision: &Decision, ri: usize, reply: &EngineReply) -> Option<usize> {
    let chose_reach = decision
        .chosen
        .iter()
        .any(|ev| matches!(ev, MjaiEvent::Reach { .. }));
    if chose_reach {
        reply
            .items
            .iter()
            .position(item_is_reach)
            .or_else(|| decision.chosen_index.get(ri).copied().flatten())
    } else {
        decision.chosen_index.get(ri).copied().flatten()
    }
}

/// Whether the player chose the bot's top-recommended item for this decision.
pub fn decision_matches_top(decision: &Decision) -> bool {
    if decision.replies.is_empty() {
        return false;
    }
    decision
        .replies
        .iter()
        .enumerate()
        .all(|(ri, reply)| chosen_item_index(decision, ri, reply) == Some(0))
}

/// Whether the player chose a move among the reply's top three probability
/// rows whose probability is within 0.10 (10 percentage points, absolute) of
/// the top row's.
fn decision_matches_similarity(decision: &Decision) -> bool {
    if decision.replies.is_empty() {
        return false;
    }
    decision.replies.iter().enumerate().all(|(ri, reply)| {
        let Some(idx) = chosen_item_index(decision, ri, reply) else {
            return false;
        };
        let mut ranked: Vec<(usize, f64)> = reply
            .items
            .iter()
            .enumerate()
            .filter_map(|(i, item)| {
                item.prob
                    .filter(|p| p.is_finite())
                    .map(|p| (i, p))
            })
            .collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
        let Some(&(_, top)) = ranked.first() else {
            return false;
        };
        ranked
            .iter()
            .take(3)
            .any(|&(i, prob)| i == idx && prob + 1e-12 >= top - 0.10)
    })
}

fn compute_rate(decisions: &[Decision], matches: fn(&Decision) -> bool) -> Option<f64> {
    let considered: Vec<&Decision> = decisions.iter().filter(|d| !d.preempted).collect();
    if considered.is_empty() {
        return None;
    }
    let aligned = considered.iter().filter(|d| matches(d)).count();
    let pct = aligned as f64 / considered.len() as f64 * 100.0;
    Some((pct * 10.0).round() / 10.0)
}

/// Percent of decisions matching the bot's top choice, rounded to 1 decimal.
/// Decisions whose window another seat preempted are left out: our seat never
/// got to act on them.
pub fn compute_match_rate(decisions: &[Decision]) -> Option<f64> {
    compute_rate(decisions, decision_matches_top)
}

/// Percent of decisions whose chosen move was among the top three probability
/// rows and within 0.10 absolute probability of the top row's, rounded to 1
/// decimal.
pub fn compute_similarity_rate(decisions: &[Decision]) -> Option<f64> {
    compute_rate(decisions, decision_matches_similarity)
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
    /// Percentage (0–100, one decimal) of our decisions whose chosen move was
    /// among the top three probability rows and within 0.10 absolute
    /// probability of the top row's. Older records omit this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub similarity_rate: Option<f64>,
    pub event_count: usize,
    pub decision_count: usize,
    /// Which derived-decision rules produced `match_rate` and the decisions.
    /// Absent on older records, which are re-derived on first load.
    #[serde(default)]
    pub review_revision: u8,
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
    /// Another seat claimed or won on the tile this claim window offered
    /// before our seat acted. Kept for the review timeline but left out of
    /// the match rate and deviation navigation.
    #[serde(default, skip_serializing_if = "is_false")]
    pub preempted: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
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
            preempted: false,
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
    fn similarity_counts_top_three_within_absolute_ten_percent_of_top() {
        let make = |probs: &[f64], chosen_index: Option<usize>| Decision {
            step: 1,
            replies: vec![EngineReply {
                title: None,
                action: MjaiEvent::None,
                items: probs
                    .iter()
                    .enumerate()
                    .map(|(i, prob)| EngineItem {
                        label: "Discard".into(),
                        action_type: Some("dahai".into()),
                        pais: vec![format!("{i}m")],
                        prob: Some(*prob),
                        value: None,
                    })
                    .collect(),
            }],
            chosen: vec![],
            chosen_index: vec![chosen_index],
            preempted: false,
        };
        let decisions = vec![
            // Second choice: 0.09 below the top probability -> similar
            // (even though it is far below 90% of the top relative value).
            make(&[0.20, 0.11, 0.10, 0.09], Some(1)),
            // Second choice: 0.11 below the top probability -> too far.
            make(&[0.50, 0.39, 0.06, 0.05], Some(1)),
            // Fourth choice, even though its probability is within 0.10 -> not top 3.
            make(&[0.30, 0.29, 0.28, 0.27], Some(3)),
            // Top choice always qualifies.
            make(&[0.10, 0.09, 0.08, 0.07], Some(0)),
        ];
        assert_eq!(compute_match_rate(&decisions), Some(25.0));
        assert_eq!(compute_similarity_rate(&decisions), Some(50.0));

        let mut preempted = make(&[0.50, 0.46], Some(0));
        preempted.preempted = true;
        assert_eq!(compute_similarity_rate(&[preempted]), None);
    }

    #[test]
    fn preempted_decisions_are_not_in_the_match_rate() {
        let mut preempted = decision(2, Some(1));
        preempted.preempted = true;
        let decisions = vec![decision(1, Some(0)), preempted];
        assert_eq!(compute_match_rate(&decisions), Some(100.0));
        assert_eq!(
            compute_match_rate(&[{
                let mut d = decision(3, Some(1));
                d.preempted = true;
                d
            }]),
            None
        );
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
            preempted: false,
        };
        assert!(!decision_matches_top(&d));
    }
}
