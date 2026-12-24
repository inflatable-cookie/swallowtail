# Release Baselines

The tree keeps only the baselines a gate or script reads. Older versions are
recovered from their tags, for example
`git show v0.6.0:release-baselines/production-routes-0.6.0.txt`.

| File | Reader |
| --- | --- |
| `public-api-<current>`, `public-api-<previous>` | `effigy package:api`, package metadata, consumer front door |
| `production-routes-<current>.txt`, `production-routes-<previous>.txt` | `effigy qa:routes`, consumer front door |
| `production-routes-0.3.3.txt`, `production-routes-0.5.4.txt` | frozen route-behavior ledger check in `effigy qa:routes` |
| `internal-dependencies-<current>.tsv`, `internal-dependencies-<previous>.tsv` | package metadata reads current; previous pairs with it |
| `removals-<current>.txt` | route, front door and public-API gates |

Active Rust toolchain, Node, Effigy, public-API, and Ruff pins live in
`config/pins.env`. Earlier `rust-toolchains-*.env` files are recovered from
their tags.

## Public API Roles

- `public-api-<current>` is the working baseline. It matches
  `workspace.package.version` and absorbs additive API between tags.
  `effigy package:api` diffs the live API against this directory.
- `public-api-<previous>` is immutable. It is the newest tagged `public-api-*`
  directory older than current. A patch may not remove an item that exists
  there. A pre-1.0 minor bump may remove one, because Contract 036 classifies
  that as a breaking change belonging to a minor: the removal lands only when
  it is written into `public-api-<current>` deliberately, and the gate's exact
  snapshot diff is what reviews it.

Do not recreate `public-api-unreleased`. Additive API lands in
`public-api-<current>`.

The current-source gate for `with_incremental_text` and
`with_trusted_project` uses the working
`public-api-0.10.0/swallowtail-adapter-claude-agent.txt`. When preparing the
next candidate, restore that file byte-for-byte from `v0.10.0` before
generating the candidate baseline, as required by
[Contract 036](../docs/knowledge/contracts/036-crate-release-and-compatibility-boundary.md#public-api-and-documentation).

Every version-labelled file records the immutable tagged source for its own
version. Compare it with the tag named by that version, never with a moving
branch.

The gate scripts and `scripts/check-consumer-front-door.py` derive current and
previous from `Cargo.toml` and these directories. Release prepare does not
repoint them.

## Removal Lists

`removals-<version>.txt` is the reviewed removal list for a new minor line.
It names each tagged route or package the line drops, with the ruling date and
reason. The route matrix, consumer front door and public-API gates require it
to match the actual drops exactly. A patch line drops nothing and lists
nothing.
