# 015 Bounded Finite Exact Opaque Compatibility Claims

Status: implemented in core; production Opaque claims remain one point until
their own exact route evidence and qualification are reviewed.
Owner: Tom
Updated: 2026-10-09
Authority: Contract 029 Finite Exact Opaque-Set Design Authority; Tom board
decision `81c79a19-0035-4b5e-b241-a400380c7f4a`

## Purpose

Specify a bounded finite set of exact opaque runtime points on one
Contract 029 axis, so core can retain existing one-point callers while
admitting independently evidenced extra exact members. The implementation
changes core construction, classification and interval introspection only.
Production claims and route qualification do not move with it.

## Before And After The Core Implementation

| Surface | Before this implementation | Implemented behavior |
| --- | --- | --- |
| Opaque membership | Exactly one `InterfaceVersionSegment` with `minimum == maximum` | One to 32 exact segments on the same axis |
| Opaque ordering | `compare_versions` used text `Ord`; construction demanded one equal pair | Text `Ord` canonicalizes storage only; classification uses equality |
| `QualifiedOnly` | Opaque with `AllowUnverified` is refused | Unchanged |
| Classification | Exact equality against the one segment | Exact equality against the member set; no interior or forward inference |
| Public constructors | `InterfaceCompatibilityClaim::new` plus `InterfaceVersionSegment::exact` | Same constructors; Opaque `new` streams 1..=32 exact members |
| Opaque construction | `new` collected both `IntoIterator`s, then `validate()` | Opaque `new` streams both iterators and refuses the 33rd raw yield without consuming the tail |
| Opaque support status | `validate()` did not inspect `support_status`; a Deprecated singleton was accepted | Singleton accepts Maintained or Deprecated; multi-member sets require one Maintained revision identity |
| Production claims | All Opaque claims are one point | Unchanged by this implementation |

The core implementation is in
[`crates/swallowtail-core/src/interface_version/claim.rs`](../../../crates/swallowtail-core/src/interface_version/claim.rs).
Production claim inventories remain one point until route evidence and
qualification are reviewed separately under Contract 029.

## Pre-Implementation Call Sites And Invariants

This section records the call-site model and risks that informed the
approved design. Current opaque behavior and bounds are summarized above
and in the validation rules below.

### Core claim model

`InterfaceCompatibilityClaim` in `claim.rs` stores `id`, `axis`, `scheme`,
`newer_version_posture`, `segments: Vec<InterfaceVersionSegment>`, and
`exclusions: BTreeSet<InterfaceVersion>`. There is no serde. Equality is
structural, so `Vec` order is part of `Eq`.

Before this implementation, construction (`InterfaceCompatibilityClaim::new`) did
`segments.into_iter().collect()` into a `Vec` and
`exclusions.into_iter().collect()` into a `BTreeSet`, then called
`validate()`. There was no count cap, so an arbitrary iterator was fully
consumed before any Opaque rule ran. `validate()` did not inspect
`support_status`. A currently accepted constructor call is `new(...,
Opaque, QualifiedOnly, [exact(..., Deprecated)], [])`; `classify`
returns the stored `Deprecated`.

The previous Opaque-specific rules were:

- `segments` must be non-empty
- `segments.len() == 1`
- `minimum` and `maximum` of that segment must compare `Equal`
- `newer_version_posture` must be `QualifiedOnly`
- exclusions must pass `validate_version` (Opaque accepts any non-empty text)

`InterfaceVersionSegment::exact` clones one `InterfaceVersion` into both
bounds. `InterfaceVersionSegment::new` is also public and is how a two-bound
Opaque window is refused.

`baseline()` is `segments[0].minimum()`. `latest_qualified()` is
`segments.last().maximum()`. For every valid Opaque claim today those two
values are the same point.

`milestones()` yielded `segments.iter()` in stored order. For Opaque that
was one exact segment.

`classify` returns `None` for exclusions, invalid scheme text, and
non-members. For Opaque, `segment_contains` used text `Ord` against the one
equal pair, which was equality. Semantic prerelease exact-segment matching
did not apply.

