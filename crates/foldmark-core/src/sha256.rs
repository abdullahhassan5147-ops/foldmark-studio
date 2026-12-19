//! SHA-256 lives in foldmark-embed (the lower crate) so pack loading
//! can verify pinned hashes without a dependency cycle. This shim
//! keeps the historical `foldmark_core::sha256` path working.
pub use foldmark_embed::sha256::*;
