//! Thin single-threaded `tokio` bridge for synchronous CLIs calling async
//! forge clients.

use std::io;

use thiserror::Error;
use tokio::runtime::{Builder, Runtime};

/// Failure constructing the single-threaded Tokio runtime.
#[derive(Debug, Error)]
#[error("initialize single-threaded blocking runtime: {source}")]
pub struct BlockingError {
    /// Underlying OS/Tokio runtime creation error.
    #[source]
    pub source: io::Error,
}

/// Runs async forge client futures to completion on a dedicated
/// current-thread Tokio runtime without requiring callers to adopt
/// `#[tokio::main]`.
#[derive(Debug)]
pub struct BlockingRunner {
    runtime: Runtime,
}

impl BlockingRunner {
    /// Constructs a new single-threaded Tokio runtime with I/O and timer
    /// drivers enabled.
    ///
    /// # Errors
    ///
    /// Returns [`BlockingError`] if OS I/O driver initialization fails.
    pub fn new() -> Result<Self, BlockingError> {
        let runtime = Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(BlockingError::from)?;
        Ok(Self { runtime })
    }

    /// Executes `future` to completion on the current thread.
    pub fn block_on<F: Future>(&self, future: F) -> F::Output {
        self.runtime.block_on(future)
    }
}

impl From<io::Error> for BlockingError {
    fn from(source: io::Error) -> Self {
        Self { source }
    }
}
