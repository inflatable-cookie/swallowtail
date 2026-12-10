- Require the issuing host lifecycle for a reserved task handoff, even when
  two local host compositions share an execution-host ID.
- Reject temporary filesystem resources with unrepresentable paths before
  creating or registering their directories.
- Give fake hosts cancellation-safe reserved joins and autonomous reaping.
  Threaded fake task joins let the caller's executor continue running.
- Measure preflight side effects at the recording structured-run driver.