`assess` maps a classified member to `Qualified`. Opaque never produces
`UnverifiedNewer`: `assess` returns `Incompatible` when
`scheme == Opaque`. `supports` is `classify.is_some()`. `permits` is
`assess.is_permitted()`.

Before this implementation, `compare_versions(Opaque, left, right)` was
`left.cmp(right)` on version text. That path handled bound checks and the
ordered `windows(2)` non-overlap rule. The overlap rule never ran on a valid
Opaque claim because `len() != 1` was refused.

Diagnostics use code `swallowtail.interface_compatibility_claim_rejected`
(`error.rs`). Messages are fixed strings. Tests match the code, not the
message, except by going through `unwrap_err()`.

### Registration, instance, preflight, prepared facade

`DriverDescriptor` (`registration.rs`) holds at most one claim per
`InterfaceVersionAxis` in a `BTreeMap`. `with_interface_compatibility`
replaces by axis. `classify_interface_version` / `assess_interface_version`
/ `permits_interface_version` delegate to the claim for that binding's axis,
or `Incompatible` when the axis is absent.

`ConfiguredInstance` stores exact `InterfaceVersionBinding` values
(`axis` + `version`), not the claim. Preflight
(`preflight/validation.rs` `validate_interface_versions`) requires every
required binding to be present on the instance and
`driver.permits_interface_version(required)`. Failure dimension is
`PreflightDimension::InterfaceVersion`. Diagnostic code is
`swallowtail.preflight_rejected`. Messages name the axis and do not include
paths, tokens, or provider payloads. This runs inside `preflight()` before
any endpoint, credential, or process effect.

`PreflightPlan` clones the `DriverDescriptor` and instance into
`PlanBinding`. `classify_interface_version` / `assess_interface_version` on
the plan reuse the frozen driver claim. `validate_current` re-runs
validation and compares `PlanBinding` by `Eq`. A claim-membership edit
changes the descriptor and therefore stale-plans with
`swallowtail.preflight_plan_stale`.

`PreparedInterfaceCompatibility` (`swallowtail-runtime`
`prepared_operation.rs`) stores one binding plus the plan's assessment.
`PreparedOperationEvidence::prepare` builds one entry per instance binding.
Activity-profile basis uses `assessment.behavior_revision()` when present.

### Discovery and connection-lifecycle reuse

`InstalledExecutableObservation::classify` requires the observation axis to
equal the claim axis (`swallowtail.installed_executable.axis_mismatch`)
then stores `claim.assess(version)`. `InstanceUpdateObservation::from_claim`
reuses that classification and does not install or authenticate.

### Public API (v0.5.1 baseline)

Released `swallowtail-core` exports `InterfaceCompatibilityClaim::{new,
baseline, latest_qualified, milestones, exclusions, classify, supports,
assess, permits, scheme, newer_version_posture, id, axis}` and
`InterfaceVersionSegment::{new, exact, minimum, maximum, behavior_revision,
support_status}`. Adapter crates construct claims with `new` + `exact` and
read `scheme`, `baseline`, `latest_qualified`, `milestones`, `assess`, and
`permits`.

### Opaque claims at the v0.5.1 baseline

At that baseline, every production Opaque claim was one exact maintained member,
`QualifiedOnly`, empty exclusions. Axes stay separate. Hosted facades
(OpenAI background, Gemini Live, Bedrock service APIs, Kimi Platform, xAI,
Alibaba, DeepSeek, Anthropic) keep superseded facade strings as historical
evidence, not as extra executable segments. Installed opaque payloads
(Muse signed payload, ZCode runtime, Pi sidecar wire and source-tag) stay
one point. llama.cpp attached `b9910-f5525f7e7` on
`llama.cpp.attached-runtime` and owned `b10069-178a6c449` on
`llama.cpp.owned-runtime` are independent one-point claims
(`selection/interface.rs`). Protocol readiness still matches one
build/commit pair (`protocol.rs` `ATTACHED_VERSION` / `OWNED_VERSION`).
That private mapping is adapter-local and is not this spec's representation
change.

