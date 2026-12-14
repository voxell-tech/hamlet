//! The bazaar server's routes the window calls, written by `oas3-gen`
//! from `openapi.json`; `regenerate.sh` writes it again.

#[rustfmt::skip]
mod client;
mod support;
#[rustfmt::skip]
mod types;

pub use client::*;
pub use types::*;
