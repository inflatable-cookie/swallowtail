# Pi RPC 1.8.0 evidence

[Research 496](../../../../../docs/research/496-pi-rpc-1-8-0-identity-and-qualification.md)
extends the frozen `1.4.0`–`1.6.0` ledger in `pi-rpc-1.6.0/` ([Research 485](../../../../../docs/research/485-pi-rpc-1-6-0-identity.md))
through official stable `1.6.1`, `1.7.0`, and `1.8.0` for the published npm
CLI's fresh RPC route.

- `identity.json` records npm, GitHub, provenance, and bundle identity for
  `1.6.0`, `1.6.1`, `1.7.0`, and `1.8.0` as observed on 2026-12-03. The
  `1.6.0` entry reproduces Research 485 byte for byte. Provenance fields
  describe the decoded npm SLSA payload without verifying attestation
  signatures.
- `dist-inventory.tsv` lists every regular file path relative to the tarball's
  `package/` directory across `1.6.0`, `1.6.1`, `1.7.0`, and `1.8.0`, in path
  order, with each version's SHA-256 or `-` for absent. Tree digests hash the
  UTF-8 concatenation of `path<TAB>digest<LF>` for each version's present paths.
- `source-correlation.tsv` lists selected package-relative JavaScript
  sourcemaps and repository-relative source paths across `1.6.0`, `1.6.1`,
  `1.7.0`, and `1.8.0`. Every digest is SHA-256 of the UTF-8 `sourcesContent`
  and matches the exact GitHub tag commit for `v1.6.1`, `v1.7.0`, and `v1.8.0`
  byte for byte.

For `bundled_parallel_tool_loop_sha256`, read the main chunk reached by
`dist/bundle/cli-runtime.js` and hash the UTF-8 span from
`async function executeToolCallsParallel(` to just before the next function
declaration, omitting trailing whitespace. That span is byte-identical across
`1.6.0`, `1.6.1`, `1.7.0`, and `1.8.0`.

Differing paths use the same classification taxonomy as `pi-rpc-1.6.0/README.md`.
