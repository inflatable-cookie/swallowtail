# Codex Exec 0.174.0 Identity Fixture

Secret-free frozen identity, protocol classification, npm distribution
inventory, and source tree inventory for the `codex.exec` Contract 029
compatible extension from `0.171.0` through official stable `0.174.0`
(`docs/research/502-codex-exec-app-server-0-174-0-identity.md`).

- Covers the three published stable hops after `0.171.0`: `0.172.0`,
  `0.173.0`, and `0.174.0`.
- Binds every shipped Linux `x86_64` `codex-resources/bwrap` binary to its
  GitHub Release `bwrap-x86_64-unknown-linux-musl.sigstore` Fulcio/Rekor
  provenance and embedded `CODEX_BWRAP_SHA256` inside the Linux `codex` binary.
- The host `codex-cli 0.174.0` Darwin ARM64 binary matches the official npm
  `darwin-arm64` CLI byte for byte.
- No downloaded vendor binary was executed; no prompt, login, live session, or
  host mutation was performed.
