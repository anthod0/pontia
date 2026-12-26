#[cfg(feature = "inference")]
mod assets;
#[cfg(feature = "inference")]
mod engine;
pub mod fts;
#[cfg(feature = "semantic")]
pub mod semantic;
#[cfg(feature = "semantic")]
mod vector;
#[cfg(feature = "semantic")]
mod worker;

#[cfg(feature = "inference")]
pub use assets::{AssetManager, asset_bytes, purge_assets};
#[cfg(feature = "semantic")]
pub use vector::{DIM, MODEL, VECTOR_BYTES, cosine, decode, quantize};
#[cfg(feature = "semantic")]
pub use worker::EmbedWorkerSupervisor;
#[cfg(feature = "inference")]
pub use worker::run_worker;
