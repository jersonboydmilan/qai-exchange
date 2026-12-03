//! QXP overlay: a self-addressed, end-to-end encrypted network that runs over
//! the internet or without it.
//!
//! * [`identity`]: keys and key-derived addresses (no IP, DNS or registry).
//! * [`wire`]: the link frame format.
//! * [`e2e`]: end-to-end sealing and application messages.
//! * [`node`]: links, signed announces, routing and store-and-forward.
//! * [`site`]: serving a node's published files.
//! * [`gateway`]: local HTTP gateway for browsers and the CLI.

pub mod e2e;
pub mod gateway;
pub mod identity;
pub mod node;
pub mod site;
pub mod wire;

pub use identity::Address;
pub use node::{Config, Node};
