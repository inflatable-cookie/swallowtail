- Collapse Pi SDK sidecar response delivery into one queued path with the
  abort-reconciliation and batch-failure ordering made explicit, and bound
  the previous turn's deadline-watcher reap by the next turn's deadline so
  a watcher paused in force-stop times the next turn out without losing
  the watcher or dispatching a prompt.