## Recommended Representation

Keep `InterfaceCompatibilityClaim` and `InterfaceVersionSegment`. Opaque
membership is the claim's segment list, with every segment exact
(`minimum == maximum`). Do not add a second claim type, a second scheme, or
a second constructor that callers must choose.

After successful Opaque validation, store members in canonical text order
of `InterfaceVersion` (`Ord` on the validated string). Constructor input
order is not preserved. That sort is storage, `Eq`, `milestones()`
iteration, and diagnostic listing. It is not compatibility order, recency,
or a supported interval.

Classification is a lookup of the observed version string among member
version strings, then exclusion check. Do not call `segment_contains` with
text `Ord` for Opaque once more than one member exists: a string that sorts
between two members is not a member.

`DriverDescriptor` remains one claim per axis. Multiple Opaque points on
one axis live in that one claim. Different axes stay different claims.

## Bounds

Opaque claims are listed points, not intervals. The bound is the finite
substitute for a range.

| Bound | Value | Why |
| --- | --- | --- |
| Maximum exact members | 32 raw iterator yields | Research 407 lists 7 owned identities from `b10069` through `b11429` if every hop were later claimed. Research 369's largest published-hop counts on other families stay below this when expressed as exact pins. 32 is large enough for a maintained exact-pin window and small enough that construction, `Eq`, diagnostics, and review stay bounded. The cap is raw `next()` yields, not unique stored size. |
| Maximum exclusions | 32 raw iterator yields | Same identity-object cost as members. Known-bad points may sit outside membership (Contract 029). The cap is raw yields; duplicates within the cap collapse in the stored `BTreeSet`. |
| Maximum UTF-8 bytes per Opaque version text, at claim validation | 256 | Existing facade strings fit (Gemini Live current point is 107 bytes). Blank text is already refused by `InterfaceVersion::new`. This bound is enforced when the version is used as an Opaque member or Opaque exclusion, not by shrinking `InterfaceVersion::new` globally. |
| Maximum UTF-8 bytes per behavior-revision text on an Opaque member | 256 | Same diagnostic bound. Existing revision ids are short. |

Refuse construction when any bound is exceeded. Do not truncate. Do not
enforce a count cap by collecting an arbitrary `IntoIterator` and then
checking `len()`.

A later family that needs more than 32 independently evidenced exact points
on one Opaque axis returns for a separate bound ruling. Do not raise the
bound inside the core implementation task.

## Opaque Construction Bound

When `scheme == Opaque`, `InterfaceCompatibilityClaim::new` streams both
iterators. It must not `collect()` either iterator before the count cap is
enforced.

Stream the segments iterator first. Count raw yields.

- While fewer than 32 items are stored, call `next()`.
  - `Some(item)`: store it.
  - `None`: the iterator is exhausted within the cap. Stop. Do not call
    `next()` again.
- After 32 items are stored, call `next()` once more.
  - `Some(_)`: refuse
    `Opaque compatibility claims permit at most 32 exact members`.
    Do not call `next()` again. Drop the remaining iterator without
    draining it. Do not store the 33rd item. Do not start the exclusions
    iterator.
  - `None`: the iterator is exhausted at the cap.

Then stream the exclusions iterator the same way, refusing
`Opaque compatibility claims permit at most 32 exclusions` on the 33rd
raw yield. The extra `next()` runs only after 32 raw exclusion yields.

The cap counts raw yields, not unique stored size. Duplicate exclusion
texts within the cap collapse in the stored `BTreeSet` and are not an
error. Duplicate member version strings within the cap still fail the
later uniqueness rule.

Acceptance: a counting iterator that would yield 40 distinct exact Opaque
segments must, after `new` returns the oversized error, have had `next()`
called exactly 33 times.

Semantic, Integer, and CalendarDate construction keeps today's unbounded
`collect()` then `validate()`. These count caps do not apply to those
schemes.

