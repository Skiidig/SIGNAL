//! SIGNAL core: pure domain logic. No Tauri, no Windows APIs, no I/O beyond
//! serialization. The Tauri runtime wires these types to the platform.

pub mod activity;
pub mod arbitration;
pub mod auto_show;
pub mod bridge;
pub mod capabilities;
pub mod config;
pub mod context;
pub mod discord;
pub mod discovery;
pub mod icon;
pub mod identity;
pub mod model;
pub mod presence;
pub mod privacy;
pub mod publication;
pub mod recap;
pub mod registry;
pub mod session;
pub mod universal;
pub mod update;

pub use activity::{Activity, PresenceSnapshot};
pub use arbitration::{Arbiter, ArbitrationInput, ArbitrationResult, Candidate};
pub use config::{Config, ReconnectConfig, TransportMode};
pub use discovery::{DiscoverySnapshot, ProcessEntry};
pub use identity::{
    canonical_key, friendly_name, profile_id_for_key, AppSource, IdentityConfidence,
};
pub use model::{CapabilityLevel, Category, ConnectionState, DetectedApp, SelectionMode};
pub use registry::{Registry, ResolvedProfile};
pub use universal::{InstalledCatalog, RunningApp};
