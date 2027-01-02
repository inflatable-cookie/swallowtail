# Observable Agent Activity And Disclosure

Status: active
Owner: Tom
Updated: 2026-08-04

## Purpose

Expose provider-visible intermediate agent activity through the existing
ordered operation stream without exposing hidden reasoning, flattening route
differences, or moving consumer presentation and persistence into
Swallowtail.

This contract applies to structured runs and interactive turns. Direct
inference, harness execution, and catalogue operations retain their separate
operation shapes.

## Separate Concepts

The following remain independent:

- provider-native event
- portable runtime event
- observable activity
- assistant message
- final operation output
- provider-visible reasoning summary
- hidden provider reasoning
- callback exchange
- consumer transcript
- consumer work-log projection
- raw provider payload

An ordered stream does not imply rich activity. A tool-capable route does not
imply harness-owned tool visibility. An interactive session does not imply
provider item lifecycle. A direct model response does not imply agent work.

## Transport Boundary

Run and turn handles continue to expose one event stream. No second observable
operation, global event bus, detached recorder, or consumer-specific facade is
introduced.

`StreamingEvents` continues to mean ordered bounded delivery. A separate
observable-activity capability and prepared activity profile describe semantic
fidelity.

Terminal outcome, provider stop truth, callback settlement, event-stream
completion, and joined cleanup remain separate under Contracts 009 and 012.

## Activity Identity

Each portable activity has:

- one non-empty operation-local activity id
- one runtime run or turn owner
- one composite activity key containing that owner and activity id
- the event sequence of each observation
- one activity kind
- an optional bounded provider-intended display label
- optional opaque provider item reference
- optional callback or provider-request correlation

The same native item maps to the same activity id for its whole observed
lifecycle. Provider item references are opaque, bounded, redacted in default
formatting, and never accepted as cross-route authority.

Activity ids and provider item references are not globally unique. A provider
may reuse either across threads, sessions, turns, retries, or restarts. An
adapter-minted activity id may also repeat in another operation. The portable
durable identity is the complete `ActivityKey` pair of operation owner and
activity id. Consumers must not upsert activity or assistant projections by
`ActivityId` or `ProviderActivityRef` alone.

Contract 009 requires consumer-supplied runtime run and turn ids to remain
unique across the consumer's active and retained projection domain. Consumer
thread and transcript-message identities remain separate and downstream. An
activity key never becomes a provider attachment reference, consumer thread
id, or transcript-message id.

An ordinary activity envelope may be owned by the root provider thread or by
an exact child thread established earlier in the same operation through
qualified topology evidence. A qualified provider may also emit child-local
turn start and completion envelopes through the same methods used for the root
turn. Those lifecycle envelopes are observable child activity only. They bind
subsequent child activity to an exact child-local turn id without setting or
replacing the root provider turn id.

Child ownership and lifecycle change activity attribution only. They do not
satisfy root terminal, callback, provider-request, provider-session, or direct
child-control ownership checks. A child completion or failure cannot complete
or fail the root operation. Unknown, stale, cross-operation, and
post-operation thread ids fail closed.

An adapter may mint a runtime activity id when the provider supplies no stable
item id. Minting identity does not invent provider lifecycle or continuity.

The display label is not activity identity and may refine during one native
item's lifecycle. When a later update omits it, an adapter that observed an
earlier label carries the latest non-empty value forward. Labels are bounded,
redacted by default, and permitted only within provider-display or
adapter-summary disclosure. They are never reconstructed from activity
content. Consumers may replace them with product presentation, but do not
split payload content to recover a provider label.

## Activity Kinds

The portable vocabulary covers:

- assistant message
- reasoning summary
- plan
- command execution
- file change
- provider-owned tool call
- consumer-owned tool call
- external search
- image view
- subagent or collaborative-agent action
- review transition
- context compaction
- task
- hook
- warning or error activity
- host-owned process watcher
- bounded namespaced unknown activity

Provider-specific categories remain visible through exact typed detail or a
bounded namespace. They are not forced into an unrelated common kind.