## Validation Rules

On `InterfaceCompatibilityClaim::new` when `scheme == Opaque`, after the
streams above succeed:

1. Posture is `QualifiedOnly`. Otherwise refuse:
   `Opaque compatibility claims must remain qualified-only`.
2. `segments` is non-empty. Otherwise refuse the existing empty-window
   message. Stored member count is then 1..=32 as a consequence of the
   stream plus this rule. Do not re-implement the cap as a post-collect
   `len()` check.
3. Each segment: both bounds pass `validate_version`; `minimum == maximum`
   by version text equality. A two-bound Opaque window is still invalid:
   `Compatibility segment boundaries are invalid`.
4. Each member version text is at most 256 UTF-8 bytes. Otherwise refuse:
   `Opaque version text exceeds 256 bytes`.
5. Each member behavior revision is at most 256 UTF-8 bytes. Otherwise
   refuse: `Opaque behavior revision text exceeds 256 bytes`.
6. Member version strings are unique. Duplicates refuse:
   `Opaque compatibility members must be unique`.
7. Two members with the same version and disagreeing behavior revision
   cannot occur once uniqueness holds. Do not add a second path that could.
8. Exclusions: stored unique size is at most 32 as a consequence of the
   raw-yield cap; each at most 256 bytes; each passes `validate_version`.
   An exclusion equal to a member version refuses:
   `Opaque exclusions cannot name a claimed member`.
9. Support labels, split by stored member count:

    When `segments.len() == 1`: the single member may be `Maintained` or
    `Deprecated`. Do not require a Maintained member. `classify` / `assess`
    return the stored status. This is current constructor behavior.

    When `segments.len() >= 2`:
    - at least one member is `Maintained`
    - every `Maintained` member shares one behavior-revision identity
    - every `Deprecated` member uses a different behavior-revision identity
      from that Maintained revision

    For multi-member sets, zero Maintained (including all-Deprecated),
    split Maintained revisions, or a Deprecated member that shares the
    Maintained revision refuse with:
    `Opaque support status must follow the claim's maintained behavior revision`.

    A multi-member Opaque set with one Maintained revision identity is
    Maintained for members carrying that identity. Other members with
    other revisions are Deprecated. "Current" is the unique Maintained
    behavior-revision identity. It is not inferred from version text
    order. A singleton Opaque set is not required to be Maintained.

10. After those checks, sort members by version text and store that order.
    Skip the ordered `windows(2)` non-overlap rule for Opaque. That rule is
    interval logic.

Semantic, integer, and calendar validation is unchanged, including the
ordered non-overlap rule and today's unbounded `collect()`. Support-status
and count-cap rules above apply only when `scheme == Opaque`.

Malformed `InterfaceVersion` values (blank) still fail at
`InterfaceVersion::new` with `ValueRequired`, before claim validation.

## Classification And Preflight

For Opaque:

| Observed point | Result |
| --- | --- |
| Exact member, not excluded, Maintained | `Qualified` with that member's behavior revision and `Maintained` |
| Exact member, not excluded, Deprecated | `Qualified` with that member's behavior revision and `Deprecated`; `permits` is true |
| Exact exclusion | `Incompatible` |
| Unknown, interior lexicographic neighbor, prerelease-shaped text that is not a member, empty already impossible | `Incompatible` |
| Any non-member, including text that sorts between members | `Incompatible`; never `UnverifiedNewer` |

The matched behavior revision is the member's stored revision. Point
identity remains `InterfaceVersionBinding { axis, version }` for the
observed string. Do not rewrite the observed string to canonical case or
to a "latest" member.

Preflight keeps today's gate: the instance must bind the required exact
point, and `permits_interface_version` must be true, before host or
provider effects. Unknown, mismatch, and excluded points fail on
`PreflightDimension::InterfaceVersion`. Drift after preparation is
`validate_current` / `swallowtail.preflight_plan_stale`.

