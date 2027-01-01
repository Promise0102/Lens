//! Settings transactions run synchronously on the settings worker. Each call
//! borrows the host's I/O ports only until it returns; the Rust service owns
//! the confirmed configuration, startup intent and unresolved runtime errors.
use crate::widgets::{
    paint::{Wide, Writer},
    wire::{Ptr, Sink, Str},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

mod codec;
mod features;
mod game;
mod manifest;
mod mifi;
mod queue;
mod service;
mod startup;
#[cfg(test)]
mod tests;
mod wire;
