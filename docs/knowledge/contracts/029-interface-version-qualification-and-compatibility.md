# 029 Interface Version Qualification And Compatibility

Status: active
Owner: Tom
Updated: 2026-12-07

## Purpose

Keep fast-moving harness, SDK, service, protocol, and facade releases usable
across the installed-device lifetime of a consuming application. One
Swallowtail release must be able to support a maintained version window rather
than only the upstream release current on its publication date.

## Separate Version Axes

Adapter-driver release, executable or package release, embedded SDK release,
wire protocol, provider API date, schema artifact, protocol facade, configured-
instance revision, model-route revision, and mutable model alias remain
separate identities.

One version cannot stand in for another. A stable wire protocol does not prove
that every harness release using it behaves alike. A package semver does not
version an unversioned hosted API. A moving model alias is catalogue evidence,
not an interface compatibility claim.

## Exact Observation And Maintained Window

A configured instance records the exact safe version observed or selected for
each interface axis relevant to its driver. The immutable preflight plan binds
those exact points. Execution never receives only a range and guesses which
artifact or service it reached.

A driver compatibility claim owns one qualified support window for one
interface axis. It records:

- one inclusive baseline: the oldest release still supported
- one inclusive latest-qualified boundary
- one or more ordered support segments between those boundaries
- the behavior revision used to decode and map each segment
- whether each segment is maintained or deprecated-but-still-supported
- exact excluded releases inside an otherwise supported segment
- whether exact ordered versions above the latest-qualified boundary may run
  as unverified newer releases

## Segment Support Status

One shared meaning governs support status across every adapter claim. Support
status is derived automatically from the segment's behavior revision:

- the segment carrying the claim's newest behavior revision is `Maintained`:
  targeted for new integrations
- every segment carrying an older behavior revision is `Deprecated` by
  definition: retained for existing installed harnesses, not targeted for new
  integrations

Deprecated is not a per-segment maintainer judgment and does not require a
scheduled removal date. It means the covered behavior revision is legacy
within the claim: it passes preflight with visible deprecated status while
old harnesses exist, and moving the baseline in a later Swallowtail release is
a called-out compatibility-window change. A segment may also be deprecated
explicitly before removal per the upgrade workflow, which is the same label.

A single-revision claim is therefore `Maintained` throughout. A claim whose
segments share the newest revision is `Maintained` throughout; a claim whose
older-revision segments were labeled `Maintained` today is mislabeled and
relabels under the migration rule below.

### Migration Rule For Existing Claims

Existing claims keep their segment boundaries, revisions, exclusions, and
membership unchanged. Only support-status labels follow the rule:

- the segment with the claim's newest behavior revision is labeled
  `Maintained`
- every other segment is labeled `Deprecated`

Label-only relabeling of existing claims lands in card 162
(claim identity and claim-less posture); no claim content changes in this
decision card. The codex claims (old retained-search behavior as `Deprecated`)
already conform. The kimi legacy-reasoning segment, currently labeled
`Maintained`, relabels to `Deprecated` in that card.

Segment starts are compatibility milestones. A new milestone is required when
framing, schema, lifecycle, capability, invocation, authentication, failure,
cleanup, or deprecation behavior changes while the same driver remains useful.
The driver may dispatch privately by the exact bound version and milestone
behavior revision. Consumers still use the same operation shape.

The initial claim may be a one-point window. Later evidence may add:

- a wider segment using the same driver behavior
- a new milestone segment for changed behavior
- disjoint compatible groups around known breaks or exclusions
- a closed range only when the upstream version scheme has ordering semantics,
  upstream compatibility evidence supports the interval, and conformance
  covers its boundaries and known breakpoints
- explicit exclusions for withdrawn, vulnerable, or behaviorally incompatible
  releases

Semantic versions, ordered integers, and calendar dates may define ordered
windows. Opaque versions permit exact one-point segments only. Syntax alone is
not compatibility evidence. `latest`, ambient executable discovery, and silent
downgrade or upgrade are not claims.

Classification has three outcomes:

- qualified: inside a maintained or deprecated segment and not excluded;
  Swallowtail's frozen corpus and conformance guarantee the mapped behavior
