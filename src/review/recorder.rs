//! Records complete games for the History tab.
//!
//! Subscribes to the post-tracker mjai bus (every event all seats produced)
//! and the engine-reply bus (every bot reply, anchored to the tracked event
//! that triggered it). A game is kept only when the bot was running (at least
//! one engine reply), the game was seen from its `StartGame`, it was not
//! rebuilt from a mid-hand rejoin, and it ended `Confirmed`.

use super::store::ReviewStore;
use super::types::{
    compute_match_rate, compute_similarity_rate, model_from_title, prefer_model, Decision,
    EngineItem, EngineReply, GameFile, GameSummary, REVIEW_REVISION,
};
use crate::config::{AppConfig, Platform};
use crate::event_bus::{EngineReply as BusReply, TrackedEvent};
use crate::schema::{GameEndReason, MjaiEvent};
use chrono::Local;
use std::collections::BTreeMap;
use std::sync::Arc;
use tokio::sync::{broadcast, RwLock};
use tracing::{debug, warn};

pub async fn run(
    store: ReviewStore,
    config: Arc<RwLock<AppConfig>>,
    mut events: broadcast::Receiver<TrackedEvent>,
    mut replies: broadcast::Receiver<BusReply>,
) {
    let mut recorder = Recorder::default();
    loop {
        // Bias the event side: a reply is always sent after its trigger event
        // was published, and biased selection drains queued events first so
        // `EndGame` is never overtaken by the reply sentinel it produces.
        tokio::select! {
            biased;
            ev = events.recv() => match ev {
                Ok(tracked) => {
                    let event = tracked.event;
                    // The platform is the settings selection at game start
                    // (the recorder does not infer it from the wire).
                    let platform = if matches!(event, MjaiEvent::StartGame { .. }) {
                        config.read().await.platform.kind
                    } else {
                        Platform::default()
                    };
                    if let Some(game) = recorder.on_event(event, platform) {
                        if let Err(e) = store.save(&game) {
                            warn!("history: could not save game {}: {e:#}", game.summary.id);
                        }
                    }
                }
                Err(broadcast::error::RecvError::Lagged(n)) => {
                    warn!("history: event bus lagged by {n}; dropping the game in progress");
                    recorder.reset();
                }
                Err(broadcast::error::RecvError::Closed) => return,
            },
            rep = replies.recv() => match rep {
                Ok(r) => {
                    if let Some(game) = recorder.on_reply(r) {
                        if let Err(e) = store.save(&game) {
                            warn!("history: could not save game {}: {e:#}", game.summary.id);
                        }
                    }
                }
                Err(broadcast::error::RecvError::Lagged(n)) => {
                    warn!("history: engine reply bus lagged by {n}");
                }
                Err(broadcast::error::RecvError::Closed) => return,
            },
        }
    }
}

struct Pending {
    platform: Platform,
    num_players: u8,
    our_seat: Option<u8>,
    names: Vec<String>,
    started_at: String,
    ended_at: String,
    game_id: String,
    events: Vec<MjaiEvent>,
    /// Engine replies keyed by the index (within `events`) of the tracked
    /// event that triggered them.
    replies: BTreeMap<u64, Vec<BusReply>>,
    /// Set when an opening rebuild was seen: the game started before this
    /// app attached, so it is not a complete record.
    partial: bool,
    final_scores: Option<Vec<i32>>,
    final_ranks: Option<Vec<u8>>,
    end_reason: Option<GameEndReason>,
    bot: String,
    model: Option<String>,
}

impl Pending {
    fn push_reply(&mut self, r: BusReply) {
        if self.bot.is_empty() {
            self.bot = r.bot.clone();
        }
        if let Some(candidate) = extract_model(&r.meta) {
            prefer_model(&mut self.model, candidate);
        }
        self.replies.entry(r.trigger_seq).or_default().push(r);
    }
}

#[derive(Default)]
struct Recorder {
    current: Option<Pending>,
    /// A game whose `EndGame` event arrived. It waits here until the bot
    /// manager publishes the reply for `EndGame`, which is sent after every
    /// earlier engine reply and proves the game's decisions are all in. The
    /// next game's `StartGame` may already be buffered in `current` while old
    /// replies still land here.
    finishing: Option<Pending>,
}

impl Recorder {
    fn reset(&mut self) {
        self.current = None;
        self.finishing = None;
    }

    /// Feed one tracked event. Returns the finished game when this event
    /// closed a qualifying game (normally finalization waits for the
    /// `EndGame` engine reply, in [`Self::on_reply`]).
    fn on_event(&mut self, event: MjaiEvent, platform: Platform) -> Option<GameFile> {
        if let MjaiEvent::StartGame {
            names,
            id,
            num_players,
            ..
        } = &event
        {
            // A new table always replaces whatever was buffered. A game that
            // already ended stays in `finishing` until its end reply arrives.
            self.current = Some(Pending {
                platform,
                num_players: *num_players,
                our_seat: *id,
                names: names.clone(),
                started_at: Local::now().to_rfc3339(),
                ended_at: String::new(),
                game_id: String::new(),
                events: vec![event],
                replies: BTreeMap::new(),
                partial: false,
                final_scores: None,
                final_ranks: None,
                end_reason: None,
                bot: String::new(),
                model: None,
            });
            return None;
        }
        let p = self.current.as_mut()?;
        match &event {
            MjaiEvent::StartKyoku { catch_up, .. } if *catch_up > 0 => p.partial = true,
            _ => {}
        }
        p.events.push(event.clone());
        if let MjaiEvent::EndGame {
            reason,
            final_scores,
            final_ranks,
        } = &event
        {
            let end = Local::now();
            p.ended_at = end.to_rfc3339();
            p.game_id = format!(
                "{}-{:03}",
                end.format("%Y%m%d-%H%M%S"),
                end.timestamp_subsec_millis()
            );
            p.final_scores = final_scores.clone();
            p.final_ranks = final_ranks.clone();
            p.end_reason = Some(*reason);
            if self.finishing.is_some() {
                warn!("history: previous game never got its end reply; dropping it");
            }
            self.finishing = self.current.take();
        }
        None
    }

