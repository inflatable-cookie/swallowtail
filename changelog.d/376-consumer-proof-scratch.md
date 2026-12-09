- Keep `proof:consumers` inside the local ceilings. Its consumer builds now
  run in a run-owned root beside the sibling checkouts instead of `TMPDIR`,
  so a small test temp cannot fill during the Soundcheck, Bovine Desktop and
  Longhorn builds and the builds no longer count against the Oxide pool. Its
  two Swallowtail-side nextest steps no longer name an explicit nextest
  profile, which Oxide cannot model; they lease the shared test slot instead
  of an unknown-setting slot that Oxide can refuse when the pool is full.