- unverified newer: an exact valid ordered version above latest-qualified,
  where the claim permits forward attempts and the point is not excluded;
  execution is allowed but carries no compatibility guarantee
- incompatible: below baseline, inside an unsupported gap, explicitly
  excluded, a non-qualified prerelease, malformed, unordered outside an opaque
  exact segment, or rejected by a qualified-only claim

An unverified-newer attempt uses the most recent qualified adapter-private
behavior revision. This is not a provider, model, endpoint, credential, or
route fallback. The exact observed version remains bound and visible as
unverified. Required schema, lifecycle, capability, authentication, and event
drift still fails safely during execution.

Claims choose their newer-version posture explicitly. Ordered claims may
permit unverified newer attempts. Opaque claims remain qualified-only because
they cannot establish ordering. Known-bad exclusions may sit above the current
qualified boundary so a later vulnerability or protocol break can close one
exact point without pretending nearby releases are qualified.

Deprecation is not immediate removal. A deprecated segment remains executable
and observable as deprecated for the claim revision that still supports it.
Removing it moves the baseline in a later Swallowtail release and must be
called out as a compatibility-window change. A consuming application may warn
or require an upgrade, but Swallowtail does not silently substitute a route.

The claim has its own revision. Changing qualified membership, exclusions,
newer-version posture, evidence, or support authority changes that revision
and therefore invalidates stale plans.

## Finite Exact Opaque-Set Design Authority

Tom's 2026-10-08 board answer to decision
`81c79a19-0035-4b5e-b241-a400380c7f4a` is “Approve exact opaque-set
contract/design extension”. A separately reviewed design may extend the core
claim representation to a bounded finite set of exact opaque runtime points
under the same axis. Preserve existing exact points and callers; each added
point needs its own frozen identity and behavior evidence. Opaque claims stay
`QualifiedOnly`, with no ordered interval, inferred interior or forward
support, silent upgrade, or replacement of existing consumers. A semantic
release tag is not an opaque runtime identity.

The representation, bounds, validation, classification, preflight,
serialization, public-API compatibility, Contract 036 classification, and
core implementation acceptance live in
[Spec 015 Bounded Finite Exact Opaque Compatibility Claims](../specs/015-bounded-finite-exact-opaque-compatibility-claims.md).
Tom's 2026-10-09 “Approve the two.” answers decision
`4a243040-701c-4e90-8bbc-9c2ec321125a`, authorizing the separate bounded
implementation of independently reviewed Spec 015. This includes the reviewed
`has_version_interval` query, raw 32-yield member/exclusion iterator bounds,
exact equality membership, preflight-before-effects, stale-plan and prepared
assessment proof, preserving singleton and ordered-scheme behaviour. That
temporary current-source exception is closed. `0.5.1` no longer carries the
additive query: every version-labelled baseline was restored byte-for-byte
from its own tag before the `0.6.0` candidate generated its baselines, as
Contract 036 requires, so `has_version_interval` now appears only in the
`0.6.0` inventory. No route claim or version movement follows from this
correction. Newly refused over-limit inputs receive truthful minor
compatibility classification; additional consumer or authority changes return
separately. Independently reviewed implementation precedes the retained
route's own qualification proof.

Core source now implements Spec 015's bounded exact opaque member set. It
keeps one claim per axis, caps raw member and exclusion iteration at 32,
classifies Opaque members by exact equality, and does not infer interval or
forward support. Production claims remain unchanged. Each route that adds a
member still needs its own exact artifact and selected-behavior qualification;
implementation review does not supply that proof. For llama.cpp, retain
attached `b9910-f5525f7e7` and owned `b10069-178a6c449`; newer `b11429` and its
correlation to release `v0.6.0` require independent route proof and selection
adaptation. This implementation supplies neither behavioral qualification nor
artifact execution, authentication, live work, installation or tag authority.
Any other public authority or lifecycle change returns for a separate ruling;
Contract 036 release compatibility remains independent.


## Upgrade Workflow

Supporting upstream movement should normally require:

1. observe the exact interface versions and capability surface
2. add or update a frozen corpus for changed behavior
3. run the existing provider-neutral profile and adapter assertions
4. extend the latest segment when behavior is unchanged, add a milestone when
   adapter-private mapping changes, or create a new driver/facade revision when
   the public lifecycle changed materially
