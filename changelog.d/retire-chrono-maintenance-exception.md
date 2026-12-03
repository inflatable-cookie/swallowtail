Retire the chrono maintenance exception: `cbor-diag` `0.1.13` replaces its chrono date path with `jiff`, so `cargo-deny` no longer ignores RUSTSEC-2026-0543 and the chrono guard is removed.
