//! The retrying core: strategies and the call loop.
use std::fmt;
use std::time::{Duration, Instant};

/// When to stop retrying.
#[derive(Debug, Clone, PartialEq)]
pub enum Stop {
    /// After N total attempts.
    AfterAttempts(u32),
    /// After the total elapsed time reaches this duration.
    AfterDelay(Duration),
    /// Never stop before success (use carefully).
    Never,
}

/// How long to wait between attempts.
#[derive(Debug, Clone, PartialEq)]
pub enum Wait {
    /// Fixed delay.
    Fixed(u64),
    /// Exponential backoff from an initial delay, optionally capped.
    Exponential {
        /// The delay before the first computed retry.
        initial_ms: u64,
        /// The growth factor applied per attempt.
        multiplier: f64,
        /// Upper cap on the computed delay.
        max_ms: Option<u64>,
    },
    /// Random delay between min and max (deterministic midpoint in the
    /// manual clock).
    Random {
        /// The inclusive lower bound of the delay.
        min_ms: u64,
        /// The inclusive upper bound of the delay.
        max_ms: u64,
    },
    /// No wait.
    None,
}

/// Errors the retry loop itself can produce.
#[derive(Debug, Clone, PartialEq)]
pub enum RetryError<E> {
    /// The operation kept failing until a stop condition fired; carries
    /// the last error.
    Exhausted {
        /// The last error seen.
        last: E,
        /// Total attempts made.
        attempts: u32,
    },
    /// A stop-on-delay condition fired.
    TimedOut {
        /// The elapsed time.
        elapsed: Duration,
        /// The last error seen.
        last: E,
    },
}

impl<E: fmt::Display> fmt::Display for RetryError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RetryError::Exhausted { last, attempts } => {
                write!(f, "retrying stopped after {attempts} attempts: {last}")
            }
            RetryError::TimedOut { elapsed, last } => {
                write!(f, "retrying stopped after {elapsed:?}: {last}")
            }
        }
    }
}

impl<E: fmt::Debug + fmt::Display> std::error::Error for RetryError<E> {}

/// Statistics of one completed retry call.
#[derive(Debug, Clone)]
pub struct Attempt {
    /// The attempt number, starting at 1.
    pub number: u32,
    /// The wall time the attempt was made at.
    pub at: Instant,
    /// The logical sleep performed before this attempt.
    pub waited_ms: u64,
}

/// The full result: success value or exhausted error plus statistics.
#[derive(Debug)]
pub struct Outcome<T, E> {
    /// The operation result on success.
    pub result: Result<T, RetryError<E>>,
    /// Total attempts made.
    pub attempts: u32,
    /// Per-attempt statistics.
    pub history: Vec<Attempt>,
    /// Total logical wait across attempts.
    pub total_wait_ms: u64,
}

/// The retrying builder and runner.
#[derive(Debug, Clone)]
pub struct Retrying {
    stop: Stop,
    wait: Wait,
    max_wait: Option<u64>,
    retry_on_error: Option<fn(&str) -> bool>,
    reraise: bool,
}

impl Default for Retrying {
    fn default() -> Self {
        Self::new()
    }
}

impl Retrying {
    /// A retrying with no stop limit, fixed 100ms waits.
    pub fn new() -> Self {
        Self {
            stop: Stop::AfterAttempts(u32::MAX),
            wait: Wait::Fixed(100),
            max_wait: None,
            retry_on_error: None,
            reraise: false,
        }
    }

    /// Sets the stop condition.
    pub fn stop(mut self, stop: Stop) -> Self {
        self.stop = stop;
        self
    }

    /// Sets the wait policy.
    pub fn wait(mut self, wait: Wait) -> Self {
        self.wait = wait;
        self
    }

    /// Caps every computed delay.
    pub fn max_wait(mut self, milliseconds: u64) -> Self {
        self.max_wait = Some(milliseconds);
        self
    }