5. publish the new configured-instance revision and claim evidence
6. deprecate an older segment before moving the supported baseline when the
   application/device support policy requires an overlap period

Qualification may be batched into normal Swallowtail releases. A new upstream
patch does not require an immediate Swallowtail release when the claim permits
unverified newer attempts. This keeps routine qualification small while
retaining old installed harnesses deliberately. It also prevents compatibility
shims from accumulating in core. Provider-specific decoding and migration stay
inside the owning driver unless two adapters prove a shared protocol boundary.

### Consumer Guarantees and Bounded Authority

Qualification is against the consuming route's named guarantees and the
authority already approved for that route. For the exact official artifact,
name the affected guarantees and authority, then prove both the selected
shipped behavior and the prepared adapter response against them. A change in
selected provider behavior is evidence to investigate; it does not by itself
change the consumer guarantee or require a new public driver.

Keep exact artifact identity, frozen evidence, and prepared-route conformance.
Reuse retained identity and unchanged evidence. Scope the investigation to
changed shipped paths that can affect the named guarantees or authority. When
public source cannot be correlated to the artifact, retain the complete
shipped-tree inventory and selected-artifact proof requirements. Artifact
evidence establishes identity; changelogs find candidate changes; prepared
adapter fakes establish the adapter response. None of these alone proves an
unobserved vendor effect. An unresolved selected effect leaves that exact point
unqualified until a concrete proof owner or adaptation resolves it.

Within an approved one-family scope, adapt a changed provider behavior when
the prepared route can still meet its named guarantees within the same
authority. Preserve meaningful provider variation in capability evidence and
the existing behavior revisions. Keep the current revision when the mapped
behavior is unchanged; use a private milestone when adapter mapping changes.
A change to a public guarantee, approved authority, or task scope still needs
its applicable ruling. Route-specific rulings remain in force.

### In-Run Latest Movement

A one-family run targets the official stable that was latest when the lane
was promoted. When official latest moves again before the identity commit
lands, the worker does not stop by default. It re-probes official latest,
adds every newly published stable as a further hop, recomputes identity for
each added hop from official artifacts, and extends the same hop-by-hop
selected-surface ledger. The run stays identity-before-claim: no claim edit
happens until every hop in the extended set is classified.

The extension is bounded. The worker stops and escalates to the operator
when:

- an added hop changes a named consumer guarantee or approved authority, or
  requires a public lifecycle change;
- an added hop is a major-line reset;
- identity for any hop disagrees across official channels;
- latest moves again after the identity commit has landed, in which case the
  later stable remains `UnverifiedNewer` until the next checkpoint or family
  run rather than reopening the claim.

The pre-push recheck remains mandatory. A move found at that recheck follows
this same rule: extend before the identity commit, record after it.

A selected mapped change that preserves the named guarantees and authority
may be adapted and qualified in the same one-family run. Before the identity
commit lands, include each newly published stable as another hop and prove it
under the same rule. Preserve the exact-pin boundary and do not reopen a claim
for a later point first observed after the identity commit.

### No Terminal Stop — 2026-09-24

