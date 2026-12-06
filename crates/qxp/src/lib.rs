//! QXP overlay: a self-addressed, end-to-end encrypted network that runs over
//! the internet or without it.
//!
//! * [`identity`]: keys and key-derived addresses (no IP, DNS or registry).
//! * [`wire`]: the link frame format.
//! * [`link`]: encrypted, mutually authenticated links (Noise NN + Ed25519).
//! * [`serial`]: the same links over lossy byte streams: serial ports,
//!   radio modems and Bluetooth serial, for machines with no IP network.
//! * [`e2e`]: end-to-end sealing and application messages.
//! * [`node`]: links, signed announces, routing and store-and-forward.
//! * [`site`]: serving a node's published files.
//! * [`blob`]: large files as hash trees, fetched from any node that holds them.
//! * [`names`]: signed name records under an owner's key.
//! * [`jobs`]: signed job requests and receipts, for running services on
//!   other nodes (not VCX: see the module docs).
//! * [`gateway`]: local HTTP gateway for browsers and the CLI.
//! * [`fieldtest`]: the recorded multi-machine test behind `qxp fieldtest`.
//!
//! Threat model: `docs/overlay-threat-model.md`.

#![forbid(unsafe_code)]

pub mod blob;
pub mod e2e;
pub mod fieldtest;
pub mod gateway;
pub mod identity;
pub mod jobs;
pub mod link;
pub mod names;
pub mod node;
pub mod serial;
pub mod site;
pub mod wire;

pub use identity::Address;
pub use names::{NameRecord, Target};
pub use node::{
    now_ms, BlobInfo, Config, Delivery, FetchReport, JobCtx, JobInfo, NameInfo, Node, OutboxItem,
    Service,
};
