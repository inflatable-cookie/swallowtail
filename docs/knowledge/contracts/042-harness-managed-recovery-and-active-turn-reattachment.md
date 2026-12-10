# Harness-Managed Recovery And Active-Turn Reattachment

Status: active
Owner: Tom
Updated: 2026-12-04

## Purpose

Represent exact harness-owned retry and active-turn stream reattachment
without granting Swallowtail inference retry, prompt replay, session
replacement, or recovery policy.

This contract applies only to independently qualified harness routes. It does
not widen provider-owned background runs, provider-hosted managed agents,
session resume, or transport reconnect.

## Separate Dimensions

The following remain independent:

- provider or harness-managed retry
- Swallowtail inference attempt
- consumer retry
- active provider turn
- durable provider session
- stream attachment
- transport connection
- provider event cursor
- common runtime event sequence

A harness may retry one internal model step while the same provider turn
continues. That does not create another Swallowtail run or authorize
Swallowtail to resend input.

An active turn may outlive one stream attachment. Attaching again to that
turn is not session load, session resume, background inference, provider
rescheduling, or prompt replay.

## Managed Recovery Agreement

`ProviderRecoveryPolicy::Prohibited` is the default. A route whose selected
harness may retry internally must reject that policy before executable,
endpoint, credential, prompt, or provider effects.

The route may proceed only when:

- the plan declares exact provider-managed-recovery capability
- the request explicitly selects `ManagedAllowed`
- the exact interface range and behavior revision qualify the retry surface
- provider retention and all other operation policy dimensions still match

Managed recovery grants the harness only its documented internal behavior. It
does not grant Swallowtail authority to:

- resend a prompt or callback result
- create or replace a provider session or turn
- choose a delay, retry count, model, route, endpoint, or credential
- continue after the harness reports terminal failure
- conceal recovery evidence or flatten it into ordinary local progress

Retry records are provider evidence. Exact attempt numbers, maximum attempts,
delay, and safe status class may be normalized when the selected interface
supplies them. Provider error messages, raw payloads, prompts, tool values,
credentials, session ids, and endpoint values remain private.

Malformed, decreasing, contradictory, foreign-turn, or out-of-range retry
evidence fails closed. Swallowtail never invents an attempt count from
disconnects or repeated events.

### OpenCode HTTP

On 2026-12-07 Tom ended 1.x HTTP qualification and selected OpenCode 2.
The attached entry qualifies read-only reconciliation through its regular
session API. The callback-free detachment mapping belongs to the earlier
attached interactive profile. The owned prompting entry has managed provider
recovery and keeps the foreground server coupled to the session.
[Research 501](../../research/501-opencode-http-2-4-5-feasibility.md) records
the missing structured-output input and the boundaries of volatile SSE.