Catalogue, discovery, access, rate, quota, usage, billed
cost, and general provider observations remain their existing typed evidence.
They do not become agent activity merely to fill a timeline.

Contract 059 adds host-owned watcher activity on the same ordered turn stream.
Its activity identity is presentation and correlation only. Start, wait, stop,
and join authority remain on the watcher control surface and require the
owning turn plus watcher id.

## Lifecycle Fidelity

Activity observations may be:

- started
- updated
- completed

Each route profile declares one exact fidelity per supported activity kind:

- complete lifecycle
- update and completion
- completion only
- unavailable

The adapter emits only phases supplied or safely derived from the selected
documented interface. A completion-only source emits no synthetic start. A
single terminal item emits no invented intermediate updates.

Within one activity:

- sequences increase
- status cannot regress
- completion occurs at most once
- later deltas after completion fail closed
- foreign, contradictory, malformed, or uncorrelatable identity fails closed

The runtime retains completed activity IDs for the operation, with at most
1,024 activities in flight and 16,384 distinct activity IDs in total. A new
ID beyond either applicable limit fails closed; completing an activity frees
an in-flight slot but never permits its ID to be reused.

Provider-authoritative replacement snapshots may replace earlier state only
when the exact interface documents that behavior. Deltas and replacement
snapshots remain distinct.

## Task-List Snapshots

A plan or task activity may carry one typed task-list replacement snapshot in
addition to readable activity content. This is the portable sidebar surface;
it is not plan-mode state and does not grant Swallowtail task execution or
persistence authority.

Each snapshot contains an ordered bounded collection of:

- non-empty task content
- pending, in-progress, or completed status
- optional high, medium, or low provider priority

The owning activity key is the list identity. Individual items have no
portable identity because current qualified interfaces do not consistently
supply one.
Consumers replace the whole displayed list on every snapshot and may use
position and content only as presentation hints, not durable identity.

An empty snapshot authoritatively clears the list. Omission means no task-list
observation; it does not clear prior state. Snapshots may originate from plan
updates, todo tools, or another exact structured task source, but only
`Plan` and `Task` activity may carry them. Free-form plan text, tool display
content, and labels are never parsed to manufacture a list.

Task content is bounded operation data and redacted by default. Status and
priority are portable metadata. A prepared kind profile explicitly declares
task-list snapshot support; ordinary plan or task activity alone does not
imply it.

## Content Streams

Portable activity content distinguishes:

- intermediate assistant text
- final-answer text
- readable reasoning-summary text
- plan text
- command output
- file-change output or diff
- provider tool display content
- normalized activity summary

Every delta names its owning activity and content stream. Independent
assistant messages retain separate identities and phases. Final operation
output remains explicit even when it is also the completed final assistant
message.

When a qualified older interface supplies an assistant item without classifying
it as commentary or final answer, the adapter retains a provider-unspecified
assistant phase with identity-only disclosure. It does not guess a content
stream or finality.

Content is bounded operation data, not a safe diagnostic. Default `Debug`,
`Display`, diagnostics, preparation evidence, and provider observations redact
it. Consumers must treat it as potentially sensitive task data. An adapter
truncates qualified display content at its declared activity-content bound on a
valid text boundary. Oversized display content does not make an otherwise
well-formed provider update malformed. Transport frame bounds remain separate
from activity-content bounds.

## Tool And Request Correlation

Consumer callbacks retain their existing
bounded opaque exchanges.

Observable activity may carry:

- the matching callback or provider-request id
- documented tool identity and status
- bounded provider-intended display arguments or result content
- bounded command output, exit status, and duration when supplied
- an adapter-normalized safe summary

It must not duplicate raw callback bodies, credential material, authorization
headers, endpoint secrets, or an uninterpreted provider envelope.

A provider-request correlation retains the portable request reference's
qualified scalar representation. A text id and signed-integer id with equal
visible content do not identify the same request. Activity projection uses the
same representation-aware reference as callback admission and resolution; it
does not maintain a weaker display-only identity.

