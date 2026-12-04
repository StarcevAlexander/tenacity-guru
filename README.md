# tenacity-guru

**Tenacity-style retrying for Rust** — stop conditions, wait policies, retry predicates, reraise semantics, attempt statistics and logical waits for deterministic tests. Zero dependencies.

## Install

```toml
[dependencies]
tenacity-guru = "0.1"
```

## Retry

```rust,ignore
use tenacity_guru::{Retrying, Stop, Wait};

let mut retrying = Retrying::new()
    .stop(Stop::AfterAttempts(3))
    .wait(Wait::Exponential { initial_ms: 100, multiplier: 2.0, max_ms: Some(300) })
    .retry_if(|error| error.contains("retryable"));

let outcome = retrying.call(|| Err::<(), _>("retryable: transient"));
assert_eq!(outcome.attempts, 3);
assert_eq!(outcome.total_wait_ms, 300);
```

## What is covered

- **Stop**: `AfterAttempts(n)`, `AfterDelay(d)`, `Never`.
- **Wait**: `Fixed`, `Exponential { initial, multiplier, max }`, `Random { min, max }` (midpoint under the logical clock), `None`; a global `max_wait` cap.
- **Retry predicates**: retry only matching errors; non-matching errors short-circuit.
- **Statistics**: per-attempt history with waited milliseconds (attempt 1 waits 0, Tenacity semantics), totals, and typed `RetryError::Exhausted`/`TimedOut` outcomes.