    /// Feed one engine reply. Returns the finished game when this reply is
    /// the sentinel for a pending `EndGame`.
    fn on_reply(&mut self, r: BusReply) -> Option<GameFile> {
        if self.finishing.is_some() {
            if r.end_of_game {
                let p = self.finishing.take()?;
                return build_game(p);
            }
            // A finishing game that never produced a reply before `EndGame`
            // was watched without a bot (or the manager was started mid-game),
            // so it can never qualify. Route replies to the next game instead
            // of letting a stuck entry swallow them.
            let route_to_next = self
                .finishing
                .as_ref()
                .is_some_and(|p| p.replies.is_empty())
                && self.current.is_some();
            if route_to_next {
                if let Some(next) = self.current.as_mut() {
                    next.push_reply(r);
                }
                return None;
            }
            if let Some(p) = self.finishing.as_mut() {
                p.push_reply(r);
            }
            return None;
        }
        if let Some(p) = self.current.as_mut() {
            if r.end_of_game && p.end_reason.is_some() {
                let p = self.current.take()?;
                return build_game(p);
            }
            p.push_reply(r);
        }
        None
    }
}

fn build_game(p: Pending) -> Option<GameFile> {
    let reason = p.end_reason?;
    // Complete games the bot followed from the start only.
    if p.partial || reason != GameEndReason::Confirmed || p.replies.is_empty() {
        debug!(
            "history: not saving game (partial={} reason={reason:?} replies={})",
            p.partial,
            p.replies.len()
        );
        return None;
    }
    let seat = p.our_seat?;
    if !matches!(p.events.first(), Some(MjaiEvent::StartGame { .. })) {
        return None;
    }

    let mut decisions = Vec::new();
    for (&seq, list) in &p.replies {
        let idx = usize::try_from(seq).ok()?;
        let Some(trigger) = p.events.get(idx) else {
            continue;
        };
        if !is_decision_trigger(trigger) {
            continue;
        }
        let replies: Vec<EngineReply> = list.iter().filter_map(parse_reply).collect();
        if replies.is_empty() {
            continue;
        }
        let (chosen, preempted) = resolve_chosen(&p.events, idx, seat);
        let chosen_index: Vec<Option<usize>> = replies
            .iter()
            .map(|r| chosen_item_index(&r.items, &chosen))
            .collect();
        let _ = trigger;
        decisions.push(Decision {
            step: idx,
            replies,
            chosen,
            chosen_index,
            preempted,
        });
    }
    decisions.sort_by_key(|d| d.step);

    let (final_scores, final_ranks) = if p.final_scores.is_some() && p.final_ranks.is_some() {
        (p.final_scores, p.final_ranks)
    } else if let Some((scores, ranks)) = derive_final_standings(&p.events) {
        (Some(scores), Some(ranks))
    } else {
        (p.final_scores, p.final_ranks)
    };
    let our_rank = final_ranks
        .as_ref()
        .and_then(|r| r.get(seat as usize))
        .copied();
    let match_rate = compute_match_rate(&decisions);
    let similarity_rate = compute_similarity_rate(&decisions);
    let summary = GameSummary {
        id: p.game_id,
        started_at: p.started_at,
        ended_at: p.ended_at,
        platform: p.platform,
        num_players: p.num_players,
        our_seat: Some(seat),
        names: p.names,
        final_scores,
        final_ranks,
        our_rank,
        bot: p.bot,
        model: p.model,
        match_rate,
        similarity_rate,
        event_count: p.events.len(),
        decision_count: decisions.len(),
        review_revision: REVIEW_REVISION,
    };
    Some(GameFile {
        summary,
        events: p.events,
        decisions,
    })
}

/// Re-derive chosen moves and match rate from the stored events and replies.
/// Used to upgrade records written by an older review revision.
pub(super) fn rederive_game(game: &mut GameFile) {
    if let Some(seat) = game.summary.our_seat {
        for decision in &mut game.decisions {
            let (chosen, preempted) = resolve_chosen(&game.events, decision.step, seat);
            decision.chosen_index = decision
                .replies
                .iter()
                .map(|r| chosen_item_index(&r.items, &chosen))
                .collect();
            decision.chosen = chosen;
            decision.preempted = preempted;
        }
        game.summary.match_rate = compute_match_rate(&game.decisions);
        game.summary.similarity_rate = compute_similarity_rate(&game.decisions);
    }
    if game.summary.final_scores.is_none() || game.summary.final_ranks.is_none() {
        if let Some((scores, ranks)) = derive_final_standings(&game.events) {
            if let Some(seat) = game.summary.our_seat {
                game.summary.our_rank = ranks.get(seat as usize).copied();
            }
            game.summary.final_scores = Some(scores);
            game.summary.final_ranks = Some(ranks);
        }
    }
    game.summary.review_revision = REVIEW_REVISION;
}

