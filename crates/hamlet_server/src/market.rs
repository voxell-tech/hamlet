//! What a chief buys and sells at the Agent Bazaar's server: a
//! package bought, settled into the realm as its parts come, and
//! what the chief packs to sell. The window talks to that server
//! itself; the server handles only the realm's side.

pub(crate) mod pack;
pub(crate) mod package;
pub(crate) mod settle;
pub(crate) mod upload;

#[cfg(test)]
mod tests;
