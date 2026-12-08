# Pi SDK sidecar qualification through 1.8.0

[Research 507](../../../../docs/research/507-pi-sdk-sidecar-1-8-0-qualification.md)
owns the decision. The fixture compares every official package point from
`1.1.0` through `1.8.0`.

- `identity.json` freezes npm URLs, digests and provenance statements, GitHub
  tag commits, resolved Pi dependency versions and integrities, and each
  fixture lock digest.
- `dist-inventory.json` covers all regular paths in the root SDK, Agent Core
  and AI tarballs. Each path's object maps version indexes to SHA-256 values.
  A missing index carries the previous value forward. A null removes the
  path. Tree SHA-256 hashes the sorted `SHA256  relative/path\n` records.
- `protocol.json` groups changed files by the selected surface they feed and
  records per-hop counts for the complete trees.
- `proof.jsonl` records one completed scenario per SDK, Node and wire tuple.
  It contains counts and case names only.

To repeat a tuple, provision the exact root npm tarball and the Pi dependency
versions and integrity values under its `resolved_pi_dependencies` entry.
Keep these versions in the application's lockfile or use exact npm overrides
for the older caret ranges. Install into fresh scratch with lifecycle scripts
disabled. Compare the installed SDK, Agent Core and AI paths to the inventory.
The sidecar resolves each declared `@earendil-works` dependency from the
package that uses it and checks its manifest name and version before SDK
import. This also checks nested installs.

On Darwin arm64, use the Node binary from Research 396. Run this command
from the checkout with absolute fixture, asset, SDK and scratch paths.

```sh
sandbox-exec -p '(version 1) (allow default) (deny network*)' \
  "$node" "$fixture/artifact-proof.mjs" "$asset" "$sdk_version" \
  "$sdk_entry" "$scratch" "$wire" "$source_tag"
```

The proof starts the shipped sidecar in an isolated environment and uses a
synthetic local credential. `fixture-stream.mjs` replaces only the provider
stream for the two fixture turns. The actual SDK builds the prompt, emits
events, writes the session, loads it again and settles the abort. The
catalogue and the reattach processes import the real SDK directly.
