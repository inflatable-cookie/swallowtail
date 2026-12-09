- Give Pi shutdown and acknowledgement windows their intended 500 ms and
  keep the sidecar process, pump, and leases under host-owned cleanup when
  callers drop an operation. Pi source bindings follow the crate version.
- Give Codex teardown waits their intended 500 ms.
