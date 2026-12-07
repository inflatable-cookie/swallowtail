# OpenCode HTTP 2.4.5 selected-path evidence

[Research 501](../../../../../docs/research/501-opencode-http-2-4-5-feasibility.md)
records the wire mapping and the structured-output gap.

- [Identity](identity.json) binds the npm packages, the GitHub release asset,
  the common Darwin arm64 executable, and the returned OpenAPI bytes.
- [Shipped tree](shipped-tree.tsv) lists every archive entry for the four
  selected npm tarballs and the GitHub asset. Within each archive, sort the
  member names and record kind, octal mode, uncompressed size and SHA-256.
  Directories have no content digest.
- [Selected OpenAPI](selected-openapi.json) retains eight exact operations
  and all of their transitive local schema references. To reconstruct it,
  retain the listed path and method pairs, recursively follow their
  `#/components/schemas/` references, and keep the top-level `openapi` and
  `info` values. Serialize as UTF-8 JSON with sorted keys, two-space
  indentation and a trailing newline.

The raw OpenAPI document comes from `GET /openapi.json` on the exact
executable in an isolated home with loopback-only access and a synthetic
Basic-auth password. The observation used only GET requests and stopped
the server after capture. The Rust proof uses a separate fake, synthetic
requests and responses, and the shared bounded HTTP transport. Its request
shape checks cover required and extra top-level keys. Fake error and session
payloads are authored fixtures.