Prepared facade assessment follows the same `assess` result for the bound
point. A plan that still binds a superseded hosted facade point stays
incompatible when that point is not a member.

`InstalledExecutableObservation` and `InstanceUpdateObservation` keep
delegating to `assess`. They gain no install, upgrade, or fallback
behavior.

## Public API, Baseline, Latest-Qualified, Diagnostics

Preserve:

- `InterfaceCompatibilityClaim::new` and `InterfaceVersionSegment::exact`
  for one exact Opaque member. Within the new text and raw-yield bounds,
  singleton results stay identical for Opaque claims, whether the member is
  Maintained or Deprecated: `baseline() == latest_qualified()`,
  `milestones().len() == 1`, `QualifiedOnly`, `assess` of that point is
  `Qualified` with the stored support status, any other point is
  `Incompatible`.
- Method signatures in the v0.5.1 `swallowtail-core` baseline.
- Diagnostic code `swallowtail.interface_compatibility_claim_rejected`.
- `scheme() == Opaque` as the discriminator that ordering is unavailable.

For Opaque with two or more members:

- `milestones()` yields canonical-text order of exact members.
- `baseline()` is the canonical-text first member version.
- `latest_qualified()` is the canonical-text last member version.
- Those two values are a membership envelope for diagnostics and `Eq`
  stability. They are not a supported interval. A point that sorts between
  them is not qualified unless it is a member.
- Do not render Opaque claims as `baseline..=latest_qualified`. List
  members. `scheme() == Opaque` already tells callers there is no interval.

Add one method:

```text
fn has_version_interval(&self) -> bool
```

False for Opaque. True for Semantic, Integer, and CalendarDate. Consumers
that print a window consult this or `scheme()`.

Do not add `opaque_set(...)` as a required second constructor. Adapters
already call `new`. A private helper inside core tests is fine.

Round-trip: constructing with members in any order, then reading
`milestones()`, `baseline()`, `latest_qualified()`, and `exclusions()`,
yields the canonical membership and the exclusion `BTreeSet` order.
`Eq` ignores constructor order for Opaque. Changing membership, a
behavior revision, support status, exclusions, posture, id, axis, or
scheme is a different claim; frozen plans that cloned the old descriptor
are stale.

There is no durable on-disk claim format. Storage is the in-memory claim
inside `DriverDescriptor`, exact bindings on `ConfiguredInstance`, the
cloned `PlanBinding`, and `PreparedInterfaceCompatibility`. Debug output
of observations must still omit host paths and raw stdout.

## Contract 036 Classification

The implementation keeps every released method signature and adds
`has_version_interval`. It accepts bounded multi-member claims that the
previous one-point rule refused. One-point claims retain their classification
and support status when their member and exclusions fit the new text and raw
yield bounds, including a Deprecated singleton.

The new bounds also refuse some Opaque constructor inputs that the previous
implementation accepted: more than 32 raw exclusion yields, member or
exclusion text over 256 UTF-8 bytes, or behavior-revision text over 256
UTF-8 bytes. Duplicate exclusions count toward the raw-yield bound even when
they would collapse in the stored set. These are previously accepted inputs
that now fail construction, so the overall implementation is not universally
patch-compatible. Contract 036 classifies this approved behavior narrowing
as a pre-1.0 minor change. The additive query alone does not change that
classification.

The first production Opaque claim with `baseline() != latest_qualified()`
is a later family adaptation, not this core change. Callers that already
honor `scheme() == Opaque` as exact-only keep working. Callers that ignore
`scheme` and print `baseline..=latest_qualified` for Opaque would mis-render
a multi-member claim; that rendering is already wrong for one-point Opaque
windows framed as ranges. The source release notes must say: Opaque
membership is a list; do not print it as an interval.

Route-family adaptation that adds members to llama.cpp or any other
production claim is a separate Contract 029 qualification. Newly qualified
provider-interface versions remain a Contract 036 patch when membership
widens without shrinking guaranteed behavior. Narrowing or a public
lifecycle change still returns under Contract 036 / 029.

