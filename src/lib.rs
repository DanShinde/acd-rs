//! Read Rockwell Studio 5000 / RSLogix 5000 `.ACD` project files.
//!
//! This is a Rust port of [hutcheb/acd](https://github.com/hutcheb/acd)
//! (Apache-2.0). The binary layouts come from that project's code and Kaitai
//! specs; see `NOTICE`.

pub mod archive;
pub mod comments;
pub mod comps;
pub mod dat;
pub mod db;
pub mod error;
pub mod l5x;
pub mod nameless;
pub mod region_map;
pub mod rx;
pub mod sbregion;
#[cfg(test)]
mod testutil;

pub use archive::{Archive, Entry};
pub use dat::Dat;
pub use error::{Error, Result};