/// Reconstruct final standings from a game whose bridge sent `EndGame`
/// without scores (Tenhou, Riichi City). Start from the final hand's
/// `StartKyoku` scores, subtract riichi deposits, then apply that hand's
/// `Hora`/`Ryukyoku` deltas once. Returns scores in seat order and ranks
/// (1 = first; ties break by lower seat index).
fn derive_final_standings(events: &[MjaiEvent]) -> Option<(Vec<i32>, Vec<u8>)> {
    let start = events
        .iter()
        .rposition(|e| matches!(e, MjaiEvent::StartKyoku { .. }))?;
    let MjaiEvent::StartKyoku {
        scores,
        num_players,
        ..
    } = &events[start]
    else {
        return None;
    };
    if scores.len() != usize::from(*num_players) {
        return None;
    }
    let mut scores = scores.clone();
    let mut settled = false;
    for event in &events[start + 1..] {
        match event {
            MjaiEvent::Reach { actor, .. } => {
                if let Some(score) = scores.get_mut(usize::from(*actor)) {
                    *score -= 1000;
                }
            }
            MjaiEvent::Hora {
                deltas: Some(deltas),
                ..
            }
            | MjaiEvent::Ryukyoku {
                deltas: Some(deltas),
            } => {
                if settled {
                    continue;
                }
                if deltas.len() != scores.len() {
                    return None;
                }
                for (score, delta) in scores.iter_mut().zip(deltas) {
                    *score += *delta;
                }
                settled = true;
            }
            MjaiEvent::EndGame { .. } => break,
            _ => {}
        }
    }
    if !settled {
        return None;
    }
    let mut order: Vec<usize> = (0..scores.len()).collect();
    order.sort_by(|&a, &b| scores[b].cmp(&scores[a]).then_with(|| a.cmp(&b)));
    let mut ranks = vec![0u8; scores.len()];
    for (i, &seat) in order.iter().enumerate() {
        ranks[seat] = (i + 1) as u8;
    }
    Some((scores, ranks))
}

/// Events the bot is asked about only as a formality (closing events, hand
/// boundaries) are not decisions worth listing.
fn is_decision_trigger(ev: &MjaiEvent) -> bool {
    !matches!(
        ev,
        MjaiEvent::StartGame { .. }
            | MjaiEvent::StartKyoku { .. }
            | MjaiEvent::EndKyoku
            | MjaiEvent::EndGame { .. }
            | MjaiEvent::Hora { .. }
            | MjaiEvent::Ryukyoku { deltas: Some(_) }
            | MjaiEvent::Dora { .. }
            | MjaiEvent::ReachAccepted { .. }
            | MjaiEvent::None
    )
}

/// Whether `ev` opens a claim window for `seat` on another seat's tile.
fn opens_claim_window(ev: &MjaiEvent, seat: u8) -> bool {
    matches!(
        ev,
        MjaiEvent::Dahai { actor, .. }
            | MjaiEvent::Kakan { actor, .. }
            | MjaiEvent::Ankan { actor, .. }
            | MjaiEvent::Kita { actor, .. }
            if *actor != seat
    )
}

/// The action(s) the player actually played for the decision triggered at
/// `trigger`: the next own-seat action before the window moves on. A riichi
/// declaration yields `[Reach, Dahai]`; a pass yields an empty list. The
/// boolean is true when another seat claimed or won on the offered tile
/// before our seat could act (the decision is then left out of the match rate).
fn resolve_chosen(events: &[MjaiEvent], trigger: usize, seat: u8) -> (Vec<MjaiEvent>, bool) {
    let mut out = Vec::new();
    let mut preempted = false;
    let own_draw = matches!(
        events.get(trigger),
        Some(MjaiEvent::Tsumo { actor, .. }) if *actor == seat
    );
    let claim_window = events
        .get(trigger)
        .is_some_and(|ev| opens_claim_window(ev, seat));
    for ev in events.iter().skip(trigger + 1) {
        match ev {
            MjaiEvent::StartGame { .. }
            | MjaiEvent::StartKyoku { .. }
            | MjaiEvent::EndKyoku
            | MjaiEvent::EndGame { .. }
            | MjaiEvent::Tsumo { .. } => break,
            MjaiEvent::Hora { actor, .. } => {
                if *actor == seat {
                    out.push(ev.clone());
                } else if claim_window {
                    preempted = true;
                }
                break;
            }
            MjaiEvent::Ryukyoku { deltas } => {
                // A nine-terminal abortive draw declared on our own draw can
                // come back as a result event carrying zero deltas (HoloMahjong
                // and Riichi City do this); it was still our chosen action.
                if own_draw || deltas.is_none() {
                    out.push(MjaiEvent::Ryukyoku { deltas: None });
                }
                break;
            }
            MjaiEvent::Dahai { actor, .. } => {
                if *actor == seat {
                    out.push(ev.clone());
                }
                break;
            }
            MjaiEvent::Reach { actor, .. } => {
                if *actor == seat {
                    out.push(ev.clone());
                    // Keep scanning: the declaring discard follows.
                } else {
                    break;
                }
            }
            MjaiEvent::Chi { actor, .. }
            | MjaiEvent::Pon { actor, .. }
            | MjaiEvent::Daiminkan { actor, .. } => {
                if *actor == seat {
                    out.push(ev.clone());
                } else if claim_window {
                    preempted = true;
                }
                break;
            }
            MjaiEvent::Ankan { actor, .. }
            | MjaiEvent::Kakan { actor, .. }
            | MjaiEvent::Kita { actor, .. } => {
                if *actor == seat {
                    out.push(ev.clone());
                }
                break;
            }
            MjaiEvent::Dora { .. } | MjaiEvent::ReachAccepted { .. } | MjaiEvent::None => {}
        }
    }
    (out, preempted)
}

