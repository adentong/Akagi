//! On-disk store for recorded games and their annotations.
//!
//! Layout under `<config_dir>/review/`:
//!
//! ```text
//! index.json          `Vec<GameSummary>`, newest first
//! games/<id>.json     one `GameFile`
//! notes/<id>.json     `{ "<step>": "text" }`
//! ```
//!
//! Every write goes through a temporary file and a rename so a crash mid-write
//! cannot leave a half-written game or index behind.

use super::types::{
    compute_match_rate, compute_similarity_rate, model_from_title, prefer_model, Decision,
    GameDetail, GameFile, GameSummary, REVIEW_REVISION,
};
use anyhow::{bail, Context, Result};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use tracing::warn;

#[derive(Debug, Clone)]
pub struct ReviewStore {
    root: PathBuf,
}

impl ReviewStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn index_path(&self) -> PathBuf {
        self.root.join("index.json")
    }

    fn game_path(&self, id: &str) -> PathBuf {
        self.root.join("games").join(format!("{id}.json"))
    }

    fn notes_path(&self, id: &str) -> PathBuf {
        self.root.join("notes").join(format!("{id}.json"))
    }

    /// Every recorded game, newest first.
    pub fn list(&self) -> Result<Vec<GameSummary>> {
        let path = self.index_path();
        match std::fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<Vec<GameSummary>>(&bytes) {
                Ok(mut list) => {
                    self.refresh_records(&mut list);
                    Ok(sorted(list))
                }
                Err(e) => {
                    warn!(
                        "history: unreadable index.json ({e}); rebuilding from games/"
                    );
                    self.rebuild_index()
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(e).with_context(|| format!("read {}", path.display())),
        }
    }

    /// Rebuild `index.json` by reading the summary of every game file. Used
    /// when the index is missing or corrupt.
    fn rebuild_index(&self) -> Result<Vec<GameSummary>> {
        let dir = self.root.join("games");
        let mut out = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for entry in rd.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("json") {
                    continue;
                }
                match std::fs::read(&path)
                    .ok()
                    .and_then(|b| serde_json::from_slice::<GameFile>(&b).ok())
                {
                    Some(mut game) => {
                        if game.summary.review_revision < REVIEW_REVISION {
                            super::recorder::rederive_game(&mut game);
                            if let Err(e) = self.write_game(&game) {
                                warn!("history: could not upgrade game {}: {e:#}", game.summary.id);
                            }
                        }
                        enrich_summary(&mut game.summary, &game.decisions);
                        out.push(game.summary);
                    }
                    None => warn!("history: skipping unreadable game {}", path.display()),
                }
            }
        }
        let list = sorted(out);
        // Best-effort: a failed rewrite still returns the list.
        if let Err(e) = self.write_index(&list) {
            warn!("history: could not rewrite index.json: {e:#}");
        }
        Ok(list)
    }

    fn write_index(&self, list: &[GameSummary]) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(list).context("encode index.json")?;
        write_atomic(&self.index_path(), &bytes)
    }

    fn write_game(&self, game: &GameFile) -> Result<()> {
        let id = &game.summary.id;
        check_id(id)?;
        let bytes = serde_json::to_vec(game).context("encode game record")?;
        write_atomic(&self.game_path(id), &bytes)
    }

    /// Persist one finished game and add/refresh its index entry.
    pub fn save(&self, game: &GameFile) -> Result<()> {
        let id = &game.summary.id;
        self.write_game(game)?;

        let mut list = self.list().unwrap_or_default();
        list.retain(|g| g.id != *id);
        list.push(game.summary.clone());
        self.write_index(&sorted(list))
    }

    /// Load one game with its annotations. `Ok(None)` when it does not exist.
    pub fn load(&self, id: &str) -> Result<Option<GameDetail>> {
        check_id(id)?;
        let path = self.game_path(id);
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e).with_context(|| format!("read {}", path.display())),
        };
        let mut game: GameFile = serde_json::from_slice(&bytes)
            .with_context(|| format!("parse {}", path.display()))?;
        if game.summary.review_revision < REVIEW_REVISION {
            super::recorder::rederive_game(&mut game);
            if let Err(e) = self.write_game(&game) {
                warn!("history: could not upgrade game {id}: {e:#}");
            }
        }
        enrich_summary(&mut game.summary, &game.decisions);
        let notes = self.load_notes(id).unwrap_or_default();
        Ok(Some(GameDetail { game, notes }))
    }

    /// Upgrade game records written by an older review revision and recover
    /// older records' missing `model` / `match_rate` summary fields.
    fn refresh_records(&self, list: &mut [GameSummary]) {
        let mut changed = false;
        for g in list.iter_mut() {
            let needs_revision = g.review_revision < REVIEW_REVISION;
            let needs_fields =
                g.model.is_none() || g.match_rate.is_none() || g.similarity_rate.is_none();
            if !needs_revision && !needs_fields {
                continue;
            }
            let Ok(bytes) = std::fs::read(self.game_path(&g.id)) else {
                continue;
            };
            let Ok(mut game) = serde_json::from_slice::<GameFile>(&bytes) else {
                continue;
            };
            if needs_revision {
                if game.summary.review_revision < REVIEW_REVISION {
                    if game.summary.model.is_none() {
                        game.summary.model = g.model.clone();
                    }
                    super::recorder::rederive_game(&mut game);
                    enrich_summary(&mut game.summary, &game.decisions);
                    if let Err(e) = self.write_game(&game) {
                        warn!("history: could not upgrade game {}: {e:#}", g.id);
                        continue;
                    }
                } else {
                    enrich_summary(&mut game.summary, &game.decisions);
                }
                *g = game.summary;
                changed = true;
            } else {
                enrich_summary(g, &game.decisions);
            }
        }
        if changed {
            if let Err(e) = self.write_index(list) {
                warn!("history: could not rewrite index.json: {e:#}");
            }
        }
    }

    pub fn load_notes(&self, id: &str) -> Result<BTreeMap<usize, String>> {
        check_id(id)?;
        let path = self.notes_path(id);
        match std::fs::read(&path) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes).unwrap_or_default()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
            Err(e) => Err(e).with_context(|| format!("read {}", path.display())),
        }
    }

    /// Set (or, for empty `text`, clear) the note on one step. Autosaved from
    /// the review window on blur.
    pub fn save_note(&self, id: &str, step: usize, text: &str) -> Result<()> {
        check_id(id)?;
        let mut notes = self.load_notes(id)?;
        let trimmed = text.trim();
        if trimmed.is_empty() {
            notes.remove(&step);
        } else {
            notes.insert(step, trimmed.to_string());
        }
        if notes.is_empty() {
            // No notes left: remove the file rather than keep an empty map.
            match std::fs::remove_file(self.notes_path(id)) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e).context("remove empty notes file"),
            }
        } else {
            let bytes = serde_json::to_vec_pretty(&notes).context("encode notes")?;
            write_atomic(&self.notes_path(id), &bytes)?;
        }
        Ok(())
    }

    /// Delete a game and its annotations.
    pub fn delete(&self, id: &str) -> Result<()> {
        check_id(id)?;
        for path in [self.game_path(id), self.notes_path(id)] {
            match std::fs::remove_file(&path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e).with_context(|| format!("remove {}", path.display())),
            }
        }
        let mut list = self.list().unwrap_or_default();
        let before = list.len();
        list.retain(|g| g.id != id);
        if list.len() != before || self.index_path().exists() {
            self.write_index(&list)?;
        }
        Ok(())
    }
}

