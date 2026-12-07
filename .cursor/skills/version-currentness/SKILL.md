---
name: version-currentness
description: >-
  Runs Swallowtail's recurring Contract 029 version-currentness lane: the
  all-route checkpoint and one-family useful-newer qualification. Use when
  the user names version-currentness, useful-newer, currentness sweep,
  qualify official stable, raise a compatibility bound, or asks to bring
  qualified version support up to date. One family per run. Do not
  bulk-bump from latest.
disable-model-invocation: true
---

# Version Currentness

Recurring operator-triggered lane. Contract 029 owns the rules. This skill
is the execution loop that the 2026-08 useful-newer sweep actually ran.

Read [reference.md](reference.md) before writing research, fixtures, or claims.

## Authority

Read, in order, then follow the latest of these over memory:

1. this skill and `reference.md`
2. the task brief, when Nucleus dispatched this run
3. the `version-currentness` Nucleus lane document and its leads (deferrals
   and open stops)
4. Contract 029 Upgrade Workflow, No Terminal Stop, and Recurring Currentness
   Checkpoint
5. `docs/knowledge/operations/version-currentness-checkpoint.md`
6. the latest currentness research (127 or its successor)
7. the family's `selection.rs`, frozen corpus, and prepared guide

Do not invent product policy. Ask when authority surfaces disagree.

## Hard rules

These are the operator corrections that made the sweep useful. Do not
rediscover them.

- **Qualify the current official stable.** The point of this lane is to
  bring qualified support up to date. Do not leave the current host or
  official stable `UnverifiedNewer` just because `AllowUnverified` already
  admits it. That posture is only for stables **above** the latest
  qualified point (g03.068).
- **One family per run.** No bulk bump from registry `latest`.
- **Identity before claim.** Freeze evidence and name the segment shape
  before editing production claims.
- **Prove the consumer route.** Follow Contract 029's Consumer Guarantees and
  Bounded Authority rule for proof scope, artifact identity, retained evidence,
  artifact-authoritative proof, and the limits of adapter fakes.
- **Changelog is discovery, not completeness evidence.** Release notes
  and changelogs find candidate changes. When shipped files feeding
  mapped behavior are non-byte-identical or package trees refactor,
  derive a deterministic artifact tree inventory.
- **Do not flatten families.** Adjacent products, auth paths, packages, or
  transports stay separate even when they share a vendor.
- **No provider work.** No prompt, login, live catalogue, live session,
  install, or host update unless the task brief names that evidence.
- **Do not map unused surfaces.** New flags, nested fields, sibling
  sign-in, or changelog extras stay unmapped unless a later task owns them.
- **Keep gaps.** Unpublished stables and independently unqualified tags
  stay incompatible even when they share a git commit with a qualified
  point.
- **Decoder specimens stay** unless adapter mapping changed. Frozen
  historical corpora stay.
- **Do not reopen closed families** from this sweep.
- **Respect recorded deferrals** in the `version-currentness` lane and its
  leads.
  Completing every other family does not lift one; only the operator does.
- **No terminal stop.** A selected-path difference is not itself a stop. Use
  Contract 029's compatible-adaptation path when guarantees and authority
  remain intact; leave an unresolved point unqualified with a proof owner or
  adaptation. A guarantee, authority, or scope change needs its ruling.
- **Scope by tier.** No Terminal Stop covers tier-1 routes. Generic ACP
  descriptors qualify by one per-descriptor scenario; cut routes get no new
  adaptation tasks (Contract 029 Currentness By Tier,
  `docs/knowledge/architecture/route-dispositions.md`).
- **Recheck official latest before final push.** Follow Contract 029's
  In-Run Latest Movement rule: extend and re-prove hops found before the
  identity commit; leave a later point found after it `UnverifiedNewer`.
  Preserve the exact-pin boundary. Ask on a guarantee, authority, or public
  lifecycle change, major-line reset, or official-channel disagreement.
- **Number from canonical pushed main.** Authority is
  `https://github.com/inflatable-cookie/swallowtail.git` `main`, not
  `origin/main`. Refresh it immediately before allocating ids and again
  immediately before push with `effigy qa:docs:research:numbers`. Fetch
  failure is a stop. Renumber onto a new unused id; do not reuse a
  canonical number on another path.
- **Ask** on major-line resets, exact-pin widening, new public operations,
  or anything Contract 029 does not settle.

## Modes

Name of the skill with no extra words → **family** mode.

| User says | Mode |
| --- | --- |
| skill name, `useful-newer`, or a brief naming a family | **family** |
| `checkpoint`, `currentness inventory`, `version sweep` without a family | **checkpoint** |
| an explicit family name | that family only |
| no family remains outside recorded deferrals | **stop** and report |

**checkpoint:** follow the runbook. Write research. Index it. Do not edit
claims, matrices, or fixtures.

**family:** execute the Upgrade Workflow for exactly one production route
family. Identity first, then claim. One validation round at the claim.

**stop:** do not start a deferred family. Report what remains to the
planner.

## Rank the family

If the brief already names a family, use it.

Otherwise rank from current claims, not from a frozen research table:

1. Read every production adapter `selection.rs` claim and the feature-matrix
   version column.