The OpenCode 2.4.5 server retries provider requests internally through its
session retry queue (`session.retry.scheduled`). Swallowtail#326 observed 11
sends of one model step over about 84 seconds against a failing loopback
provider. No config, environment, or session option disables it before
effects. Tom ruled on 2026-12-07 that `opencode.http` refuses
`ProviderRecoveryPolicy::Prohibited` before any effects, as this contract
requires. Admission returns only through a `ManagedAllowed` qualification
with a bounded attempt maximum proved before the send, exact retry evidence,
and no prompt, callback or session replay. The owned path qualified on
2026-12-08 (#659). Catalogue, history, reconciliation, import, and
deletion roles send no model requests and are outside this admission rule. Shared
preparation remains available for them. Prompting roles require a separate
prepared entry binding recovery selection before discovery (swallowtail#328).

On 2026-12-08 Tom chose a Swallowtail-owned launch and host-enforced budget
for exact OpenCode 2.4.5. The attached entry stays read-only. The new prompting
entry binds an explicit `ManagedAllowed` agreement before discovery. The
launch owns the isolated configuration and home, proves that project
configuration cannot supersede them for the selected directory, and suppresses
native title generation.

Owned startup reports caller cancellation and deadline expiry as distinct
failures. The earlier of the preparation and session deadlines, with the
caller's cancellation, bounds endpoint authorization, credential acquisition
and working-resource resolution. A pending host request is dropped and the host
settles its provisional work. A lease that arrives together with the stop is
released before open fails. If opening fails, cleanup attempts to reclaim any safely identified
session it created before joining the gateway and stopping and joining the owned
server. Cleanup also removes the launch directory and releases acquired leases.
The primary diagnostic keeps its code and carries safe evidence of cleanup issues.

All provider requests must cross the same host gateway. Its caller-visible
budget defaults to three total provider requests per submitted prompt. The
gateway counts requests before forwarding, refuses the first excess request,
and supplies exact evidence for failed settlement. OpenCode's ordered native
next-retry timestamp supplies timing evidence. Attempt numbers come from
the gateway. Any provider path outside that enforcement boundary blocks
qualification. The owned path qualified on 2026-12-08, lifting the v0.8.0
hold.
[Research 506](../../research/506-opencode-http-2-4-5-retry-queue.md) records
the native evidence and the host-gateway proof.

On 2026-12-10 Tom chose durable owned state for OpenCode session restoration
(swallowtail#406). A separately qualified owned profile keeps its isolated
session storage across close, so a restored owned session can load, replay and
continue through the same host gateway and budget. The attached entry stays
read-only. Sessions imported from an external OpenCode server stay
observational. The ephemeral owned profile keeps removing its home on close.

### OpenCode ACP recovery design

Tom approved design and bounded fake proof under Nucleus decision
`d-f3a46f363fb0a351a79be425e494788d`. Public enablement, changes to the
existing profile, and qualification require a further ruling. Exact
`1.19.5` and `1.19.6` remain `UnverifiedNewer`. The `1.19.4` claim
stays in force with its observed GitLab gateway retry recorded.
[Shipped ACP evidence](../../research/499-opencode-acp-1-19-selected-proof.md).

Tom chose native evidence first under Nucleus decision
`d-43371d3d92a81f0d52504e1bb8aa01ee`. The ambient prepared entry and
existing approvals stay in service during the proof. Both proposed
capabilities remain disabled. A changed launch mode, new authority,
caller migration or public enablement requires a separate ruling.

#### Proposed agreements

Use a separate prepared entry that receives the session's exact recovery
selection before discovery. The request defaults to `Prohibited`.
`Prohibited` refuses both candidates before any effects. `ManagedAllowed`
must name one recovery capability. Bind that capability as an exact constraint
on `ProviderManagedRecovery`, checked against the configured instance and
qualified behavior revision. The prepared session-open request must carry the
same agreement as preflight. A bare
capability or caller policy enum supplies insufficient authority.

| Candidate | Required configuration | Maximum per submitted prompt |
| --- | --- | --- |
| GitLab gateway retry on exact `1.19.5` or `1.19.6` | Built-in GitLab agentic Anthropic path with the exact admitted model and variant. Effective auto-compaction is off. | One native resend of the same model step after a gateway 401 before content, using the refreshed grant for the same audience. |
| Overflow compaction on exact `1.19.6` | Exact proved model transport with effective auto-compaction enabled. Bind the initial, summary and resumed models to the same admitted model and variant. | One bounded summary call and, after successful summary, one continuation of the same prompt. A second overflow fails the turn. |

For the gateway route, `OPENCODE_DISABLE_AUTOCOMPACT=1` is a candidate
configuration control. Prove it after config merge on each executable.
The proposed gateway retry needs a typed 401 result. The pinned GitLab
dependency can also retry on token-error text. Qualify or prevent those
additional triggers before admitting the proposed 401-only capability.

These are proposed caps. The gateway dependency's once-before-content guard
is per model stream. The shipped overflow loop can start another summary in
the same submitted prompt. Bound the proposed caps inside the admitted
harness or at a qualified before-send boundary. Observation after a send
cannot enforce them. Each proof excludes the other recovery mechanism,
OpenCode's separate session retry schedule, and SDK or transport retries.
Ordinary model steps following correlated tool results remain distinct
from retries. Workflow transport, combined opt-in, title and subagent
model calls, slash commands and automatic model fallback require their own
authority and proof. A GitLab grant or OAuth refresh retains the existing
host-owned access boundary and adds no Swallowtail credential authority.

#### Admission before effects

The host supplies one opaque checked launch binding from trusted,
effect-free registration evidence. It binds the exact executable bytes,
platform, version, driver and claim revisions, host, configured instance,
`acp --pure` invocation, environment, explicit working resource,
configuration revision, effective mode and model selection, recovery
capability and bounds, audiences, and the admitted zero or one route-owned
MCP declaration. The same agreement repeats the existing retention,
resource and credential policy. Binding evidence carries neither provider
secret values nor prompt content.

Pin the GitLab instance, OAuth refresh and gateway audiences independently
of the MCP audience. Bind login and optional cache custody to that approved
environment. A rotated credential may stay within the same host-owned login
binding. Rotation supplies no authority to change an audience or move cache
custody.

Resolve the effective configuration under launch custody. Account and
remote config, user and project files, environment overrides, default
agent, catalogue availability, variants, and the compaction agent can
affect the selected path. The shipped ACP directory snapshot uses the root
`model` when the model is present in its catalogue and otherwise can select
a different default. Require an explicit root model that resolves to the
exact admitted provider, model and variant. A catalogue change, unknown
overlay or unresolved default refuses admission.
`session/new` and its model echo occur after launch and can only confirm
the binding. They cannot supply the initial authority. Require matching
mode and model before the first prompt or any child model call and refuse
drift, including changes caused by command dispatch or a summary agent.

Compare policy, qualification and current host binding before invoking
the binary, including `--version`, and before acquiring credential or
working-resource access. Reuse Contract 010 checked process admission.
The host must carry custody atomically from admission through resource
binding and checked launch, and retain it for the operation. A validation
result followed by independent resolution and spawn leaves a race in
which resource effects can precede discovery of a stale binding.
Missing, changed, revoked or unverifiable evidence must refuse before
effects. Do not fall back to the ordinary process path. A version probe
after admission, if required, confirms identity under the same custody.
[Host launch contract](010-execution-host-services-and-inputs.md#process-service).

Today the ACP integration runs `--version` during preparation, accepts
opaque ambient environment inputs and resolves the working resource
before process start. `SessionPlanAgreement` has no recovery dimension.
The shipped configuration can select a different model if its configured
default disappears. Existing checked-process validation alone gives no
operation-scoped custody over this configuration or resource. A production
implementation needs the compound admission path and enforcement above.

The ambient entry currently admits both points as unverified. A separate
checked entry would still leave that path available. To enforce the
before-executable rule there, the host would need trusted executable
identity at approval time. A target whose version is known only after
`--version` cannot pass that gate. Requiring this evidence for the ambient
entry changes its caller requirements and needs its own ruling. Preserve
previously qualified membership while deciding how older approvals enter
that path.

#### Evidence and settlement gates

Require a qualified, versioned source of ordered, bounded recovery records.
The proposed producer reports an intent before each extra model call and
reports the correlated result. Bind records to the admitted session,
runtime turn, single outstanding ACP prompt, model step and exact capability.
The enforcing boundary checks the trigger, step identity and budget before
the call. The adapter observes that decision without directing the resend,
selecting recovery models or authorizing a new prompt.
Require settlement evidence that accounts for every effect and identifies
which assistant updates are summary work and which are answer content.
Project only safe status and supported counts and timing. Refuse missing,
foreign, duplicate, decreasing, contradictory and excessive evidence.
Ordinary ACP text, usage updates, tool continuation, and request counts
provide no recovery identity or output classification.

Require the correlated ACP prompt result after accepted evidence.
`end_turn`, refusal, native failure and `cancelled` remain distinct.
Summary use or text followed by failure never becomes a completed answer.
On cancellation or evidence failure, fence further model effects and
callbacks, cancel the same known session, close and join its child and
operation tasks, then release host custody and the working resource.
Record unconfirmed provider stop separately from local cleanup.
Swallowtail sends no replacement prompt and claims no replay, schema,
usage or retention capability from recovery.

Both exact shipped points need separate proof of selection and pre-effect
enforcement, including a changed default, credential audiences, rejection
of out-of-policy retries, malformed evidence, and joined close. The
overflow gate also needs image-bearing history, successful and fatal
compaction, failure after summary usage, ordering and cancellation during
summary or continuation. Keep the existing one-entry MCP, permission
correlation and exact `1.18.18` live honouring boundary.

Stock ACP forwards neither the GitLab gateway retry decision nor typed
overflow and summary boundaries. Its event bridge uses the internal
session status to observe idle and publishes ordinary assistant text for
summary output. The separate native session retry schedule is also
outside this evidence surface. The proposed gate is exercised only with
fakes. Qualifying either point needs an exact shipped or separately
authorized, correlated enforcement and observation surface with proof
against the selected artifact. An external plugin would change the
`--pure` boundary. A transcript filter or ambient config promise cannot
close the gap.

The test-only admission and settlement model (preserved at `v0.7.1` in `crates/swallowtail-adapter-opencode/tests/acp_recovery_design.rs`)
checks exact opt-in, configuration drift, refusal by the ordinary process
service, recovery budgets, same-turn evidence, cancellation and join order.
Its typed signals are synthetic. They establish no shipped support.

#### Native producer result

The confined [exact-artifact probes](../../research/500-opencode-acp-native-recovery-producer.md)
found no producer that meets either agreement on the selected shipped
path. Both conclusions have independent proof requirements.

- **GitLab gateway retry on `1.19.5` and `1.19.6`.** A single prompt
  resent two separate model steps after gateway 401 responses, with an
  approved MCP tool result between the steps. Each stream allowed one
  resend, and token-error text on a 403 also triggered a resend. The
  reduced ACP transcript matched the no-401 tool turn. The missing
  control is a shared prompt budget and a typed before-content trigger
  at the GitLab resend branch. The missing signal is an ordered attempt
  and settlement record for that same step and prompt. The smallest
  upstream path is for OpenCode to pass the prompt budget and correlation
  into the built-in GitLab provider, have the stream retry branch enforce
  it before forwarding the request, and drain its safe records through
  the ACP event bridge before the prompt result.
- **Overflow compaction on `1.19.6`.** The enabled path completed two
  summaries and two continuations within one prompt. Config and
  environment controls turned automatic compaction off entirely.
  Summary text used the same ACP update as answer text. The internal
  compaction marker follows the effect. The missing control is a
  one-cycle prompt budget at the summary and continuation dispatch
  points. The missing signal is an ordered record for each phase,
  including a content role and final result for the same prompt. The
  smallest upstream path is to enforce the budget in the native session
  prompt loop and carry the phase and content evidence through ACP.

OpenCode's general session retry schedule remains outside both scopes.
Require separate suppression and proof before either new capability is
eligible. The version-currentness planner owns independent native
qualification of the two producers, including proof that out-of-budget
calls never reach the model. An alternate host-mediated or instrumented
artifact needs its own identity and authority ruling. An upstream fix
qualifies only the artifact on which the producer is proved. The stock
`1.19.5` and `1.19.6` points keep their independent proof gates.
A process or network trace can corroborate sends. It cannot supply the
missing harness decision, cap, or terminal evidence.

#### Proposed approval migration

Start with a host-side inventory of existing approvals. Register a
trusted digest, platform and exact version from verified package records
or an independently qualified host registration. Match it to the same
approved executable, environment, login audience and working-resource
authority. Keep this evidence alongside the approval while existing
callers continue through the ambient entry. An opaque executable reference
or a version string by itself is insufficient migration evidence.

At a separately approved cutover, permit existing approvals for
previously qualified points to exchange their matching registered
evidence for a revised approval without expanding authority. Preserve the
deprecated segment, the `1.18.36` gap and exact `1.18.18` MCP evidence.
Keep the `1.19.4` GitLab retry finding visible as part of legacy behavior.
Older targets with missing or stale identity need renewed host approval
before the proposed pre-launch gate can accept them. Running sessions
retain their existing close and join obligations. New launches and
fresh-state restoration revalidate the revised binding.

For `1.19.5` and `1.19.6`, registration alone carries only version
identity. At cutover, keep those points unqualified and fence launch
before effects pending the exact native proof and an affirmative caller
opt-in on a new prepared request. Changing the ambient entry or
grandfathering legacy approvals through a new enforcement policy belongs
to the operator's cutover ruling.

## Active-Turn Reattachment Agreement

Stream reattachment is separately disabled by default. A positive bounded
policy requires an exact capability and maximum count.

One reattachment must preserve:

- configured instance and exact driver
- endpoint audience and credential lease
- execution host and topology
- provider session and active turn or prompt identity
- runtime run or runtime turn
- model route and selected model
- deadline and cancellation control
- last accepted provider cursor

The adapter opens a new stream attachment and submits no prompt, callback
result, session-create, or inference request. The provider must acknowledge
the exact target and accept continuation strictly after the last durable
cursor.

Duplicate events already accepted may be discarded only by exact cursor
identity. Missing, decreasing, foreign, contradictory, malformed, unknown, or
resynchronization-required evidence fails closed. Projected runtime events
retain their own monotonic sequence.

The first Kimi proof permits one reattachment. Exhaustion is a transport
failure with potentially continuing provider work. It never becomes another
reattachment loop, polling loop, prompt replay, recovery attempt, or fallback.

## Before And After Effect Truth

Stream loss before a valid provider turn or prompt reference is known cannot
be recovered. The operation reports safe unconfirmed provider state and sends
no replacement prompt.

After a valid reference exists, one authorized reattachment may occur while
the same deadline remains live. Reattachment failure cannot prove that
provider work stopped.

Cancellation or deadline while detached still targets the same known provider
turn through an independently qualified control path. If the control request
or provider result cannot be confirmed, local terminal state and remote stop
truth remain separate.

## First Kimi Subset

The first proof binds:

- Kimi Code headless `0.29.0..=0.29.2` managed retry records
- Kimi local server exact `0.28.1`, exact `0.29.0`, and
  `0.29.1..=0.29.2` managed retry records
- Kimi local-server WebSocket protocol v2 `{seq, epoch}` cursors
- one maximum local-server active-turn reattachment
- the same bearer credential lease, loopback endpoint, provider session,
  prompt id, model, working resource, deadline, and execution host
- exact subscription acknowledgement with one accepted session and no
  resynchronization requirement

Kimi ACP does not inherit either capability. Kimi headless has no stream
reattachment. Kimi local-server background execution remains non-applicable:
the retained object is a harness session and turn, not a Contract 021
background direct-inference operation.

The selected default Kimi v1 headless runner may retry internally. The
experimental v2 runner remains excluded. Stable versions above `0.29.2`
remain visible unverified-newer and require explicit caller acceptance without
extending the guaranteed recovery or reattachment range.

## Cancellation, Deadline, And Cleanup

Every terminal path:

1. stops new input and callbacks
2. closes the current stream attachment
3. sends exact native interruption when qualified and still required
4. joins every attachment and operation-scoped task
5. releases working resources and credential leases in route order
6. stops an owned foreground harness only after its network work joins

An attached harness is preserved. An owned foreground harness is not detached
to keep provider work alive. Drop performs no reattachment, prompt replay,
cancel, or cleanup claim.

No global executor, detached reader, retry task, reconnect loop, poller,
timer, callback, credential task, or cleanup task is permitted.

## Conformance

Deterministic exact-range fixtures prove:

- prohibited recovery rejected before effects
- explicit managed recovery accepted only on selected Kimi roles
- exact retry attempt, maximum, delay, ordering, and redaction
- malformed, decreasing, contradictory, and foreign retry rejection
- reattachment disabled and one-maximum policy agreement
- same-session, same-prompt, same-turn, same-cursor reattachment
- no prompt, callback, session, model, route, or access replay
- duplicate discard and gap, epoch change, foreign session, resync, malformed
  acknowledgement, and second-disconnect failure
- cancellation and deadline before attachment, while detached, and after
  reattachment
- attached and owned-foreground topology cleanup
- joined network and task work before credential release

Default QA uses no Kimi executable, account, credential, provider request,
paid inference, container, or model server.

## Acceptance

- provider-managed recovery is explicit and route exact
- prohibited recovery cannot silently permit harness retry
- reattachment never becomes retry, replay, resume, or fallback
- session, turn, prompt, attachment, cursor, and runtime identities stay
  separate
- uncertain provider work remains uncertain
- exact version and support authority remain visible
- every local task joins before access release
