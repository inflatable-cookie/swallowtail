# Codex app-server 0.179.0 currentness evidence

[Research 513](../../../../../docs/research/513-codex-app-server-0-179-0-identity.md) records the selected behavior and authority review.

- `identity.json` binds the nine published points to npm archives and GitHub
  tags, with Darwin binary identity and Linux `bwrap` provenance.
- `dist-inventory.json` records archive-relative regular file sizes and
  SHA-256 hashes and exact adjacent-hop file changes.
- `source-inventory.json` records every tag's recursive Git tree inventory
  digest and adjacent-hop path-set digest. Selected runtime groups retain the
  exact changed paths. Digests use sorted, compact UTF-8 JSON.
- `protocol.json` freezes selected schema digests, property-key changes,
  bundled Astra entries, and redacted provider-free stdio smoke outcomes.
  Schema digests omit JSON Schema title, description, and dialect metadata.

Native binaries were extracted to isolated scratch. The Darwin schema
generator and stdio probe ran with an empty inherited environment, disposable
Codex and user homes, and an outer network-deny policy. The stdio probe used
experimental initialization, signed-out `account/read` with
`refreshToken: false`, and an isolated workspace with a synthetic local
rollout. It read and listed the rollout, resumed with `excludeTurns: true`,
and verified archive, restore, and delete through responses, notifications
and file state before closing stdin and joining. The proof used only
synthetic data and issued no turns or live catalogue requests.
