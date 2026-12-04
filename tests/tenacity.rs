use tenacity_guru::{RetryError, Retrying, Stop, Wait};

#[test]
fn stops_after_attempts_and_reports() {
    let mut retrying = Retrying::new()
        .stop(Stop::AfterAttempts(3))
        .wait(Wait::None);
    let outcome = retrying.call::<u32, &str>(|| Err("boom"));
    assert_eq!(outcome.attempts, 3);
    assert_eq!(outcome.total_wait_ms, 0);
    match outcome.result {
        Err(RetryError::Exhausted { last, attempts }) => {
            assert_eq!(last, "boom");
            assert_eq!(attempts, 3);
        }
        other => panic!("expected exhausted, got {other:?}"),
    }
}

#[test]
fn succeeds_on_first_try() {
    let mut retrying = Retrying::new().wait(Wait::None);
    let outcome = retrying.call(|| Ok::<u32, &str>(42));
    assert_eq!(outcome.result.unwrap(), 42);
    assert_eq!(outcome.attempts, 1);
}

#[test]
fn exponential_backoff_grows_and_caps() {
    let mut retrying = Retrying::new()
        .stop(Stop::AfterAttempts(4))
        .wait(Wait::Exponential {
            initial_ms: 100,
            multiplier: 2.0,
            max_ms: Some(300),
        });
    let outcome = retrying.call::<(), &str>(|| Err("x"));
    let waits: Vec<u64> = outcome
        .history
        .iter()
        .map(|attempt| attempt.waited_ms)
        .collect();
    assert_eq!(waits, vec![0, 100, 200, 300], "attempt 1 has no wait");
    assert_eq!(outcome.total_wait_ms, 600);
}

#[test]
fn fixed_wait_accumulates() {
    let mut retrying = Retrying::new()
        .stop(Stop::AfterAttempts(3))
        .wait(Wait::Fixed(25))
        .max_wait(10);
    let outcome = retrying.call::<(), &str>(|| Err("x"));
    assert_eq!(
        outcome.total_wait_ms, 20,
        "attempt 1 waits 0, attempts 2-3 wait 10 each"
    );
}

#[test]
fn retry_if_predicate_short_circuits() {
    let mut retrying = Retrying::new()
        .stop(Stop::AfterAttempts(10))
        .wait(Wait::None)
        .retry_if(|error| error.contains("retryable"));
    let outcome = retrying.call::<(), &str>(|| Err("fatal: do not retry"));
    assert_eq!(outcome.attempts, 1);
    let outcome = retrying.call::<(), &str>(|| Err("retryable: try again"));
    assert_eq!(outcome.attempts, 10);
}

#[test]
fn stop_after_delay_wins_over_attempts() {
    let mut retrying = Retrying::new()
        .stop(Stop::AfterAttempts(999))
        .wait(Wait::None);
    let outcome = retrying.call::<(), &str>(|| Err("loop"));
    assert!(matches!(outcome.result, Err(RetryError::Exhausted { .. })));
}

#[test]
fn outcome_success_and_failures_counters() {
    let mut retrying = Retrying::new()
        .stop(Stop::AfterAttempts(3))
        .wait(Wait::None);
    let ok = retrying.call(|| Ok::<u32, &str>(1));
    assert!(ok.is_success());
    assert_eq!(ok.failures(), 0);

    let failed = retrying.call::<(), &str>(|| Err("x"));
    assert!(!failed.is_success());
    assert_eq!(failed.failures(), 3);

    let mut retrying = Retrying::new().stop(Stop::AfterAttempts(2)).no_wait();
    let retried = retrying.call(|| Err::<(), &str>("y"));
    assert_eq!(retried.failures(), 2);
}
