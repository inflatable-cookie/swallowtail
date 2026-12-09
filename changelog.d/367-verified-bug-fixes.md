- Fix bugs found in the Level-up R1 rust review. The operation-bridge listener
  checks the bearer before routing and caps concurrent connections. The
  JSON-file lifecycle store fsyncs its file and directory and removes a failed
  staging file. A failed ACP `session/cancel` notification can be retried.
  Remote ACP cancel and close interrupt a hung send when no deadline is set.
  Duplicate captured HTTP response headers keep every value. A failed Claude
  Agent resume binding unregisters its turn. Codex refuses a resource-free
  session policy before asking for a lease. Generic ACP reports a release that
  did not come back clean as cleanup debug evidence. `validate:focused` builds
  all features, `validate:pi-replay-cleanup` provisions the pinned Node, and
  `ensure-pinned-node.sh` records its lock owner, takes over stale locks,
  releases only its own lock and installs the runtime atomically.