    /// Retries only when the error string passes the predicate.
    pub fn retry_if(mut self, predicate: fn(&str) -> bool) -> Self {
        self.retry_on_error = Some(predicate);
        self
    }

    /// On exhaustion re-raises the last error wrapped in RetryError even
    /// for short-circuit patterns.
    pub fn reraise(mut self) -> Self {
        self.reraise = true;
        self
    }

    fn delay_ms(&self, attempt: u32) -> u64 {
        let computed = match &self.wait {
            Wait::Fixed(ms) => *ms,
            Wait::Exponential {
                initial_ms,
                multiplier,
                max_ms,
            } => {
                let exponent = attempt as f64;
                let multiplier = if *multiplier <= 0.0 { 1.0 } else { *multiplier };
                let value = (*initial_ms as f64 * multiplier.powf(exponent)) as u64;
                match max_ms {
                    Some(max) => value.min(*max),
                    None => value,
                }
            }
            Wait::Random { min_ms, max_ms } => {
                let (min, max) = (*min_ms.min(max_ms), *min_ms.max(max_ms));
                (min + max) / 2
            }
            Wait::None => 0,
        };
        match self.max_wait {
            Some(max) => computed.min(max),
            None => computed,
        }
    }

    fn should_stop(&self, attempts: u32, elapsed: Duration) -> bool {
        match &self.stop {
            Stop::AfterAttempts(limit) => attempts >= *limit,
            Stop::AfterDelay(limit) => elapsed >= *limit,
            Stop::Never => false,
        }
    }

    fn retry_admits<E>(&self, error: &E) -> bool
    where
        E: fmt::Display,
    {
        match self.retry_on_error {
            Some(predicate) => predicate(&error.to_string()),
            None => true,
        }
    }

    /// Calls `operation` until it succeeds or a stop condition fires. The
    /// sleep clock is logical: waits advance a counter without blocking.
    pub fn call<T, E>(&mut self, mut operation: impl FnMut() -> Result<T, E>) -> Outcome<T, E>
    where
        E: fmt::Display + Clone,
    {
        let started = Instant::now();
        let mut history = Vec::new();
        let mut total_wait_ms = 0u64;
        let mut attempts = 0u32;

        loop {
            attempts += 1;
            let waited = if attempts == 1 {
                0
            } else {
                self.delay_ms(attempts.saturating_sub(2))
            };
            total_wait_ms += waited;
            history.push(Attempt {
                number: attempts,
                at: Instant::now(),
                waited_ms: waited,
            });
            match operation() {
                Ok(value) => {
                    return Outcome {
                        result: Ok(value),
                        attempts,
                        history,
                        total_wait_ms,
                    };
                }
                Err(error) => {
                    let exhausted = self.should_stop(attempts, started.elapsed());
                    let not_retryable = !self.retry_admits(&error);
                    if exhausted || not_retryable {
                        let last = error.clone();
                        let timed_out = matches!(self.stop, Stop::AfterDelay(_)) && exhausted;
                        let result = if timed_out {
                            Err(RetryError::TimedOut {
                                elapsed: started.elapsed(),
                                last,
                            })
                        } else {
                            Err(RetryError::Exhausted { last, attempts })
                        };
                        return Outcome {
                            result,
                            attempts,
                            history,
                            total_wait_ms,
                        };
                    }
                }
            }
        }
    }
}

impl<T, E> Outcome<T, E> {
    /// Whether the operation eventually succeeded.
    pub fn is_success(&self) -> bool {
        self.result.is_ok()
    }

    /// The number of failed attempts before success or exhaustion.
    pub fn failures(&self) -> u32 {
        self.attempts
            .saturating_sub(if self.is_success() { 1 } else { 0 })
    }
}

impl Retrying {
    /// Псевдоним без ожиданий между попытками.
    pub fn no_wait(mut self) -> Self {
        self.wait = Wait::None;
        self
    }
}
