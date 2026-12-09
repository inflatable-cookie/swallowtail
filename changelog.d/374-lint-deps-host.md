- Run `effigy lint:deps` on the host instead of placing it on a Barge worker:
  `cargo-machete` is a host-provisioned binary the workers do not install, so
  the `platform = "any"` placement failed with `no such command: machete`.
