//! Game history: records every complete game the bot watched (all seats'
//! events plus the engine's live move list for our decisions) so the History
//! tab can list them and the review window can replay them with annotations.
//!
//! Storage lives beside the config (`<config_dir>/review/`) so it moves with
//! the app folder. See [`store::ReviewStore`].

pub mod recorder;
pub mod store;
pub mod types;

pub use store::ReviewStore;
pub use types::{Decision, EngineItem, EngineReply, GameDetail, GameFile, GameSummary};