Operator direction (Tom, 2026-09-24): staying on an older ceiling is not an
outcome. When an identity run finds that official stable changes a selected
mapped surface, compare that change with the route's named consumer guarantees
and approved authority under [Consumer Guarantees and Bounded
Authority](#consumer-guarantees-and-bounded-authority). A compatible adapter
change is qualified within the approved one-family scope; the record preserves
the provider variation and the adapter's behavior revision. A selected-path
change alone is not a stop. A change to a public guarantee, approved authority,
or approved scope still requires its applicable ruling.

- The planner briefs an adaptation task as soon as the stop lands and lists
  it under the `version-currentness` Queue lane. That task owns concrete proof
  or adaptation for the then-current official stable; an unresolved selected
  effect leaves that exact point unqualified until the work resolves it.
- Follow the Upgrade Workflow: retain the current behavior revision when the
  mapping is unchanged, use an adapter-private milestone when mapping changes,
  and seek a ruling for a public lifecycle or guarantee change or an authority
  change.
- When the provider removes or weakens behavior, prove whether the prepared
  route can still meet its guarantees. If it cannot, the point remains
  unqualified under the current route contract; a change to the public
  guarantee needs its applicable ruling under Contract 061.
- `UnverifiedNewer` under `AllowUnverified` remains the posture while the
  adaptation task is open. A stop with no owning task is a defect.
- This rule applies to tier-1 routes. Generic descriptors and cut routes
  follow [Currentness By Tier](#currentness-by-tier--2026-12-07).

Shared native artifact identity can support multiple routes, but each route
still needs its own selected-path proof. Examples remain route-specific. Pi
RPC's accepted native cache-warming effect is handled as a session-scoped notice
while its turn guarantees and approved authority remain intact; the
session-level provider usage limitation remains recorded ([Research
496](../../research/496-pi-rpc-1-8-0-identity-and-qualification.md)).
OpenCode HTTP `1.19.6` recovery remains unqualified because the shipped
schema and replay failures break the selected route guarantees
([Research 498](../../research/498-opencode-http-1-19-6-schema-fidelity.md)).
Kimi ACP process mediation remains governed by its explicit operator ruling
([Research 403](../../research/403-kimi-code-acp-2-1-1-currentness-stop.md)).

### Artifact Authority Without Public Source

Some published packages cannot be correlated to public source: metadata may
omit a source commit, the public repository may exclude the shipped
implementation, or the artifact may come from a private monorepo. In that
case, the published artifact tree and its exact digest are the support
authority. A public tag, repository changelog, or similarly named source tree
is discovery evidence only and cannot prove shipped behavior or source parity.

The identity record states this narrower authority explicitly. Qualification
freezes and inspects the complete shipped tree and tests the selected behavior
against that artifact, scoped to the named consumer guarantees and approved
route authority. The narrower authority changes the evidence source, not the
complete-tree or selected-artifact proof requirements. Rapid publication
cadence does not waive exact identity, one-family qualification, or the
requirement to recheck the official point immediately before a support claim.
An initial claim may therefore stay on one exact qualified point until another
artifact has its own evidence.

## Currentness By Tier — 2026-12-07

Operator ruling (Tom, 2026-12-07): "If a route is supported, we keep it up to
date." Currentness stays, scoped by the route's tier in [Route
Dispositions](../architecture/route-dispositions.md).

- **Tier 1** (specialised routes): this whole contract applies. Exact-version
  qualification, maintained windows, and No Terminal Stop.
- **Generic ACP descriptor**: qualified by one repeatable scenario on the
  exact official artifact. The scenario covers launch and access, session
  open, prompt and events, cancel, and joined teardown. Results are kept per
  descriptor and exact artifact. A failure gets an adaptation owner; a
  failing point stays unqualified until that work resolves it.
- **Omitted capabilities**: what the generic implementation doesn't carry
  stays a producer gap wherever the feature matrix tracks it.
- **Negotiation**: ACP initialize and session negotiation may narrow a
  descriptor's claims or stop an attempt. They never promote unverified
  evidence to qualified support (Preflight And Discovery). A stable ACP wire
  version doesn't qualify a harness release (Separate Version Axes).
- **Generic chat route** (Tom, 2026-12-07, answering Q-010): qualified like
  a generic ACP descriptor. One repeatable scenario per approved endpoint, on
  that endpoint's exact official release, covering endpoint and credential
  audience, model selection and returned-model agreement, a streamed turn,
  cancel, and bounded teardown. Results are kept per endpoint and exact
  release. A failure gets an adaptation owner.
- **Cut routes** (slated for cutting in the register): no new adaptation
  tasks. Existing claims stay as released until removal. Their open
  currentness items retire with the route under `lane:reframe-0-8`.

## Recurring Currentness Checkpoint

Swallowtail revalidates every supported route family, scoped by tier, against
official stable points through a named currentness checkpoint, not through calendar CI or
registry `latest`. The checkpoint is a standing item in
Queue lane (`version-currentness`), never finished.

A checkpoint:

1. observes safe local `--version` where a tool is on `PATH`
2. records official npm, GitHub, crates.io, or vendor-registry stable points
3. compares those points to each adapter claim and the production
   feature-matrix bound
4. classifies each family as unchanged, visible unverified-newer, record-only
   deferred, or a material candidate for a dedicated range card
5. writes a research record; it does not itself change a claim

The checkpoint covers installed harnesses, attached runtimes, owned serving,
hosted API facades, embedded SDK pins, and shared ACP schema. Preview,
nightly, alpha, and development channels do not change stable truth. A hosted
"latest model" is not an interface axis. Packaging, desktop About, and
unofficial launchers do not substitute for the named compatibility axis.

For ACP schema identity, keep annotated tag-object signature status separate
from source-commit verification. `schema-v1.24.1` has an unsigned tag object;
GitHub verifies source commit
`1761180eeddf0828d4ecc367106a632c61be06d9` separately, with key
`B5690EEEBB952194` attached to that commit verification. See the
[Research 406 correction](../../research/406-shared-acp-schema-v1-24-1-identity.md#correction-2026-10-11-task-180)
and [identity fixture](../../../crates/swallowtail-protocol-acp/tests/fixtures/acp-schema-v1.24.1/identity.json).

Cadence is operator-triggered: after a consumer defect on an unverified-newer
point, after a cluster of stables move, or when the operator asks. It is not
a required CI job and not an install, update, login, or prompt session.

Claim changes follow the Upgrade Workflow on one family at a time. Exact-pin
and qualified-only claims stay rejected above the pin until that family has
its own corpus. A major-line reset on the same package is an identity
investigation, not an unverified-newer default. When the product remains in
scope, the normal outcome is a same-axis milestone segment after corpus
evidence, not fail-closed refusal and not silent inheritance from the prior
major window.

Research 091 and 127 are the method specimens. The operator runbook is
[Version Currentness Checkpoint](../operations/version-currentness-checkpoint.md).

## Preflight And Discovery

Discovery reports the exact safe version and its qualified,
unverified-newer, or incompatible classification. Qualified observations carry
their matching behavior revision and the derived support status: `Maintained`
for the claim's newest-revision segment, `Deprecated` for every
older-revision segment (see Segment Support Status). Unverified-newer
observations carry the latest-qualified boundary and the
adapter-private behavior revision available for a forward attempt. Discovery
does not install, upgrade, downgrade, authenticate, or choose another driver.

Discovery may carry **install guidance** on an absent-executable outcome:
a provider-neutral text value holding the harness display name, the vendor's
own recommended install command, the vendor documentation URL, and the date
the guidance was frozen. Guidance is descriptive only. It is never executed,
never inferred from a package manager, and never a classification; a
present executable carries none. Adapters source it from the vendor page
they cite. (Amended 2026-09-06 for g05.029 card 088.)

Contract 057 may derive an instance update observation from these claims and
from Contract 032 observations. It does not create a second currentness
system, install, or authenticate.

Preflight checks every required exact interface point against the configured
instance and selected driver claim before provider work. Missing, substituted,
excluded, retired, unsupported-gap, or incompatible points identify the
interface-version dimension without exposing paths, tokens, raw manifests, or
provider payloads. Deprecated points pass while retaining visible deprecated
status. Permitted unverified-newer points also pass while retaining their exact
unverified classification. Consumers may warn, require confirmation, or reject
before configuration; Swallowtail does not relabel the attempt as qualified.

Hosted APIs with no trustworthy version observation use an exact dated facade
or evidence revision. They do not invent a semantic version. Runtime capability
negotiation may narrow qualified behavior or stop an unverified attempt; it
cannot convert unverified evidence into qualified support.

Exact-only surfaces (Bedrock Runtime service, Bedrock catalogue service,
llama-cpp attached and owned) keep this posture by explicit recorded
disposition rather than by silence: see Exact-Only Claims in the provider
route matrix. Bedrock Runtime's SDK axis has a separate ordered claim. The
Bedrock catalogue SDK's exact claim was reopened for the approved v0.5.2 sweep
and now has its own evidence-backed semantic claim; that qualification does
not infer support for either service API.

## Conformance

Each compatibility claim records:

- driver and transport/facade identity
- version axis, ordering scheme, baseline, and latest-qualified boundary
- milestone segments, behavior revisions, deprecation states, and exclusions
- evidence date and support authority
- frozen corpus or maintained upstream evidence
- conformance profiles and provider-specific assertions run
- known exclusions, semantic breakpoints, and newer-version posture

Default QA covers the baseline, latest-qualified boundary, both sides of every
milestone, every deprecated segment, each exclusion and its neighboring
accepted points where they exist, and one representative interior point for a
non-singleton segment. Claims that permit forward attempts also cover one exact
newer stable point, exact-version preservation, unverified diagnostics, and
runtime drift failure. Historical corpora remain in the repository while their
segments are supported. Live probes remain separately gated.

## First Pi Mapping

The first Pi RPC claim contains one semantic-version segment whose baseline and
latest-qualified boundary are both
`@earendil-works/pi-coding-agent@0.80.10`. The configured instance and preflight
plan bind that exact point separately from strict-LF RPC framing, Pi's
downstream provider and model, Swallowtail's adapter version, and the instance
revision.

The qualified package window currently extends through exact published `1.8.0`
on `pi.rpc.package-window-2`, retaining earlier segments and unpublished gaps
(`0.83.1`, `0.84.5`, `0.85.2`, `0.86.2`, `0.87.2` through `0.98.x`, `0.99.3+`,
`1.0.5+`, `1.1.1+`, `1.2.1+`, `1.3.1+`, `1.4.1+`, `1.5.3+`, `1.6.2+`, and
`1.7.1+`). Later stable Pi releases remain unverified newer.

Under the operator's scoped Pi RPC route-support reframe ruling (2026-12-03,
[Research 496](../../research/496-pi-rpc-1-8-0-identity-and-qualification.md)),
`pi.rpc` supports Pi's ordinary cache warming under the already-approved
executable, configuration, and delegated credential custody without forcing
cache warming off or relocating the agent directory. Recognized native
`cache_warm` `entry_appended` records are admitted as session-scoped notices so
they neither fail an idle session nor enter per-turn usage, activity, callbacks,
or terminal handling, while malformed records and turn-scoped out-of-turn events
still fail closed. From `1.6.0` through `1.8.0`, the distinct behavior revision
`pi.rpc.strict-lf-v1.6.0-aborted-tool-pairs` documents Pi's provider-reported
tool start/end pairs in interrupted batches without inferring skipped execution
from display text or missing duration. This ruling is specific to `pi.rpc` and
does not alter sibling routes or the general qualification workflow.

A later compatible Pi release can extend the latest-qualified boundary after
its corpus passes the same assertions. A behavior change adds a milestone and
retains the older segment while its baseline remains supported. A public
protocol or lifecycle break creates a new claim or driver revision; it does not
weaken or erase the old proof.

The Pi SDK sidecar is a separate driver and compatibility claim. Its first
proof binds exact `@earendil-works/pi-coding-agent@0.84.2` on the
`pi.sdk-sidecar.package` axis to source-tagged sidecar and
`pi.sdk-sidecar-v1` behavior revisions. The initial claim is a qualified-only
one-point segment. It does not inherit the RPC package window, RPC behavior
revision, or RPC unverified-newer posture even though both routes use the same
upstream package release.

The configured instance also binds the exact Node runtime and sidecar wire.
Changing the runtime requirement, sidecar protocol, SDK lifecycle surface, or
session attachment behavior requires its own corpus and claim revision.
Preparation and catalogue preflight select one wire and its matching sidecar
source before launch. Start-up checks the observed identity against that
binding. An identity mismatch fails the operation and joins the process.

## Oh My Pi Mapping

Oh My Pi is not another point on `pi.package`. Its first claim binds
`@oh-my-pi/pi-coding-agent@17.2.9` on the separate `oh-my-pi.package` axis and
the `oh-my-pi.rpc-v2-v17.2.9` behavior revision. Exact npm integrity, release
commit, RPC negotiation, frame bounds, pre-turn lifecycle, and terminal event
are frozen together.

The qualified package window currently extends through exact `17.4.0` on that
same behavior revision. Later stable OMP releases remain unverified newer.
They do not extend the guarantee or inherit new command, tool, session, or
subagent authority. `pi.rpc` and `oh-my-pi.rpc` cannot substitute for each
other.

## OpenAI Background Mapping

The current OpenAI Background claim binds exact opaque facade point
`openai-responses-background-2026-08-23-service-tier` on axis
`openai.responses-background-facade` to behavior revision
`openai.responses-background-v3` and claim revision
`openai.responses-background-window-1`. The earlier point
`openai-responses-background-2026-08-23` with behavior revision
`openai.responses-background-v2` remains frozen historical evidence and is not
a second executable segment.

The current point admits adapter-local explicit `service_tier: "default"` only
for ordinary attached runs and one in-process reattachment. Omission remains
distinct and preserves the earlier create bytes. The binding qualifies
requested and dispatched state only; it does not observe the returned tier or
claim project configuration, price, latency, capacity, entitlement, fallback,
or provider acceptance. Active-run detachment rejects before effects, and an
adapter-owned cursor marker makes selected-tier checkpoints non-reconcilable
before network work. Other current request and returned-tier spellings remain
withheld.

## Gemini Live Mapping

The current Gemini Live claim binds exact opaque facade point
`google.generativelanguage.v1beta.GenerativeService.BidiGenerateContent.thinking-output-max-context-compression-2026-08-23`
on axis `gemini.live-facade` to behavior revision
`gemini.live-preview-manual-pcm-rollover-thinking-output-max-context-compression-v4`
and claim revision `gemini.live-preview-window-4`. The adapter-owned prepared
model-route revision is `prepared-4`.

The pre-thinking exact point
`google.generativelanguage.v1beta.GenerativeService.BidiGenerateContent` and
behavior revision `gemini.live-preview-manual-pcm-rollover-v1`, and the later
thinking-capable point
`google.generativelanguage.v1beta.GenerativeService.BidiGenerateContent.thinking-2026-08-23`
with behavior revision `gemini.live-preview-manual-pcm-rollover-thinking-v2`,
and the later output-maximum point
`google.generativelanguage.v1beta.GenerativeService.BidiGenerateContent.thinking-output-max-2026-08-23`
with behavior revision
`gemini.live-preview-manual-pcm-rollover-thinking-output-max-v3`, remain frozen
historical evidence. None is a second supported opaque claim. The current
driver rejects a plan carrying any superseded point before endpoint,
credential, or socket work.

Exact model `gemini-3.1-flash-live-preview` admits caller-selected
`minimal|low|medium|high` through the current point. Omission remains distinct:
it dispatches the route's fixed `MINIMAL` setup on initial and planned-rollover
connections without claiming `ReasoningSelection`. One selected value remains
immutable across initial setup, one planned rollover, and fresh restoration.
This qualifies dispatch only; provider acceptance and effective reasoning depth
remain unclaimed.

The current point admits an optional caller-selected positive output-token
maximum in `1..=65_536`. It dispatches exactly as
`generationConfig.maxOutputTokens` and remains immutable across initial setup,
one planned rollover, and fresh restoration. Omission leaves the member absent
and claims no `OutputTokenLimit`. This also qualifies dispatch only; provider
acceptance and effective generated length remain unclaimed.

The current point also admits an optional adapter-local default-only
`GeminiLiveContextWindowCompression::sliding_window()` selection. It dispatches
exactly as `contextWindowCompression.slidingWindow = {}` and remains immutable
across initial setup, one planned rollover, and fresh restoration. Omission
keeps the member absent and preserves the prior setup bytes. Explicit
`triggerTokens` and `targetTokens` forms remain withheld. This qualifies setup
dispatch only; provider acceptance, effective compression, retained history,
duration, savings, and semantic continuity remain unclaimed. No portable
capability or shared realtime request field represents the selection.

## Acceptance

- exact runtime observations remain distinct from compatibility claims
- separate version axes cannot substitute for one another
- one Swallowtail release guarantees baseline-through-latest-qualified
  installed versions with explicit intermediate milestones
- ordered newer releases may execute without becoming guaranteed support
- adding a qualified release or milestone does not require a new common
  operation API
- ranges are ordered, evidence-backed, bounded, deprecation-aware, and
  exclusion-aware
- support-floor movement is explicit and follows an observable deprecation
  period when application policy requires one
- known-incompatible and unordered unknown versions fail closed without
  installation or fallback
- permitted unverified-newer versions retain exact identity and never become
  qualified implicitly
- stale claims and configured-instance revisions invalidate preflight plans
- provider payloads and host paths stay outside stable diagnostics