## Alternatives

| Option | What it does | Why not recommended |
| --- | --- | --- |
| **A. Bounded exact-member set on the existing claim (recommended)** | `new` accepts 1..=32 exact Opaque segments; canonical text sort; equality classify; `QualifiedOnly` | Matches the approved extension, preserves callers, avoids a second type |
| **B. New `OpaqueSet` type** | Parallel claim type and constructors | Splits every `scheme` match and `DriverDescriptor` path; larger public API; easy to desync validation |
| **C. Reuse Semantic with `min == max` segments** | Several exact Semantic segments | Semantic admits `AllowUnverified` and interval `segment_contains` unless extra guards; weakens Opaque fail-closed |
| **D. Integer scheme on llama.cpp build numbers** | Parse `bNNNN` as ordered integers | Fabricates compatibility order; forbidden by the brief; lexicographic and integer order both disagree with source chronology once commit suffixes exist (`b9910-…` sorts after `b11429-…`) |
| **E. One claim per point, several claims per axis** | Multiple `DriverDescriptor` claims on one axis | `BTreeMap<InterfaceVersionAxis, Claim>` stores one claim per axis; replacing that is a different public authority change |

Do not rename llama.cpp runtime axes, fold attached into owned, or treat
`v0.6.0` as an Opaque runtime member.

Rejected details of option A that would silently weaken validation or
change current constructor results:

- Applying the multi-member Maintained-revision invariant to a one-member
  Opaque claim would refuse `new(..., Opaque, QualifiedOnly, [exact(...,
  Deprecated)], [])`, which current `validate()` accepts. That is a
  consumer-visible constructor change and would make the core
  implementation a Contract 036 minor. Keep that invariant on
  `len() >= 2` only.
- Checking `segments.len() <= 32` or unique exclusion size after
  `into_iter().collect()` is not a bound. An arbitrary `IntoIterator` can
  allocate or run side effects for every item before the cap is observed.
  Duplicate exclusions collapsing in a `BTreeSet` would leave the raw
  iterator unbounded. Opaque construction must refuse on the 33rd raw
  `next()` and drop the iterator.

## Design Tables

These tables exercise the proposed rules. They do not qualify `b11429`,
move production claims, or credit route adaptation. Version text for a
future `b11429` member follows the existing `bNNNN-<9 hex chars>` encoding
as `b11429-d81235049` from Research 407 commit
`d81235049384534c167caea52b85a694f6103d14`. That string is a classification
fixture, not a production identity.

### Attached current singleton

Axis `llama.cpp.attached-runtime`. Members:
`b9910-f5525f7e7` / `llama-cpp.attached-openai-chat-b9910` / Maintained.

| Observed | Assessment |
| --- | --- |
| `b9910-f5525f7e7` | Qualified, that behavior, Maintained |
| `b11429-d81235049` | Incompatible |
| `b10069-178a6c449` | Incompatible (owned identity, wrong axis even if the string were reused) |
| `v0.6.0` | Incompatible |
| `b9910` | Incompatible (not the stored identity) |
| empty / blank | `InterfaceVersion::new` fails |

`baseline()` and `latest_qualified()` are both `b9910-f5525f7e7`.

### Deprecated singleton (constructor compatibility)

Same constructors, any Opaque axis. Members: one exact point labeled
`Deprecated`. Current `validate()` accepts this shape. The later
implementation must keep accepting it.

| Observed | Assessment |
| --- | --- |
| that exact point | Qualified, stored behavior, Deprecated; `permits` is true |
| any other string | Incompatible |

`baseline() == latest_qualified()`. `milestones().len() == 1`. No
Maintained member is required.

A two-or-more-member Opaque claim whose every member is Deprecated is
construction refuse.

### Attached hypothetical two-member set

Same axis. Members: `b9910-f5525f7e7` Deprecated with the b9910 behavior
revision, and `b11429-d81235049` Maintained with a distinct b11429
behavior revision. This shape is only valid after independent attached
evidence. This spec does not supply that evidence.