/// The model name a bot's card title advertises, if any. Built-in cards look
/// like `Akagi · <model>`; the prefix is stripped so the table shows just the
/// model id.
fn extract_model(meta: &Option<serde_json::Value>) -> Option<String> {
    let title = meta.as_ref()?.get("show")?.get("title")?.as_str()?;
    model_from_title(title)
}

/// Turn one bot reply's `meta.show` into a structured reply.
fn parse_reply(r: &BusReply) -> Option<EngineReply> {
    let show = r.meta.as_ref()?.get("show")?;
    let title = show
        .get("title")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let items: Vec<EngineItem> = show
        .get("items")?
        .as_array()?
        .iter()
        .filter_map(parse_item)
        .collect();
    if items.is_empty() {
        return None;
    }
    Some(EngineReply {
        title,
        action: r.action.clone(),
        items,
    })
}

fn parse_item(v: &serde_json::Value) -> Option<EngineItem> {
    let label = v.get("label")?.as_str()?.to_string();
    let action_type = v
        .get("type")
        .and_then(|x| x.as_str())
        .map(str::to_string);
    let pais = v
        .get("pais")
        .and_then(|x| x.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|p| p.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let prob = v.get("prob").and_then(|x| x.as_f64());
    let value = v.get("value").and_then(|x| x.as_str()).map(str::to_string);
    Some(EngineItem {
        label,
        action_type,
        pais,
        prob,
        value,
    })
}

fn chosen_item_index(items: &[EngineItem], chosen: &[MjaiEvent]) -> Option<usize> {
    // Declaring riichi is the move even though `chosen` also contains the
    // follow-up discard; when the card lists both that discard and a reach
    // option, the reach option must be the highlighted one.
    if chosen
        .iter()
        .any(|ev| matches!(ev, MjaiEvent::Reach { .. }))
    {
        if let Some(i) = items
            .iter()
            .position(|item| item_kind(item) == Some("reach"))
        {
            return Some(i);
        }
    }
    items.iter().position(|item| item_matches(item, chosen))
}

fn item_kind(item: &EngineItem) -> Option<&str> {
    if let Some(t) = item.action_type.as_deref() {
        return Some(t);
    }
    match item.label.as_str() {
        "Discard" => Some("dahai"),
        "Riichi" => Some("reach"),
        "Pon" => Some("pon"),
        "Chi" => Some("chi"),
        "Kan" => Some("kan"),
        "Ankan" => Some("ankan"),
        "Kakan" => Some("kakan"),
        "Hora" => Some("hora"),
        "Ryukyoku" => Some("ryukyoku"),
        "Kita" => Some("kita"),
        "Pass" => Some("none"),
        _ => None,
    }
}

fn item_matches(item: &EngineItem, chosen: &[MjaiEvent]) -> bool {
    let kind = item_kind(item);
    if chosen.is_empty() {
        return kind == Some("none");
    }
    chosen.iter().any(|ev| match ev {
        MjaiEvent::Dahai { pai, .. } => {
            kind == Some("dahai") && (item.pais.is_empty() || item.pais.iter().any(|p| p == pai))
        }
        MjaiEvent::Reach { .. } => kind == Some("reach"),
        MjaiEvent::Chi { .. } => kind == Some("chi"),
        MjaiEvent::Pon { .. } => kind == Some("pon"),
        MjaiEvent::Daiminkan { .. } => matches!(kind, Some("kan") | Some("daiminkan")),
        MjaiEvent::Ankan { .. } => matches!(kind, Some("ankan") | Some("kan")),
        MjaiEvent::Kakan { .. } => matches!(kind, Some("kakan") | Some("kan")),
        MjaiEvent::Hora { .. } => kind == Some("hora"),
        MjaiEvent::Ryukyoku { .. } => kind == Some("ryukyoku"),
        MjaiEvent::Kita { .. } => kind == Some("kita"),
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::MjaiEvent;

    fn reply(trigger_seq: u64, action: MjaiEvent, items: serde_json::Value) -> BusReply {
        BusReply {
            trigger_seq,
            bot: "akagi-native".into(),
            action,
            meta: Some(serde_json::json!({
                "show": { "title": "Akagi · test", "items": items }
            })),
            end_of_game: false,
        }
    }

    fn start_game() -> MjaiEvent {
        MjaiEvent::StartGame {
            names: vec!["a".into(), "b".into(), "c".into(), "d".into()],
            kyoku_first: None,
            aka_flag: None,
            id: Some(2),
            num_players: 4,
        }
    }

    fn start_kyoku(catch_up: usize) -> MjaiEvent {
        MjaiEvent::StartKyoku {
            bakaze: "E".into(),
            dora_marker: "1m".into(),
            kyoku: 1,
            honba: 0,
            kyotaku: 0,
            oya: 0,
            scores: vec![25_000; 4],
            tehais: vec![vec!["?".into(); 13]; 4],
            num_players: 4,
            catch_up,
        }
    }

    fn end_game(reason: GameEndReason) -> MjaiEvent {
        MjaiEvent::EndGame {
            reason,
            final_scores: Some(vec![30_000, 25_000, 25_000, 20_000]),
            final_ranks: Some(vec![1, 2, 3, 4]),
        }
    }

    /// Push `EndGame` and then the sentinel reply the bot manager sends for it.
    fn finish(rec: &mut Recorder, reason: GameEndReason) -> Option<GameFile> {
        rec.on_event(end_game(reason), Platform::default());
        let end_seq = rec.finishing.as_ref().map(|p| (p.events.len() - 1) as u64)?;
        rec.on_reply(BusReply {
            trigger_seq: end_seq,
            bot: "akagi-native".into(),
            action: MjaiEvent::None,
            meta: None,
            end_of_game: true,
        })
    }

    #[test]
    fn records_a_discard_decision_with_its_engine_list() {
        let mut rec = Recorder::default();
        assert!(rec.on_event(start_game(), Platform::RiichiCity).is_none());
        assert!(rec.on_event(start_kyoku(0), Platform::RiichiCity).is_none());
        let tsumo = MjaiEvent::Tsumo {
            actor: 2,
            pai: "3p".into(),
        };
        rec.on_event(tsumo, Platform::RiichiCity);
        let chosen = MjaiEvent::Dahai {
            actor: 2,
            pai: "3p".into(),
            tsumogiri: true,
        };
        rec.on_reply(reply(
            2,
            chosen.clone(),
            serde_json::json!([
                {"label": "Discard", "type": "dahai", "pais": ["3p"], "prob": 0.9, "value": "90%"},
                {"label": "Discard", "type": "dahai", "pais": ["4p"], "prob": 0.1, "value": "10%"}
            ]),
        ));
        // Event index 3 is the discard.
        assert!(rec.on_event(chosen.clone(), Platform::RiichiCity).is_none());
        let game = finish(&mut rec, GameEndReason::Confirmed).expect("game saved");
        assert_eq!(game.summary.platform, Platform::RiichiCity);
        assert_eq!(game.summary.our_seat, Some(2));
        assert_eq!(game.summary.our_rank, Some(3));
        assert_eq!(game.summary.bot, "akagi-native");
        assert_eq!(game.summary.model.as_deref(), Some("test"));
        assert_eq!(game.summary.match_rate, Some(100.0));
        assert_eq!(game.decisions.len(), 1);
        let d = &game.decisions[0];
        assert_eq!(d.step, 2);
        assert_eq!(d.chosen, vec![chosen]);
        assert_eq!(d.chosen_index, vec![Some(0)]);
        assert_eq!(d.replies[0].title.as_deref(), Some("Akagi · test"));
        assert_eq!(d.replies[0].items[1].prob, Some(0.1));
    }

    #[test]
    fn reach_turn_keeps_both_replies_and_matches_each() {
        let mut rec = Recorder::default();
        rec.on_event(start_game(), Platform::Majsoul);
        rec.on_event(start_kyoku(0), Platform::Majsoul);
        rec.on_event(
            MjaiEvent::Tsumo {
                actor: 2,
                pai: "3p".into(),
            },
            Platform::Majsoul,
        );
        rec.on_reply(reply(
            2,
            MjaiEvent::Reach {
                actor: 2,
                pai: None,
            },
            serde_json::json!([
                {"label": "Riichi", "type": "reach", "prob": 0.8, "value": "80%"},
                {"label": "Pass", "type": "none", "prob": 0.2, "value": "20%"}
            ]),
        ));
        rec.on_reply(reply(
            2,
            MjaiEvent::Dahai {
                actor: 2,
                pai: "3p".into(),
                tsumogiri: false,
            },
            serde_json::json!([
                {"label": "Discard", "type": "dahai", "pais": ["3p"], "prob": 0.7, "value": "70%"},
                {"label": "Discard", "type": "dahai", "pais": ["5m"], "prob": 0.3, "value": "30%"}
            ]),
        ));
        rec.on_event(
            MjaiEvent::Reach {
                actor: 2,
                pai: None,
            },
            Platform::Majsoul,
        );
        rec.on_event(
            MjaiEvent::Dahai {
                actor: 2,
                pai: "3p".into(),
                tsumogiri: false,
            },
            Platform::Majsoul,
        );
        let game = finish(&mut rec, GameEndReason::Confirmed).unwrap();
        let d = &game.decisions[0];
        assert_eq!(d.replies.len(), 2);
        assert_eq!(
            d.chosen,
            vec![
                MjaiEvent::Reach {
                    actor: 2,
                    pai: None
                },
                MjaiEvent::Dahai {
                    actor: 2,
                    pai: "3p".into(),
                    tsumogiri: false
                }
            ]
        );
        assert_eq!(d.chosen_index, vec![Some(0), Some(0)]);
    }

    #[test]
    fn pass_on_a_call_window_has_empty_chosen_and_matches_the_pass_item() {
        let mut rec = Recorder::default();
        rec.on_event(start_game(), Platform::Tenhou);
        rec.on_event(start_kyoku(0), Platform::Tenhou);
        rec.on_event(
            MjaiEvent::Dahai {
                actor: 1,
                pai: "5p".into(),
                tsumogiri: false,
            },
            Platform::Tenhou,
        );
        rec.on_reply(reply(
            2,
            MjaiEvent::None,
            serde_json::json!([
                {"label": "Pass", "type": "none", "prob": 0.87, "value": "87%"},
                {"label": "Pon", "type": "pon", "pais": ["5p", "5p", "5p"], "prob": 0.13, "value": "13%"}
            ]),
        ));
        // Next player draws: our claim window is over.
        rec.on_event(
            MjaiEvent::Tsumo {
                actor: 3,
                pai: "?".into(),
            },
            Platform::Tenhou,
        );
        let game = finish(&mut rec, GameEndReason::Confirmed).unwrap();
        let d = &game.decisions[0];
        assert!(d.chosen.is_empty());
        assert_eq!(d.chosen_index, vec![Some(0)]);
    }

    #[test]
    fn skips_terminated_partial_and_botless_games() {
        // Terminated end.
        let mut rec = Recorder::default();
        rec.on_event(start_game(), Platform::Majsoul);
        rec.on_event(start_kyoku(0), Platform::Majsoul);
        rec.on_reply(reply(
            1,
            MjaiEvent::Dahai {
                actor: 2,
                pai: "3p".into(),
                tsumogiri: true,
            },
            serde_json::json!([{"label": "Discard", "type": "dahai", "pais": ["3p"], "prob": 1.0}]),
        ));
        assert!(finish(&mut rec, GameEndReason::Terminated).is_none());

        // Rebuilt opening (mid-hand rejoin).
        let mut rec = Recorder::default();
        rec.on_event(start_game(), Platform::Majsoul);
        rec.on_event(start_kyoku(5), Platform::Majsoul);
        rec.on_reply(reply(
            1,
            MjaiEvent::Dahai {
                actor: 2,
                pai: "3p".into(),
                tsumogiri: true,
            },
            serde_json::json!([{"label": "Discard", "type": "dahai", "pais": ["3p"], "prob": 1.0}]),
        ));
        assert!(finish(&mut rec, GameEndReason::Confirmed).is_none());

        // No bot replied.
        let mut rec = Recorder::default();
        rec.on_event(start_game(), Platform::Majsoul);
        rec.on_event(start_kyoku(0), Platform::Majsoul);
        assert!(finish(&mut rec, GameEndReason::Confirmed).is_none());
    }

    #[test]
    fn closing_event_replies_are_not_decisions() {
        let mut rec = Recorder::default();
        rec.on_event(start_game(), Platform::Majsoul);
        rec.on_event(start_kyoku(0), Platform::Majsoul);
        let hora = MjaiEvent::Hora {
            actor: 1,
            target: 2,
            deltas: Some(vec![0, 8000, -8000, 0]),
            ura_markers: None,
        };
        rec.on_event(hora, Platform::Majsoul);
        rec.on_reply(reply(
            2,
            MjaiEvent::None,
            serde_json::json!([{"label": "Pass", "type": "none", "prob": 1.0}]),
        ));
        rec.on_reply(reply(
            1,
            MjaiEvent::Dahai {
                actor: 2,
                pai: "3p".into(),
                tsumogiri: true,
            },
            serde_json::json!([{"label": "Discard", "type": "dahai", "pais": ["3p"], "prob": 1.0}]),
        ));
        let game = finish(&mut rec, GameEndReason::Confirmed).unwrap();
        // Only the reply anchored to event 1 (StartKyoku) — wait: StartKyoku
        // is also not a decision trigger, so no decisions at all.
        assert!(game.decisions.is_empty());
    }

    #[test]
    fn finishing_game_waits_for_its_late_replies_across_the_next_start_game() {
        let mut rec = Recorder::default();
        rec.on_event(start_game(), Platform::Majsoul);
        rec.on_event(start_kyoku(0), Platform::Majsoul);
        rec.on_event(
            MjaiEvent::Tsumo {
                actor: 2,
                pai: "3p".into(),
            },
            Platform::Majsoul,
        );
        rec.on_event(
            MjaiEvent::Dahai {
                actor: 2,
                pai: "3p".into(),
                tsumogiri: true,
            },
            Platform::Majsoul,
        );
        // EndGame arrives before the bot answered event 2.
        rec.on_event(end_game(GameEndReason::Confirmed), Platform::Majsoul);
        // The late reply lands on the finishing game.
        assert!(rec
            .on_reply(reply(
                2,
                MjaiEvent::Dahai {
                    actor: 2,
                    pai: "3p".into(),
                    tsumogiri: true,
                },
                serde_json::json!([{"label": "Discard", "type": "dahai", "pais": ["3p"], "prob": 1.0}]),
            ))
            .is_none());
        // The next table's StartGame is already on the event bus.
        rec.on_event(start_game(), Platform::Majsoul);
        rec.on_event(start_kyoku(0), Platform::Majsoul);
        // Game 1's EndGame reply (index 4) finalizes game 1 with its decision.
        let game1 = rec
            .on_reply(BusReply {
                trigger_seq: 4,
                bot: "akagi-native".into(),
                action: MjaiEvent::None,
                meta: None,
                end_of_game: true,
            })
            .expect("game 1 finalized");
        assert_eq!(game1.decisions.len(), 1);
        assert_eq!(game1.decisions[0].step, 2);
        assert_eq!(game1.decisions[0].chosen_index, vec![Some(0)]);

        // Game 2 records normally afterwards.
        rec.on_event(
            MjaiEvent::Tsumo {
                actor: 2,
                pai: "4p".into(),
            },
            Platform::Majsoul,
        );
        rec.on_event(
            MjaiEvent::Dahai {
                actor: 2,
                pai: "4p".into(),
                tsumogiri: true,
            },
            Platform::Majsoul,
        );
        rec.on_reply(reply(
            2,
            MjaiEvent::Dahai {
                actor: 2,
                pai: "4p".into(),
                tsumogiri: true,
            },
            serde_json::json!([{"label": "Discard", "type": "dahai", "pais": ["4p"], "prob": 1.0}]),
        ));
        let game2 = finish(&mut rec, GameEndReason::Confirmed).expect("game 2 finalized");
        assert_eq!(game2.decisions.len(), 1);
        assert_eq!(game2.decisions[0].step, 2);
        assert_eq!(game2.decisions[0].chosen_index, vec![Some(0)]);
    }

    #[test]
    fn botless_game_does_not_swallow_the_next_games_replies() {
        let mut rec = Recorder::default();
        // Game 1 ended without a bot running: no reply (and no end sentinel)
        // will ever arrive for it.
        rec.on_event(start_game(), Platform::Majsoul);
        rec.on_event(start_kyoku(0), Platform::Majsoul);
        rec.on_event(end_game(GameEndReason::Confirmed), Platform::Majsoul);

        // The bot is started for game 2.
        rec.on_event(start_game(), Platform::Majsoul);
        rec.on_event(start_kyoku(0), Platform::Majsoul);
        rec.on_event(
            MjaiEvent::Tsumo {
                actor: 2,
                pai: "3p".into(),
            },
            Platform::Majsoul,
        );
        rec.on_event(
            MjaiEvent::Dahai {
                actor: 2,
                pai: "3p".into(),
                tsumogiri: true,
            },
            Platform::Majsoul,
        );
        assert!(rec
            .on_reply(reply(
                2,
                MjaiEvent::Dahai {
                    actor: 2,
                    pai: "3p".into(),
                    tsumogiri: true,
                },
                serde_json::json!([{"label": "Discard", "type": "dahai", "pais": ["3p"], "prob": 1.0}]),
            ))
            .is_none());
        let game = finish(&mut rec, GameEndReason::Confirmed).expect("game 2 saved");
        assert_eq!(game.decisions.len(), 1);
        assert_eq!(game.decisions[0].chosen_index, vec![Some(0)]);
    }

    #[test]
    fn riichi_declaration_highlights_reach_item_over_same_tile_discard() {
        let mut rec = Recorder::default();
        rec.on_event(start_game(), Platform::Majsoul);
        rec.on_event(start_kyoku(0), Platform::Majsoul);
        rec.on_event(
            MjaiEvent::Tsumo {
                actor: 2,
                pai: "2m".into(),
            },
            Platform::Majsoul,
        );
        rec.on_reply(reply(
            2,
            MjaiEvent::Dahai {
                actor: 2,
                pai: "6s".into(),
                tsumogiri: false,
            },
            serde_json::json!([
                {"label": "Discard", "type": "dahai", "pais": ["6s"], "prob": 0.38, "value": "38%"},
                {"label": "Riichi", "type": "reach", "prob": 0.30, "value": "30%"},
                {"label": "Discard", "type": "dahai", "pais": ["9p"], "prob": 0.25, "value": "25%"}
            ]),
        ));
        rec.on_event(
            MjaiEvent::Reach {
                actor: 2,
                pai: None,
            },
            Platform::Majsoul,
        );
        rec.on_event(
            MjaiEvent::Dahai {
                actor: 2,
                pai: "6s".into(),
                tsumogiri: false,
            },
            Platform::Majsoul,
        );
        let game = finish(&mut rec, GameEndReason::Confirmed).unwrap();
        let d = &game.decisions[0];
        assert_eq!(
            d.chosen,
            vec![
                MjaiEvent::Reach {
                    actor: 2,
                    pai: None
                },
                MjaiEvent::Dahai {
                    actor: 2,
                    pai: "6s".into(),
                    tsumogiri: false
                }
            ]
        );
        assert_eq!(d.chosen_index, vec![Some(1)]);
        assert_eq!(game.summary.match_rate, Some(0.0));
    }

    #[test]
    fn model_prefers_a_named_model_over_the_local_title() {
        let mut rec = Recorder::default();
        rec.on_event(start_game(), Platform::Majsoul);
        rec.on_event(start_kyoku(0), Platform::Majsoul);
        for (seq, title) in [(1, "Akagi · Local"), (2, "Akagi · 4p-x")] {
            rec.on_reply(BusReply {
                trigger_seq: seq,
                bot: "akagi-native".into(),
                action: MjaiEvent::None,
                meta: Some(serde_json::json!({
                    "show": {
                        "title": title,
                        "items": [{"label": "Pass", "type": "none", "prob": 0.5}]
                    }
                })),
                end_of_game: false,
            });
        }
        let game = finish(&mut rec, GameEndReason::Confirmed).unwrap();
        assert_eq!(game.summary.model.as_deref(), Some("4p-x"));
    }

    #[test]
    fn abortive_draw_on_own_draw_matches_even_with_result_deltas() {
        let mut rec = Recorder::default();
        rec.on_event(start_game(), Platform::HoloMahjong);
        rec.on_event(start_kyoku(0), Platform::HoloMahjong);
        rec.on_event(
            MjaiEvent::Tsumo {
                actor: 2,
                pai: "P".into(),
            },
            Platform::HoloMahjong,
        );
        rec.on_reply(reply(
            2,
            MjaiEvent::Ryukyoku { deltas: None },
            serde_json::json!([
                {"label": "Ryukyoku", "type": "ryukyoku", "prob": 0.999, "value": "100%"},
                {"label": "Discard", "type": "dahai", "pais": ["E"], "prob": 0.001, "value": "0%"}
            ]),
        ));
        // HoloMahjong's OnPingju always carries deltas, even on kyuushu.
        rec.on_event(
            MjaiEvent::Ryukyoku {
                deltas: Some(vec![0, 0, 0, 0]),
            },
            Platform::HoloMahjong,
        );
        let game = finish(&mut rec, GameEndReason::Confirmed).unwrap();
        let d = &game.decisions[0];
        assert_eq!(d.chosen, vec![MjaiEvent::Ryukyoku { deltas: None }]);
        assert_eq!(d.chosen_index, vec![Some(0)]);
        assert!(!d.preempted);
        assert_eq!(game.summary.match_rate, Some(100.0));
    }

    #[test]
    fn preempted_claim_window_is_left_out_of_the_match_rate() {
        let mut rec = Recorder::default();
        rec.on_event(start_game(), Platform::HoloMahjong);
        rec.on_event(start_kyoku(0), Platform::HoloMahjong);
        // Step 2: our own discard, aligned with the bot's top suggestion.
        rec.on_event(
            MjaiEvent::Tsumo {
                actor: 2,
                pai: "3p".into(),
            },
            Platform::HoloMahjong,
        );
        let chosen = MjaiEvent::Dahai {
            actor: 2,
            pai: "3p".into(),
            tsumogiri: true,
        };
        rec.on_reply(reply(
            2,
            chosen.clone(),
            serde_json::json!([
                {"label": "Discard", "type": "dahai", "pais": ["3p"], "prob": 0.9, "value": "90%"}
            ]),
        ));
        rec.on_event(chosen, Platform::HoloMahjong);
        // Step 4: opponent's discard offers chi; another seat wins on it first.
        rec.on_event(
            MjaiEvent::Dahai {
                actor: 1,
                pai: "4m".into(),
                tsumogiri: false,
            },
            Platform::HoloMahjong,
        );
        rec.on_reply(reply(
            4,
            MjaiEvent::Chi {
                actor: 2,
                target: 1,
                pai: "4m".into(),
                consumed: ["3m".into(), "5m".into()],
            },
            serde_json::json!([
                {"label": "Chi", "type": "chi", "pais": ["4m", "3m", "5m"], "prob": 0.77, "value": "77%"},
                {"label": "Pass", "type": "none", "prob": 0.23, "value": "23%"}
            ]),
        ));
        rec.on_event(
            MjaiEvent::Hora {
                actor: 0,
                target: 1,
                deltas: Some(vec![0, -3900, 0, 3900]),
                ura_markers: None,
            },
            Platform::HoloMahjong,
        );
        let game = finish(&mut rec, GameEndReason::Confirmed).unwrap();
        assert_eq!(game.decisions.len(), 2);
        let preempted = &game.decisions[1];
        assert_eq!(preempted.step, 4);
        assert!(preempted.chosen.is_empty());
        assert_eq!(preempted.chosen_index, vec![Some(1)]);
        assert!(preempted.preempted);
        // The aligned discard is the only counted decision.
        assert_eq!(game.summary.match_rate, Some(100.0));
    }

    #[test]
    fn tenhou_endgame_without_scores_derives_final_standings_from_last_hand() {
        let mut rec = Recorder::default();
        rec.on_event(start_game(), Platform::Tenhou);
        rec.on_event(start_kyoku(0), Platform::Tenhou);
        rec.on_event(
            MjaiEvent::Reach {
                actor: 2,
                pai: None,
            },
            Platform::Tenhou,
        );
        rec.on_reply(reply(
            2,
            MjaiEvent::Reach {
                actor: 2,
                pai: None,
            },
            serde_json::json!([
                {"label": "Riichi", "type": "reach", "prob": 0.8, "value": "80%"}
            ]),
        ));
        rec.on_event(
            MjaiEvent::Hora {
                actor: 2,
                target: 3,
                deltas: Some(vec![0, 0, 6000, -5000]),
                ura_markers: None,
            },
            Platform::Tenhou,
        );
        rec.on_event(MjaiEvent::EndKyoku, Platform::Tenhou);
        rec.on_event(
            MjaiEvent::EndGame {
                reason: GameEndReason::Confirmed,
                final_scores: None,
                final_ranks: None,
            },
            Platform::Tenhou,
        );
        let end_seq = (rec.finishing.as_ref().expect("finishing").events.len() - 1) as u64;
        let game = rec
            .on_reply(BusReply {
                trigger_seq: end_seq,
                bot: "akagi-native".into(),
                action: MjaiEvent::None,
                meta: None,
                end_of_game: true,
            })
            .expect("game saved");
        assert_eq!(
            game.summary.final_scores,
            Some(vec![25_000, 25_000, 30_000, 20_000])
        );
        assert_eq!(game.summary.final_ranks, Some(vec![2, 3, 1, 4]));
        assert_eq!(game.summary.our_rank, Some(1));
    }
}