Standardized field names do not make uninterpreted content safe. ACP
`rawInput`, `rawOutput`, and untyped `_meta` remain excluded unless the exact
adapter qualifies and maps a bounded typed subset. ACP tool content
collections are replacement snapshots, not append-only deltas.

Harness-owned tools may be observed without becoming consumer-executed tools.
Consumer-executed tools may be correlated without granting the harness
execution authority. Approval, question, tool invocation, tool result, and
provider completion remain separate states.

## Reasoning Disclosure

The portable surface exposes only provider-intended readable reasoning
summaries or thought updates.

It does not expose:

- hidden chain-of-thought
- raw reasoning blocks not intended for client display
- provider-private continuation state
- model scratchpads
- undocumented internal traces

The portable kind is `ReasoningSummary`, never a claim of complete reasoning.
A provider-visible thought chunk may map to this kind only when the qualified
interface defines it as client-display content.

ACP `agent_thought_chunk` is a client-facing display channel, but the shared
protocol decoder does not decide its portable activity kind. An exact adapter
must distinguish readable model thought from provider use of the same channel
for warnings or other display text.

ACP plans are authoritative full replacements. ACP mode, command,
configuration, session-info, and usage updates retain their existing typed
metadata or evidence roles and do not become agent activity.

## Disclosure Strength

Each activity kind in a prepared route profile declares one maximum disclosure
strength:

- provider display content
- adapter-normalized summary
- identity and lifecycle only
- unavailable

The profile is a maximum, not a promise that every activity contains content.
The same applies to optional labels. No route upgrades itself from summary to
provider content because a newer unverified event happens to contain more
fields.

Raw provider envelopes remain adapter-private. Provider extensions may be
used internally for round-trip behavior but are not a stable transcript or
diagnostic surface.

## Prepared Route Profile

Every prepared structured run or ordinary interactive turn with runtime
streaming events exposes an immutable activity profile derived from:

- exact adapter and driver
- operation shape
- selected transport
- observed interface version and compatibility segment
- selected interface options that change emitted activity, including explicit
  partial-message or preview-event flags
- activity kinds
- lifecycle fidelity
- content stream kinds
- disclosure strength
- correlation support
- typed task-list replacement support by activity kind
- exact child-work observation and provider collaboration-action fidelity
- unknown-event posture

Preparation requires no consumer enumeration of native provider event names.
The profile is evidence, not a request to make unsupported events appear.
An opt-in partial or preview stream is a different prepared behavior profile.
A route that does not select the required option cannot claim its lifecycle or
disclosure merely because the installed interface can emit it.

A consumer may require exact activity constraints before effects. Missing
constraints fail at preflight. A consumer may also accept a thinner profile
and render only the events actually supplied.

### Prepared Claude SDK incremental text

`ClaudeAgentSdkSessionPreparation::with_incremental_text()` selects
`includePartialMessages: true` only on SDK `0.3.337` with native `2.1.337`.
Preparation binds an immutable session profile and the exact
`claude-agent.sdk.incremental-text-v1` sidecar extension in the plan. An
unsupported pair fails preparation. Open refuses a profile and plan that
disagree or a sidecar that omits or changes the required extension identity
before the first prompt. The default omits the extension and delivers text
with complete assistant messages. The base wire and provider version claims
retain their released meanings.

The sidecar projects only top-level assistant text on the active turn,
using the existing `OutputDelta` channel. The SDK does not classify these
fragments as commentary or final answer. The portable assistant activity
keeps its existing provider-unspecified identity and disclosure.
Tool identity and result still come from complete assistant and user
messages. Permission, usage and terminal retain their own existing sources.
Reasoning, input fragments and result content stay inside the adapter.

Correlate stream fragments by the SDK session, message ID and block index.
While a message stream is open, a delta or stop must name a started
block and a new assistant snapshot must match the open message ID. Only
a started, open text block may contribute a fragment. A completed
snapshot emits the unseen suffix of an exact visible prefix, or emits the
whole text once when no partial text was observed. Divergence, ambiguous
correlation and malformed active-stream records fail closed. Unknown
active semantic events fail closed with a fixed code. Discard foreign
sessions, child streams, replay records, repeated envelope IDs, and text
arriving after block/message closure or cancellation. When the terminal
projection sets `isError` to `false`, the projector requires a matching
snapshot for every stream that emitted text unless the turn was cancelled.
Tool and terminal records retain their existing authority and are settled
once.

