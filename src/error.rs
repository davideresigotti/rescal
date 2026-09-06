use thiserror::Error;

#[derive(Error, Debug)]
pub enum StoreError {
    #[error("Failed to read calendar directory: {0}")]
    DirectoryRead(String),

    #[error("Failed to read file '{path}': {source}")]
    FileRead {
        path: String,
        #[source]
        source: std::io::Error,
    },

    #[error("Failed to write file '{path}': {source}")]
    FileWrite {
        path: String,
        #[source]
        source: std::io::Error,
    },

    #[error("Invalid ICS format: {0}")]
    IcsFormat(String),

    #[error("Event not found with UID '{0}'")]
    EventNotFound(String),
}

#[derive(Error, Debug)]
pub enum SyncError {
    #[error("Invalid calendar configuration: {0}")]
    Config(String),

    #[error("Authentication failure: {0}")]
    Auth(String),

    #[error("Network error communicating with '{endpoint}': {message}")]
    Network {
        endpoint: String,
        message: String,
    },
}

#[derive(Error, Debug)]
pub enum ParseError {
    #[error("Empty event input string")]
    EmptyInput,

    #[error("Invalid date format '{0}', expected YYYY-MM-DD")]
    InvalidDate(String),

    #[error("Invalid time format '{0}'")]
    InvalidTime(String),

    #[error("Invalid duration format '{0}'")]
    InvalidDuration(String),
}