fn sorted(mut list: Vec<GameSummary>) -> Vec<GameSummary> {
    list.sort_by(|a, b| b.started_at.cmp(&a.started_at).then_with(|| b.id.cmp(&a.id)));
    list
}

fn infer_model(decisions: &[Decision]) -> Option<String> {
    let mut model = None;
    for decision in decisions {
        for reply in &decision.replies {
            if let Some(title) = reply.title.as_deref() {
                if let Some(candidate) = model_from_title(title) {
                    prefer_model(&mut model, candidate);
                }
            }
        }
    }
    model
}

fn enrich_summary(summary: &mut GameSummary, decisions: &[Decision]) {
    if summary.model.is_none() {
        summary.model = infer_model(decisions);
    }
    if summary.match_rate.is_none() {
        summary.match_rate = compute_match_rate(decisions);
    }
    if summary.similarity_rate.is_none() {
        summary.similarity_rate = compute_similarity_rate(decisions);
    }
}

/// Ids double as file names, so only plain ASCII is accepted.
fn check_id(id: &str) -> Result<()> {
    let ok = !id.is_empty()
        && id.len() <= 80
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !ok {
        bail!("invalid history game id {id:?}");
    }
    Ok(())
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("create {}", parent.display()))?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, bytes).with_context(|| format!("write {}", tmp.display()))?;
    std::fs::rename(&tmp, path).with_context(|| format!("rename to {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Platform;
    use crate::review::types::{Decision, EngineItem, EngineReply};
    use crate::schema::MjaiEvent;

    fn sample(id: &str) -> GameFile {
        GameFile {
            summary: GameSummary {
                id: id.into(),
                started_at: "2026-12-15T19:35:12+09:00".into(),
                ended_at: "2026-12-15T19:50:00+09:00".into(),
                platform: Platform::RiichiCity,
                num_players: 4,
                our_seat: Some(2),
                names: vec!["a".into(), "b".into(), "c".into(), "d".into()],
                final_scores: Some(vec![30000, 25000, 25000, 20000]),
                final_ranks: Some(vec![1, 2, 3, 4]),
                our_rank: Some(3),
                bot: "akagi-native".into(),
                model: Some("4p-test".into()),
                match_rate: Some(100.0),
                similarity_rate: Some(100.0),
                event_count: 3,
                decision_count: 1,
                review_revision: REVIEW_REVISION,
            },
            events: vec![
                MjaiEvent::StartGame {
                    names: vec!["a".into(), "b".into(), "c".into(), "d".into()],
                    kyoku_first: None,
                    aka_flag: None,
                    id: Some(2),
                    num_players: 4,
                },
                MjaiEvent::Tsumo {
                    actor: 2,
                    pai: "3p".into(),
                },
                MjaiEvent::Dahai {
                    actor: 2,
                    pai: "3p".into(),
                    tsumogiri: true,
                },
            ],
            decisions: vec![Decision {
                step: 1,
                replies: vec![EngineReply {
                    title: Some("t".into()),
                    action: MjaiEvent::Dahai {
                        actor: 2,
                        pai: "3p".into(),
                        tsumogiri: true,
                    },
                    items: vec![EngineItem {
                        label: "Discard".into(),
                        action_type: Some("dahai".into()),
                        pais: vec!["3p".into()],
                        prob: Some(0.9),
                        value: Some("90%".into()),
                    }],
                }],
                chosen: vec![MjaiEvent::Dahai {
                    actor: 2,
                    pai: "3p".into(),
                    tsumogiri: true,
                }],
                chosen_index: vec![Some(0)],
                preempted: false,
            }],
        }
    }

    #[test]
    fn save_list_load_delete_round_trip() {
        let tmp = tempfile::TempDir::new().unwrap();
        let store = ReviewStore::new(tmp.path().join("review"));
        assert!(store.list().unwrap().is_empty());

        let game = sample("20261215-193512-123");
        store.save(&game).unwrap();

        let list = store.list().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, game.summary.id);
        assert_eq!(list[0].platform, Platform::RiichiCity);

        let loaded = store.load(&game.summary.id).unwrap().expect("game");
        assert_eq!(loaded.game, game);
        assert!(loaded.notes.is_empty());

        store.delete(&game.summary.id).unwrap();
        assert!(store.list().unwrap().is_empty());
        assert!(store.load(&game.summary.id).unwrap().is_none());
    }

    #[test]
    fn notes_are_loaded_with_the_game_and_editable() {
        let tmp = tempfile::TempDir::new().unwrap();
        let store = ReviewStore::new(tmp.path());
        let id = "20261215-193512-123";
        store.save(&sample(id)).unwrap();

        store.save_note(id, 2, "should have played 4p").unwrap();
        store.save_note(id, 5, "  good call  ").unwrap();
        let notes = store.load_notes(id).unwrap();
        assert_eq!(notes.get(&2).map(String::as_str), Some("should have played 4p"));
        assert_eq!(notes.get(&5).map(String::as_str), Some("good call"));

        // Edit then clear: the file goes away once the last note is removed.
        store.save_note(id, 2, "edited").unwrap();
        assert_eq!(
            store.load_notes(id).unwrap().get(&2).map(String::as_str),
            Some("edited")
        );
        store.save_note(id, 2, "").unwrap();
        store.save_note(id, 5, "   ").unwrap();
        assert!(store.load_notes(id).unwrap().is_empty());
        assert!(!store.notes_path(id).exists());

        let loaded = store.load(id).unwrap().unwrap();
        assert!(loaded.notes.is_empty());
    }

    #[test]
    fn index_is_rebuilt_when_corrupt() {
        let tmp = tempfile::TempDir::new().unwrap();
        let store = ReviewStore::new(tmp.path());
        store.save(&sample("20261215-193512-123")).unwrap();
        std::fs::write(store.index_path(), b"not json").unwrap();
        let list = store.list().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "20261215-193512-123");
    }

    #[test]
    fn list_and_load_infer_model_for_legacy_records() {
        let tmp = tempfile::TempDir::new().unwrap();
        let store = ReviewStore::new(tmp.path());
        let id = "20261215-193512-123";
        let mut game = sample(id);
        game.summary.model = None;
        game.summary.match_rate = None;
        game.decisions[0].replies[0].title = Some("Akagi · 4p-mushin-v3".into());
        game.decisions[0].chosen_index.push(Some(0));
        game.decisions[0].replies.push(EngineReply {
            title: Some("Akagi · Local".into()),
            action: MjaiEvent::None,
            items: vec![],
        });
        store.save(&game).unwrap();

        let list = store.list().unwrap();
        assert_eq!(list[0].model.as_deref(), Some("4p-mushin-v3"));
        assert_eq!(list[0].match_rate, Some(100.0));
        let loaded = store.load(id).unwrap().unwrap();
        assert_eq!(
            loaded.game.summary.model.as_deref(),
            Some("4p-mushin-v3")
        );
        assert_eq!(loaded.game.summary.match_rate, Some(100.0));
    }

    #[test]
    fn outdated_records_are_rederived_on_list_and_load() {
        let tmp = tempfile::TempDir::new().unwrap();
        let store = ReviewStore::new(tmp.path());
        let id = "20261215-193512-123";
        let mut game = sample(id);
        game.summary.review_revision = 0;
        game.summary.match_rate = Some(0.0);
        game.summary.event_count = 4;
        game.events = vec![
            MjaiEvent::StartGame {
                names: vec!["a".into(), "b".into(), "c".into(), "d".into()],
                kyoku_first: None,
                aka_flag: None,
                id: Some(2),
                num_players: 4,
            },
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
                catch_up: 0,
            },
            MjaiEvent::Dahai {
                actor: 1,
                pai: "4m".into(),
                tsumogiri: false,
            },
            MjaiEvent::Hora {
                actor: 0,
                target: 1,
                deltas: Some(vec![0, -3900, 0, 3900]),
                ura_markers: None,
            },
        ];
        game.decisions[0].step = 2;
        game.decisions[0].chosen = Vec::new();
        game.decisions[0].chosen_index = vec![Some(1)];
        game.decisions[0].preempted = false;
        game.decisions[0].replies[0].action = MjaiEvent::Chi {
            actor: 2,
            target: 1,
            pai: "4m".into(),
            consumed: ["3m".into(), "5m".into()],
        };
        game.decisions[0].replies[0].items = vec![
            EngineItem {
                label: "Chi".into(),
                action_type: Some("chi".into()),
                pais: vec!["4m".into(), "3m".into(), "5m".into()],
                prob: Some(0.77),
                value: None,
            },
            EngineItem {
                label: "Pass".into(),
                action_type: Some("none".into()),
                pais: vec![],
                prob: Some(0.23),
                value: None,
            },
        ];
        store.save(&game).unwrap();

        let list = store.list().unwrap();
        assert_eq!(list[0].review_revision, REVIEW_REVISION);
        assert_eq!(list[0].match_rate, None);
        let loaded = store.load(id).unwrap().unwrap();
        assert!(loaded.game.decisions[0].preempted);
        assert!(loaded.game.decisions[0].chosen.is_empty());
        assert_eq!(loaded.game.decisions[0].chosen_index, vec![Some(1)]);
        assert_eq!(loaded.game.summary.review_revision, REVIEW_REVISION);
        assert_eq!(loaded.game.summary.match_rate, None);
    }

    #[test]
    fn rejects_path_escaping_ids() {
        let tmp = tempfile::TempDir::new().unwrap();
        let store = ReviewStore::new(tmp.path());
        assert!(store.load("../evil").is_err());
        assert!(store.save_note("a/b", 1, "x").is_err());
        assert!(store.delete("").is_err());
    }
}
