//! Koris session protocol, client and server.
#![allow(clippy::result_large_err)]
#[cfg(feature = "client")]
pub use koris_client as client;
pub use koris_protocol as protocol;
#[cfg(feature = "server")]
pub mod server;

// Shared integration-test fixtures also run inside the crate.
#[cfg(test)]
extern crate self as koris;
#[cfg(all(test,feature="server"))]
#[path="../tests/domain/mod.rs"]
mod domain;
