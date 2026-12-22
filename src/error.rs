use std::io;

/// Errors from reading an ACD file.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("not a Rockwell ACD file: {0}")]
    NotAcd(String),
    #[error("malformed ACD: {0}")]
    Malformed(String),
    #[error("file {0:?} is not in the archive")]
    MissingEntry(String),
}

pub type Result<T> = std::result::Result<T, Error>;
