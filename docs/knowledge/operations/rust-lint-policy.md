# Rust Lint Policy

Owner of the workspace lint set, the reason behind each lint, the lock-poison
policy and the rules for suppressing a lint. The lints live in
`[workspace.lints]` in `Cargo.toml`; every crate inherits them. Gates:
`effigy lint:rust` (Clippy at `-D warnings`, with and without default
features) and `effigy lint:deps` (unused dependencies).

The set is curated. All of pedantic is not enabled: most of it (doc style,
`must_use_candidate`, `too_many_lines`) is noise here.

## Enabled

| Lint | Reason |
| --- | --- |
| rustc `unsafe_code` (forbid) | The workspace has no unsafe code. |
| rustc `missing_docs` | Every library item is documented; one workspace gate replaces scattered crate-level denies. |
| rustc `unreachable_pub` | A `pub` item no crate path reaches is crate-private. Keeps the public surface equal to the API baseline. |
| rustc `unused_qualifications` | Machine-fixable path noise. |
| clippy `unwrap_used`, `expect_used` (deny) | A library panic is a failure the caller cannot handle. Test code is allowed (see below). |
| clippy `match_same_arms` | Duplicated arms hide a copy that later diverges. |
| clippy `unused_async` | An `async fn` with no await hides synchronous work behind a future. |
| clippy `cast_possible_truncation`, `cast_possible_wrap`, `cast_sign_loss`, `cast_lossless`, `cast_precision_loss` | Wire sizes, ticks and counts cross integer widths. Few hits today; the guard keeps new casts honest. |
| clippy `dbg_macro`, `todo`, `unimplemented` | No hits; keeps leftovers out of merged code. |

Already on by default, so not added: `len_zero` (style) and
`too_many_arguments` (complexity).

## Rejected

| Lint | Reason |
| --- | --- |
| `let_underscore_must_use` | About 320 hits, all deliberate best-effort discards: a send to a receiver that may be gone, cleanup removal, joining a task that may have panicked. Rewriting to `.ok()` or `drop` changes nothing. The dangerous classes, `let_underscore_future` and `let_underscore_lock`, are already denied by default. |
| `print_stdout`, `print_stderr` | Libraries print nothing today; examples print on purpose. |
| The rest of pedantic | Curated instead; see above. |

## Panic lints

`clippy.toml` sets `allow-unwrap-in-tests` and `allow-expect-in-tests`, which
cover `#[test]` functions and `#[cfg(test)]` modules. Crate roots that Clippy
cannot see as test code carry one `#![allow(clippy::expect_used,
clippy::unwrap_used, reason = …)]`: integration-test crates, examples and
`swallowtail-testkit`.

A library `expect` that cannot fail keeps a function-level
`#[expect(clippy::expect_used, reason = …)]`. Two reasons recur: the input is
a static literal its constructor always accepts, or an earlier validation on
the same path established the invariant. `expect` rather than `allow`, so a
removed `expect` call fails the gate until the attribute goes too. Prefer
returning the error or restructuring over a new attribute.

## Lock poisoning

A lock is poisoned when a thread panicked while holding it. The locks here
guard plain bookkeeping that outlives the panicking task, and they are often
taken in cleanup: drop glue, child reaping, cancellation. A second panic there
would abort the unwind and strand the resources the cleanup exists to release.

**Policy: recover.** Take the guard back with `PoisonError::into_inner` and
continue. The original panic is already reported by its own task. Poisoning
adds nothing a caller can act on.

`swallowtail_core::sync` owns this: `MutexExt::lock_unpoisoned`,
`RwLockExt::read_unpoisoned` and `write_unpoisoned`, and
`CondvarExt::wait_unpoisoned` and `wait_timeout_unpoisoned`. Library code uses
them rather than `lock().expect(…)`. A site that can hand its caller a typed
error, and whose state the caller can observe, may map poisoning to that error
instead.

A critical section that can leave its state half-updated on panic must keep
the state valid at every step. Recovery does not repair invariants.

## Suppressing a lint

- Every `allow` and `expect` carries a `reason`.
- `allow(dead_code)` and `allow(unused_imports)` belong only on shared test
  support (each test target compiles it and uses a subset), on call-shape
  examples whose `main` is empty, and on redacted wire payloads decoded for
  their shape. Elsewhere, delete the code.
- `allow(clippy::too_many_arguments)` stays on typed-record constructors,
  where each argument is its own newtype, and on internal steps that thread
  independent per-operation state. A new one needs a reason a reviewer accepts.