| Observed | Assessment |
| --- | --- |
| `b9910-f5525f7e7` | Qualified, b9910 behavior, Deprecated; executable |
| `b11429-d81235049` | Qualified, b11429 behavior, Maintained |
| `b10566-bb4caa754` (Research 407 hop, not a member) | Incompatible; lexicographic interior is not membership |
| `v0.6.0` | Incompatible |

Canonical text order puts `b11429-d81235049` before `b9910-f5525f7e7`
(`'1' < '9'`). Envelope `baseline()` is therefore `b11429-d81235049` and
`latest_qualified()` is `b9910-f5525f7e7`. That envelope is not chronology
and not a range. Listing members is the diagnostic.

Same two version strings with one shared behavior revision: both
Maintained. Same two version strings both Maintained with disagreeing
revisions: construction refuse.

### Owned current singleton on its own axis

Axis `llama.cpp.owned-runtime`. Members:
`b10069-178a6c449` / `llama-cpp.owned-openai-chat-b10069` / Maintained.

| Observed | Assessment |
| --- | --- |
| `b10069-178a6c449` | Qualified, owned b10069 behavior, Maintained |
| `b11429-d81235049` | Incompatible until an owned-axis claim lists it |
| `b9910-f5525f7e7` | Incompatible (attached identity) |
| `v0.6.0` | Incompatible. Research 407 correlates source tag `v0.6.0` to `b11429`; the tag is not the owned runtime identity |

Attached and owned cannot share one claim. `DriverDescriptor` keys claims
by axis. Putting both points on one axis would collapse the route
separation.

### Missing, malformed, conflicting, excluded

| Input | Result |
| --- | --- |
| Opaque `new` with `minimum=b9910-f5525f7e7`, `maximum=b11429-d81235049` | Construction refuse, boundaries invalid |
| Two members both `b10069-178a6c449` | Construction refuse, uniqueness |
| Member `b10069-178a6c449` also listed in exclusions | Construction refuse |
| Exclusion `b10566-…` not a member | Construction ok; that point is `Incompatible` |
| 33 members | Construction refuse, oversized |
| counting iterator that would yield 40 members | Construction refuse on the 33rd raw yield; `next()` called exactly 33 times; tail not consumed |
| 33 raw exclusions, including duplicates that would collapse in a `BTreeSet` | Construction refuse, raw cap |
| 32 raw duplicate exclusions of one non-member | Construction ok; stored unique size 1 |
| Opaque singleton Deprecated | Construction ok; classify of that point is Qualified Deprecated |
| two-member all-Deprecated | Construction refuse |
| Member version 257 bytes | Construction refuse |
| `AllowUnverified` | Construction refuse |
| Hosted singleton Gemini Live current facade | Unchanged: that point Qualified; superseded Live facade strings remain Incompatible because they are not members |

### Source tag versus runtime axis

`v0.6.0` may exist as a source or package identity on a different axis in
a later family task. It must not appear as an Opaque member on
`llama.cpp.attached-runtime` or `llama.cpp.owned-runtime`. Semantic scheme
on those runtime axes is alternative D and is refused.

## Core Implementation

Task 155 implements this approved source-only scope. It adds no route-family
adaptation, llama.cpp claim edit, protocol `ObservedVersion` change, or host
mutation. Independent review of this code and each later route qualification
remain separate.

### Code

- `crates/swallowtail-core/src/interface_version/claim.rs` Opaque streaming
  construction in `new`, validation, canonical sort, equality classify/assess,
  and `has_version_interval`
- `crates/swallowtail-core/src/interface_version/tests.rs` and existing
  singleton tests
- Preflight, installed-executable, and prepared-facade tests that bind
  fixture Opaque sets; no production adapter claim edits

### Effigy selectors

```text
check:opaque-set-claim
validate:opaque-set-claim
```

`check:opaque-set-claim` compiles `--locked --all-targets` for
`swallowtail-core` and `swallowtail-runtime`.

