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
- [Read OpenAPI](read-openapi.json) retains the six model, session and message
  read operations and their transitive local references from the same
  SHA-256-matched document. Each path and component is serialized as one
  compact JSON value with sorted keys; records are sorted by name.
- [Interactive OpenAPI](interactive-openapi.json) retains the nine event,
  model-switch, interrupt, inbox, permission and form operations and their
  transitive local references from the same SHA-256-matched document, using the
  same sorted compact serialization.

The raw OpenAPI document comes from `GET /openapi.json` on the exact
executable in an isolated home with loopback-only access and a synthetic
Basic-auth password. The observation used only GET requests and stopped
the server after capture. The Rust proof uses a separate fake, synthetic
requests and responses, and the shared bounded HTTP transport. Its request
shape checks cover required and extra top-level keys. Fake error and session
payloads are authored fixtures.

The read-path fake checks its authored responses against the retained read
schemas. The delegated-access test keeps synthetic Basic auth in a host
gateway and exercises the private client through the shared HTTP transport.

## Shipped run

[Research 504](../../../../../docs/research/504-opencode-http-2-4-5-qualification.md)
records the selected behavior on the packaged executable. Extract the Darwin
arm64 release ZIP and supply the binary to the selector. The harness checks
both executable and OpenAPI digests.

```sh
SWALLOWTAIL_OPENCODE_V2_EXECUTABLE=/path/to/extracted/opencode \
  effigy validate:opencode-http-v2-shipped
```

The selector starts a fresh loopback fake model and an isolated, sandboxed
server. It runs the production prepared route through a host gateway and
checks native variant forwarding and private-session and descendant cleanup.
