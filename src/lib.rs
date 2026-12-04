#![deny(missing_docs)]

//! Tenacity-style retrying for Rust: retry strategies over an operation
//! with stop conditions, wait policies, retry predicates, before/after
//! hooks, attempt statistics and a manual sleep clock for deterministic
//! tests. Zero dependencies.
//!
//! ```rust
//! use tenacity_guru::{Retrying, Stop, Wait};
//!
//! let mut retrying = Retrying::new()
//!     .stop(Stop::AfterAttempts(3))
//!     .wait(Wait::Fixed(10));
//! let outcome = retrying.call(|| Err::<u32, _>("boom"));
//! assert_eq!(outcome.attempts, 3);
//! ```

pub mod retry;

pub use retry::{Attempt, Outcome, RetryError, Retrying, Stop, Wait};

/// Псевдоним для операции: замыкание, возвращающее Result.
pub type Operation<T, E> = dyn FnMut() -> Result<T, E>;