2. Re-probe official latest on the family's documented channel. The last
   currentness row may already be stale.
3. Record host `--version` when the tool is on `PATH`. Missing install is
   not a gap. Do not install.
4. Prefer `AllowUnverified` families whose official and/or host stable is
   newer than the qualified ceiling, and whose host already sits on a
   qualified bound.
5. Skip deferrals recorded in the `version-currentness` lane and its leads.
6. Skip exact-pin / qualified-only families unless the operator asked to
   reopen them.
7. Pick one. Do not start a second family in the same run.

If official latest already equals the qualified ceiling, the family is
unchanged. Pick the next rank or stop.

## Probe

Compare the **selected mapped** CLI/protocol subset to the frozen corpus.
Help dumps, argv0, and unselected flags are not protocol changes.

Changelog is discovery, never completeness evidence. For each published hop
from the previous ceiling through intermediates to official latest:

- If all executable files feeding mapped behavior are byte-identical (with
  only package metadata or version bumps), record a compact exact
  byte-identity ledger.
- If any shipped file containing or feeding mapped behavior is
  non-byte-identical, or package trees refactor, derive a deterministic
  artifact tree inventory and classify every changed file affecting mapped
  wire shape, lifecycle, failure, permissions, usage, capability
  advertisement, session updates, config/mode, or session operations.
- Explicitly bound provider-internal and unmapped changes with why they
  cannot affect selected behavior.
- Freeze the ledger with mutation-sensitive assertions on exact file and
  key sets.
- See [reference.md](reference.md) for recursive tree extraction, fixture
  schema, and proof mechanics.

Record:

- host identity when present (version, digest, size, signature/publisher,
  source tag/commit)
- official identity (version, published time, asset digest, extracted
  binary digest when the public repo is not executable source)
- published stables between the previous ceiling and official latest
- independently unqualified older points
- the first unpublished later stable (synthetic `UnverifiedNewer` fixture)
- tree inventory diffs or byte-identity hashes, classified deltas, and bounded unmapped keys

Official artifacts live in `/tmp`, not the repo. Freeze secret-free JSON
plus a short README under the adapter `tests/fixtures/`. No credentials,
host paths, account ids, payloads, or conversation ids.

Public git may be changelog-only. Then evidence is host binary + official
release binary + changelog + artifact inventory, not an unverified source diff.

Re-probe official latest after evidence repairs and immediately before final
push. If it moved before the identity commit, extend and re-prove the hop set
under Contract 029's In-Run Latest Movement rule; if it moved after the
identity commit, leave the later stable `UnverifiedNewer` for a later run.

Always `cd` to the Swallowtail repo root before `cargo` / `effigy`.

## Segment shape

Name one of:

- **compatible-extension** — selected mapped subset unchanged; keep
  baseline, claim ids, and behavior revisions; raise latest qualified
  through official latest; qualify published intermediates; keep gaps
- **private-milestone** — adapter-private mapping changed; new behavior
  revision on a new or split segment
- **new-driver-or-facade** — public lifecycle changed materially; stop
  and ask
- **stop** — identity needs a prompt/live session; a selected effect remains
  unresolved after scoped investigation; the shape would flatten onto another
  family; or a new public operation is needed to close the pin

Fixes that make already-mapped flags actually apply are compatible
extension, not a milestone.

A private milestone can qualify a changed selected behavior when its adapter
mapping preserves the named consumer guarantees and approved authority. A
selected-path difference alone does not require a new public driver or facade.

## Edit set (claim only)

Typical claim shape for compatible-extension:

- keep baseline and `AllowUnverified`
- replace exact `N` or extend `N..=old` to `N..=official`
- `LATEST_QUALIFIED` = official latest
- synthetic later-stable `UnverifiedNewer` = first unpublished after official
- raise every claim on that axis, or name why one stays behind

Then update tests, the prepared guide, route + lifecycle matrix rows,
feature-matrix CSV, architecture if it names the ceiling, `CHANGELOG.md`
Unreleased, and the research index. Status and outcomes go to Nucleus, not
the repository.

Do **not** edit historical research, immutable release notes, or
`provider-wide-harness-activity.json` unless a named gate fails.

Copy the nearest prior family for research and fixture shape. Take the
next unused research number **on refreshed canonical pushed main**. Do not
take ids from this worktree or from `origin/main`.

## Validation

Format with `cargo fmt -p <adapter-package>`, then run the brief's targeted
Effigy selectors once: identity/claim regression tests for the changed family,
a compile of touched code, and relevant docs and route checks.

```sh
effigy qa:routes
effigy qa:docs
```

`validate:focused` runs whole package suites and is not a task default.
Package archive proof is only for a named packaging change. Do not run whole
suites, workspace `qa`, MSRV, or broad consumer checks per task. The planner
owns full QA on `main` at release points and after major chunks of work.
Live probes still need separate operator authority.

## Closeout

Glue-light: what changed, current state, failed or material validation,
next move.

Report through Nucleus:

- more official-newer families remain → name the next family for the planner
- sweep complete except recorded deferrals → say so; currentness is idle
- identity named a stop → say so; the planner adds the adaptation task
  (No Terminal Stop) or raises a ruling with the operator

Auto-continuation: identity → claim in the same run. Claim → no.