The projector retains at most 128 assistant messages, 64 blocks per
message, 4,096 admitted records and 64 KiB of visible UTF-8 per turn.
Each output record is bounded by the same text budget. The projector
holds the final non-whitespace scalar until a later fragment or snapshot
so whitespace deltas can join adjacent text. The same result check
refuses unmatched whitespace. Truncation keeps a valid prefix. Bounded
session-level replay guards retain only opaque identities. Turn boundaries
clear all content correlation. The qualified session iterator's result
boundary orders the previous turn's SDK messages before any later turn's
stream start.

### Prepared Claude SDK registered-tool ownership

A `claude-agent.sdk` session opened with a registered-tool selection reports
calls to exactly those tools as consumer-owned. Every other tool stays
provider-owned, and a session without a selection reports no consumer-owned
tool activity. The kind states who owns the tool, not that a call was allowed,
ran or had an effect. Label, disclosure, identity and lifecycle fidelity do not
change. The name rule, settlement and evidence limits are in
[Contract 063](063-registered-tool-operation-bridge.md#registered-tool-activity-ownership--2026-12-27).

### Prepared Claude SDK activity profile

`ClaudeAgentSdkPreparedSession::evidence()` carries an available
`ObservableActivityProfile` for ordinary turns on fresh and resumed
`claude-agent.sdk` sessions. Its basis is the prepared interactive-session
driver over `swallowtail-claude-agent-sdk-jsonl-v1`, including the exact
maintained SDK/native pair, Node claim, wire, sidecar source revision, and any
selected extension axes. Open keeps its existing identity checks. A newer
Node admitted as `UnverifiedNewer` adds no qualified behavior. Listing and
session control supply no ordinary-turn activity claims.

| Activity | Lifecycle | Maximum disclosure and correlation |
| --- | --- | --- |
| `AssistantMessage` | Starts on the first `OutputDelta`, updates on later deltas and completes at the projected turn terminal | One provider-unspecified, identity-only activity per turn with visible text. No SDK message reference or semantic activity content stream. |
| `ProviderOwnedTool` | Starts on observed tool use and completes on its result or the projected turn terminal | Optional bounded provider tool name and opaque provider call id. No input, result content, or callback or provider-request correlation. |
| `ConsumerOwnedTool` | Same lifecycle as provider-owned tool observations | Same disclosure and correlation. Available with a registered selection bound to the mediated-stdio carrier over private loopback HTTP. |

These are `CompleteLifecycle` profiles. An update occurs only when supplied
by the projection. Connection failure or host deadline can leave a started
activity open without a known outcome. A registered-only selection still
classifies any observed unmatched name as provider-owned. A resumed turn
uses the selection bound to that open under Contract 063's existing checks.
The activity profile grants no permission or dispatch authority.

Ordinary complete-message delivery and opt-in incremental delivery expose
the same activity kinds and disclosure. The incremental profile includes the
qualified extension in its basis. Text remains on `OutputDelta` in either
case. Reasoning summaries, plans, task-list snapshots, command and file
detail, child work, and other kinds are unavailable. The unknown-event
posture is `FailClosed` for unmapped semantic records at the selected
projection boundaries. Known ignored records and metadata carry no activity.

Callers may set `with_observable_activity_constraints` to require a subset of
this profile. Preparation rejects unmet constraints before host or provider
effects. Omission accepts the derived profile. Constraints check evidence and
leave the prepared session's selected behavior and attachment identity intact.

### Prepared Claude SDK turn interruption

On a prepared `claude-agent.sdk` route, `open_route_session` and
`start_route_turn` expose a read-only interruption observation keyed by the
exact runtime turn id. The caller can retain it through turn and session
close. Its bounded state advances from `NotRequested` to `Requested` when
the explicit turn cancellation control claims the live query. Turn close,
session cancellation, session close, host deadline, stale handles and provider
events leave this observation alone. Each turn starts with its own state.

A successful correlated sidecar interrupt response with `interrupted: true`
advances the observation to `Acknowledged`. An advertised native receipt
is a separate bit on that acknowledgement. A response can arrive after
the turn terminal. A lost, dropped, rejected or unverified acknowledgement
leaves `Requested` as the last proven fact. The shared cancellation
control's return value describes the local request and carries no such
acknowledgement evidence.

An explicit turn Stop closes SDK admission and denies callbacks whose
decision it wins. A response that already claimed its callback can still
take effect. The registered carrier has session scope and can still have
calls in flight. The interruption observation carries no call data and does
not change the provider terminal, usage, diagnostics or tool activity.
In particular, the frozen `error_during_execution` / `aborted_tools`
result remains `ProviderFailed` with or without a Stop. A connection
failure alone cannot confirm that a turn Stop took effect.

Dispatch and writes are consumer evidence. Correlate the Stop with the
consumer's own operation records and identify dispatches by their bridge
binding and call id. The provider tool-use id and SDK callback id do not
identify a courier call, and the registered session lease id does not
identify the prompting turn. The adapter does not assign calls to the
active turn by name, timing or argument matching. Activity completion and
turn terminal status carry no claim about an external effect. A consumer
that cannot establish an exact correlation or confirm the effect must
reconcile the unknown outcome before retrying a mutation.

## Unknown And Newer Events

Unknown semantic provider activity must not silently become a coalescible
snapshot or empty generic progress event.

When identity and semantic classification are safe, the adapter emits one
bounded namespaced unknown activity with no raw payload. When safe identity,
ordering, or bounds cannot be established, the operation fails closed.

Contract 029 applies:

- guaranteed profiles bind qualified version milestones
- maintained ranges may contain several activity-schema segments
- unverified-newer execution remains allowed only where already authorized
- unverified-newer admission does not widen the guaranteed activity profile
- new fields may be ignored only when the exact decoder permits additive
  fields without semantic loss

## Direct Inference

Direct inference may expose assistant, reasoning-summary, consumer-tool, and
provider-tool activity when the selected API supplies them. It must not invent
commands, files, subagents, plans, or harness work.

Attached local runtimes follow the same rule. Local compute does not create a
harness activity claim.

Catalogue operations expose no agent-activity profile.

## Consumer Ownership

Consumers own:

- durable message and activity persistence
- local thread and transcript-message identity
- transcript reconstruction
- grouping and collapsed presentation
- work-log labels and summaries
- disclosure UI and user preferences
- authorization and review policy
- retention, archive, and deletion of consumer records
- product analytics and telemetry

Swallowtail owns portable event identity, ordering, bounds, redacted
formatting, route fidelity, and adapter projection. It does not store a
consumer chat transcript.

## Conformance

Deterministic fixtures prove:

- monotonic event and per-activity lifecycle ordering
- stable activity identity and exact owner
- equal activity and provider references remain distinct under different
  operation owners
- root or previously admitted operation-local child envelope ownership
- exact child-local turn lifecycle without root turn or terminal mutation
- no synthetic lifecycle phases
- separate intermediate and final assistant content
- reasoning-summary disclosure without hidden reasoning
- tool, callback, request, and result correlation
- command, file, plan, task, hook, and subagent detail where claimed
- typed task-list replacement, clearing, bounds, status, and priority
- exact route activity profile and preflight requirements
- option-dependent partial and preview fidelity
- completion-only and unavailable fidelity
- unknown semantic event preservation or safe failure
- unverified-newer admission without profile widening
- bounded content and redacted formatting
- no raw provider payload in diagnostics or public evidence
- unchanged terminal, cancellation, deadline, and joined-cleanup truth

No live authentication, paid inference, installed harness, attached runtime,
or provider effect runs in default conformance.

Contract 045 defines the child-work graph, attribution, and operator-control
boundary carried by subagent or collaboration activity.
