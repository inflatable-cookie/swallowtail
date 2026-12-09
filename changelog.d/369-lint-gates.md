- Tighten the Rust lint gates. The workspace denies `unwrap_used` and
  `expect_used` in library code and warns on `missing_docs`, `unreachable_pub`,
  `unused_qualifications`, `match_same_arms`, `unused_async`, the integer
  `cast_*` lints, `dbg_macro`, `todo` and `unimplemented`. Locks follow one
  poison policy, recover rather than panic, through the new
  `swallowtail_core::sync` helpers. `lint:deps` (cargo-machete) joins `qa` and
  CI, and unused `semver` and `futures-channel` dependencies are gone. Every
  retained `allow` carries a reason; see the Rust lint policy.