`validate:opaque-set-claim` runs nextest `--locked --profile ci` on
`swallowtail-core` `--lib` and `swallowtail-runtime` `--lib` with a filter
that covers the tests below. Do not run `validate:focused`, `test:rust`,
or `qa`.

### Tests added or kept

Construction and bounds:

- singleton `new` + `exact` still succeeds with today's results for both
  Maintained and Deprecated members; Deprecated classify stays Deprecated
- two exact members succeed and canonicalize constructor order
- 32 members succeed; 33 refuse
- a counting iterator that would yield more than 32 members is refused
  without consuming the tail (`next()` called exactly 33 times)
- 32 raw duplicate exclusions of one non-member succeed with unique size 1
- 33 raw exclusions refuse even when they would collapse in a `BTreeSet`
- duplicate version refuse
- `min != max` refuse
- `AllowUnverified` refuse
- member-also-excluded refuse
- oversized version text refuse
- multi-member zero Maintained (including all-Deprecated), split
  Maintained revisions, and Deprecated sharing the Maintained revision
  refuse
- singleton Deprecated does **not** take that multi-member refuse path
- empty claim still refuse
- Semantic overlapping windows still refuse (non-regression)
- Semantic windows with several Deprecated segments plus one Maintained
  stay unbounded by these Opaque caps (non-regression)

Classification:

- member Maintained / member Deprecated / unknown / lexicographic neighbor
  / exclusion / `v0.6.0` fixture against an Opaque runtime-shaped claim
- matched behavior revision is the member's revision, not the Maintained
  neighbor
- Opaque never returns `UnverifiedNewer`

Preflight and drift:

- required listed member permits
- unknown required point fails `PreflightDimension::InterfaceVersion` with
  `swallowtail.preflight_rejected` before any effect
- axis mismatch stays instance-missing or driver-incompatible as today
- editing Opaque membership on the descriptor stale-plans with
  `swallowtail.preflight_plan_stale`

Serialization / diagnostics / prepared:

- accessor round-trip equals canonical membership
- `Eq` independent of constructor order
- diagnostic code unchanged
- `baseline` / `latest_qualified` envelope on a two-member set whose text
  order disagrees with numeric build order (`b11429-…` before `b9910-…`)
- `has_version_interval()` false for Opaque, true for a Semantic fixture
- `PreparedInterfaceCompatibility` exposes the matched member assessment

Singleton regressions:

- keep `qualified_only_and_opaque_claims_do_not_infer_forward_execution`
- keep `opaque_windows_are_exact_only` as `min != max` refusal
- keep `installed_executable` and `connection_lifecycle/update` tests
- keep a Deprecated singleton Opaque constructor succeeding with stored
  Deprecated classify
- fixture shaped like a hosted facade singleton (long opaque string)
- fixture shaped like attached `b9910-f5525f7e7` and owned
  `b10069-178a6c449` on **separate** axes; do not merge them

Public API: `has_version_interval` is included in the generated current-source
public API inventory. Tom's 2026-10-09 approval
(decision `4a243040-701c-4e90-8bbc-9c2ec321125a`) permits only the additive
query in core's temporary current-source
`release-baselines/public-api-0.5.1/swallowtail-core.txt`, under Contract 036.
Immutable tagged bytes and unrelated baselines stay unchanged. Restore this
working file byte-for-byte from tagged `v0.5.1` before generating the next
minor baseline; the temporary inventory is development truth, not rewritten
release evidence. The tree no longer carries that directory; read it from
tag `v0.5.1`.

## Out Of Scope

- llama.cpp attached or owned qualification of `b11429` or `v0.6.0`
- adapter `ObservedVersion`, facade id, or driver-id edits
- hosted facade second executable segments
- live, auth, install, artifact execution, tags
- changing Semantic / Integer / CalendarDate interval rules
- raising the 32-member bound
- process or Queue status text in the repository

Route-family adaptation after core implementation needs full exact
published-hop and selected-behavior proof on one family. This design does
not credit that work.
