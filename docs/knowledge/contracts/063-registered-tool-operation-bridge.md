# 063 Registered Tool Operation Bridge

Status: active; MCP-registration-server role withdrawn from production
2026-09-22 (Longhorn Contract 022 `agent-control` is the production MCP);
host-mediated route-native tool mediation remains production-capable;
consumer-supplied streamable-HTTP placement admitted 2026-09-24;
opt-in same-host Claude registered resume implemented on prepared
`claude-agent.sdk` (2026-12-23, provider-free proof; default refusal preserved);
implementation pending cards 114-117
Owner: Tom
Created: 2026-09-07

This is implementation authority, not a claim of realized runtime support.
Promoted from independently reviewed Spec014 and the bilateral ownership
decision at Desktop `30a338f2`, Longhorn `edc21078`, Swallowtail `6fa6266b`.

## Production MCP Boundary — 2026-09-22

Operator direction withdraws this contract's production MCP role. The
production MCP is Longhorn's Contract 022 `agent-control` server, enabled by a
consumer at compile time and bounded by that consumer's registered typed
command catalogue; it binds loopback with a per-instance bearer and speaks
stateless streamable HTTP. There is no second production MCP, and nothing here
permits a competing listener alongside it.

Swallowtail's production role in this boundary narrows to two things. For a
route that can act as an MCP client, it is harness-side MCP client
configuration: emitting the consumer's server entry into that route's own MCP
configuration, and owning that harness process and its lifecycle. For a route
whose provider protocol carries host-mediated tool calls natively, it is that
route's own mediation: `codex.app-server`'s host-mediated `dynamicTools` is the
qualified example and stands up no MCP server at all.

What is withdrawn is the MCP-registration-server role. No Swallowtail-owned
listener, registry, lease, correlation kernel or admission issuer may act as a
production MCP alongside the Contract 022 server. The affected surfaces are the
Contract 060 watcher bridge and the routed MCP courier placements for
`claude-agent.sdk` and `grok-build.acp`; they are retained as the record of the
typed boundary they defined and remain available for development and
non-production profiles. **Route-native mediated tool paths that expose no MCP
server are unaffected and remain production-capable**, which is why Codex's
host-mediated `dynamicTools` path keeps its qualified standing.

The Longhorn counterpart allocated by the original bilateral decision —
Contract 023 and Spec 002 — is withdrawn for the production MCP role by
Longhorn [`7ea44d23`](https://github.com/inflatable-cookie/longhorn/commit/7ea44d23)
(operator direction 2026-09-22, shipping in Longhorn
`0.2.0`), which retains that contract as its typed dispatch/validation record.
Longhorn has no authority over this document; the withdrawal is recorded here
so this boundary stays Swallowtail-local and truthful.

**`claude-agent.sdk` production path (Tom, 2026-09-29).** Consumer tools reach
`claude-agent.sdk` in production through Longhorn's stdio carrier, declared by
the consumer as an ordinary stdio MCP server on `ClaudeAgentSdkMcpBinding`
(the existing consumer-declared stdio placement). The route does not emit a
consumer-supplied HTTP entry: Research 366 shows the pinned Agent SDK accepts
one, but passes the whole MCP configuration, headers included, on the native
child's command line, which would expose the server's bearer to local process
listing. Swallowtail's mediated-stdio courier on this route stays
non-production.

## Consumer-Supplied HTTP MCP Placement — 2026-09-24

Operator ruling, delegated to the Chatterbox's recommendation and accepted by
Tom on 2026-09-24: a **consumer-supplied streamable-HTTP MCP entry** is an
admitted placement shape beside the three stdio-shaped placements. It is the
shape the Production MCP Boundary already describes emitting — the consumer's
server entry written into a harness's own MCP client configuration — so it
adds no Swallowtail listener, registry, lease, correlation kernel or admission
issuer.

**Shape.** One entry carries a server name, an absolute URL, and an ordered
header list. The consumer owns every value; for the Contract 022
`agent-control` server that is a loopback URL and a per-instance bearer header.
Swallowtail validates structure only (non-empty name, absolute `http`/`https`
URL, well-formed header names) and passes the values to the route's native MCP
configuration verbatim. It never rewrites, proxies, probes, or retries the URL.

**Redaction.** URL and header values are consumer secrets. They never appear
in failures, diagnostics, receipts, activity, logs, matrices, or prepared-plan
fingerprints; a digest or presence flag is the most a projection may carry.

**Per-route admission.** The shape is admitted as a contract shape, not as a
capability of every route. A route may emit it only when frozen evidence shows
its provider accepts a URL-plus-header entry on the selected surface, and it
publishes the placement through Contract 061 like any other. A route whose
provider has no such seam keeps its current placement; Longhorn's stdio carrier
remains the path for stdio-only harnesses. Emitting the entry is not proof the
provider honours it: the feature cell stays gated until a live gate shows one
declared remote entry connected and one tool call completed.

**First route.** `opencode.acp`: Research 337 froze ACP `session/new`
accepting `mcpServers` entries of type `http` and `sse` with forwarded headers
and advertising `mcpCapabilities: { http: true, sse: true }`. The route emits
the `http` form; `sse` stays modelled but unemitted until a consumer needs it.
Wiring is g06.019; live honouring is a separate gate.

## Ownership

| Owner | Owns | Does not own | Governing evidence |
| --- | --- | --- | --- |
| Swallowtail | sole namespaced registration snapshot; host-mediated route-native tool mediation for protocols that carry tool calls natively; non-production MCP bridge listener/transport, lease, correlation for the retained profiles; generation, lifecycle, prepared-plan binding, route adapters, safe diagnostics, and conformance | domain tool names or schemas, business/effect policy, durable product identity, admission issuance, packaged host startup | [Contract 060](060-operation-scoped-watcher-http-bridge.md), amended by this promotion |
| Longhorn | transport-neutral typed host dispatch/validation library and generic safe result/error envelopes, and the production MCP server (Contract 022 `agent-control`) | registry authority, listener, lease, correlation kernel, admission identity, domain names/schemas/policy, standalone daemon in slice 1 | [PR 22](https://github.com/inflatable-cookie/longhorn/pull/22). Its aligned Contract 023 and Spec 002 passed at `6ce4aa1b` and are **withdrawn for the production MCP role** by Longhorn `7ea44d23` (operator direction 2026-09-22, shipping in Longhorn `0.2.0`), with 023 retained only as its typed dispatch/validation record |
| Desktop | domain tool names and input/output schemas; effects/business/tool policy; bounded app-context disclosure; durable task/session/attempt admission issuance; final Allow/Deny policy; packaging, distribution, startup, queue/UX, and receipts | provider wire, registration snapshot ownership, bridge transport/listener/lease/correlation lifetime | [`Spec 010` at `30a338f2`](https://github.com/acowtancy/bovine-accelerator-desktop/blob/30a338f2/docs/specs/010-contextual-chat-and-task-queue.md) |

Other consumers may reuse the Swallowtail boundary. They do not inherit
Desktop or Longhorn semantics.

### Architecture Boundary

`docs/knowledge/architecture/system-architecture.md` must record one operation-bridge
kernel with closed profiles, not independent watcher and registered-server
stacks. `docs/knowledge/architecture/repository-authority-map.md` must keep bridge
lifecycle in Swallowtail, watcher semantics in the existing watcher service,
Longhorn generic dispatch outside the bridge, and Desktop domain semantics,
schema, admission, disclosure, packaging, selection, and policy outside all
producer services. The architecture promotion must point to
Contract 060 for the realized watcher profile and to the new registered-server
contract for the additional profile. Neither spec text nor a new service name
may silently replace that dependency direction.

## Contracted Architecture

```text
Desktop task/context/skill selection
  -> Desktop-issued admission plus domain tool/schema declarations
  -> Swallowtail immutable registration snapshot and capability selection
  -> adapter prepared plan
  -> Swallowtail operation bridge lease inside the Desktop host
  -> route-specific native tool callback or private MCP attachment
  -> linked Longhorn typed validation/dispatch
  -> exact Desktop tool implementation and policy
  -> typed result or safe failure through the same operation binding
  -> provider turn terminal
  -> callback/server/transport/process/resource teardown and consumer receipt
```

### Registry And Schema Discovery

Add one provider-neutral registered-capability family. It composes with the
existing configured-instance and prepared-operation surfaces; it is not an
adapter registry or global service locator.

The immutable registration snapshot must contain:

- stable server identity and revision;
- stable namespaced tool identity supplied by Desktop: producer namespace plus
  local tool name;
- schema namespace, media type, dialect, revision, bounded bytes, and digest;
- native client-tool, MCP, app-tool, or provider-owned execution kind;
- supported transports and exact protocol/version ranges;
- required host services and execution-host identity;
- credential-reference requirements without credential material;
- process/environment recipe references without raw executable paths or env;
- positive call, byte, concurrency, deadline, and result bounds;
- Desktop-declared effect/retry posture plus Swallowtail-enforced no-replay,
  reconnect, and teardown posture; and
- source identity and freshness suitable for Contract 061 projection.

Within one registration snapshot, one namespaced tool identity binds exactly
one execution kind. The same namespaced identity cannot appear as native,
MCP, app, or provider-owned through another registration or alias. A producer
that intentionally exposes equivalent business behavior through two kinds
must assign distinct namespaced identities and declare their relationship.
Kind uniqueness is validated before prepare because it selects permission,
dispatch, event, result, and receipt paths.

Discovery returns descriptions only. Selection binds one exact registration
revision and schema digest into a prepared plan. Registration cannot choose a
provider, model, route, tool, credential, or server for the consumer.
Desktop owns the domain name and schema content; Swallowtail alone owns the
immutable snapshot that carries their bounded revision/digest to a prepared
operation. Longhorn consumes that snapshot for generic validation and dispatch
and cannot mint, mutate, or shadow it with a callable catalogue.

### Contract 060 Bridge Kernel And Server Lease

Contract 060 is live prior art, not a pattern to copy. The implementation must factor its existing operation-scoped lease, private bearer, execution-host
binding, ready-before-provider ordering, correlation, admission freeze, and
joined listener/task/resource teardown into one reusable private-operation
bridge kernel. `WatcherBridge` remains the source-compatible closed watcher
profile over that kernel. Its reserved methods, watcher authority, completion
barrier, safe records, omission behavior, and released `claude-code` behavior
do not widen.

Extend `HostServices` with one registered tool bridge profile backed by that
same kernel, not a sibling lease manager or loopback runtime. Desktop mounts a
linked Longhorn dispatch/validation implementation behind the typed host seam.
Reuse existing `WatcherBridge`, `CredentialService`,
`WorkingResourceService`, `SchemaService`, `TimeService`, and scoped-task
ownership. The registered-tool profile has a separate protocol namespace,
Swallowtail registration authority, Longhorn generic dispatch, and safe result
vocabulary. It cannot call Contract 059 watcher methods unless selected through
the existing watcher profile. Slice 1 starts no Longhorn process or daemon.
Do not encode credentials, executable paths, complete environment, or server
endpoints in public requests.

Opening a server lease binds:

- execution host;
- configured instance and prepared plan;
- Desktop process incarnation and opaque admitted task/session/attempt;
- admitted workspace generation, task generation, and revocation state;
- the one-to-one Swallowtail operation/turn attempt and lease generation;
- exact registration revision and selected tools;
- transport generation and negotiated protocol version; and
- opening deadline, optional lease deadline, cancellation, and maximum
  concurrency.

The authenticated Desktop host binding supplies identity; model arguments,
provider session IDs, tool arguments, and PID never do. PID is diagnostic only.
The Desktop process incarnation plus Swallowtail lease generation is instance
authority. Before host work, Swallowtail validates that incarnation, workspace
and task generations, revocation state, admitted task/session/attempt binding,
and lease generation. The lease reaches ready before provider dispatch. Close
freezes admission, abandons or completes issued calls, joins callbacks and transport readers,
releases the linked dispatch binding and resources, then releases credential
leases. Desktop owns application startup/shutdown; Swallowtail owns bridge
lifetime inside that host. Drop is defensive cleanup, never success evidence.
Production and development control profiles remain distinct, but their roles are
inverted from the original decision. Longhorn's Contract 022 `agent-control`
server is the production MCP; this bridge is retained for development and
non-production profiles and is not a production tool surface.

The opening deadline bounds acquisition and readiness only. A session-scoped
lease remains live until its owning session closes it. An optional explicit
lease deadline bounds calls independently. Existing operation-scoped callers
bind their operation deadline as both the opening and lease deadline, keeping
their prior call bound.

### Transport And Reconnect

The slice-1 transport is Contract 060's existing private loopback HTTP carrier
extended with the minimum registered-tool MCP
profile and, only if required by frozen protocol evidence, bounded SSE. The
loopback listener, bearer, ready barrier, generation checks, admission freeze,
and joined tasks remain one implementation. SSE must not create another
listener or lifecycle. Unix sockets, WebSocket, remote public HTTP, and
attached ambient servers remain out until separately qualified.
Remote hosts and standalone server distribution are later profiles; the
linked Longhorn slice cannot infer them. Stdio is not a carrier: it is an
attachment shape over this same loopback carrier, admitted only as the
Mediated Stdio Proxy Attachment below.

Initialization negotiates one exact protocol version and server identity.
Unsupported or substituted values fail before provider work. Reconnect may
replace transport only while retaining the same registration, host, task,
session, turn/attempt, and server generation. It never replays a mutating call.
The consumer must explicitly retry a call whose execution outcome is unknown.
Every retry that may dispatch provider work uses a fresh Desktop attempt and a
fresh Swallowtail operation binding. Mutating or indeterminate calls never
replay.
Recovery never revives an old lease. Every Desktop startup creates a fresh,
non-reused process incarnation, and private lease authority cannot survive a
restart.

Every call has a caller identity, server/tool identity, call id, task, session,
turn, attempt, deadline, cancellation state, and transport generation. Late,
foreign, duplicate, stale-generation, post-terminal, and post-close results
fail without reaching the provider.

### Progress And Partial Notifications

Progress is non-terminal and never satisfies the exactly-once result rule.
Each notification is positively bounded and correlated to the same server,
namespaced tool identity and kind, call id, task, session, turn, attempt, and
transport generation as its call. A per-call monotonic sequence admits
notifications in order. Duplicate, regressive, foreign, stale-generation,
post-cancel, post-terminal, and post-close notifications fail before consumer
or provider delivery. Cancellation freezes new progress admission before the
terminal cancellation result; reconnect does not replay missed progress.

The first common tranche permits bounded replacement snapshots or deltas only
when the selected route can preserve their declared semantics. Codex
app-server already projects `item/mcpToolCall/progress` as provider-owned tool
display progress; that released observation remains provider activity, not
evidence of consumer MCP registration or result authority. Claude Code's
watcher bridge exposes only its closed watcher protocol and completion state.
Claude SDK and Claude ACP gain no common tool-progress claim until an exact
route mapping and evidence gate passes. Grok's accepted live gate proved the
opposite disposition: the route delivers no consumer tool progress at all, and
the qualified projection records exactly that (`NoProgress`), never a partial
or implied progress channel. Unsupported progress may be
dropped only before prepare by selecting a no-progress profile, never silently
after an operation begins.

### Results, Errors, Concurrency, And Teardown

One result is accepted exactly once. Result media, bytes, schema, and status
are bounded before provider translation. Safe failures distinguish:

- unsupported registration, tool, schema, transport, or version;
- host-service, credential-reference, process, environment, or readiness
  failure;
- consumer Deny, provider rejection, cancellation, timeout, and abandonment;
- server execution failure, invalid result, transport loss, unknown execution
  outcome, and teardown failure; and
- stale, duplicate, foreign, or post-terminal correlation.

The prepared plan fixes maximum concurrent calls. The first tranche permits
one active provider turn and one outstanding call per server lease. A later
bound may widen concurrency after deterministic race proof. No unbounded
queue, detached callback, automatic mutating retry, or silent result drop is
allowed.

### Tool Kinds And Permission Paths

Tool kind survives registration, events, callbacks, results, and receipts:

| Kind | Executor | Swallowtail role |
| --- | --- | --- |
| native client tool | linked Longhorn dispatcher to Desktop implementation | declare through provider wire; correlate call/result |
| MCP tool | linked Longhorn dispatcher to Desktop implementation | own private bridge lease and route attachment or mediate the call |
| app tool | Desktop/consumer service | transport through exact callback; no MCP identity inferred |
| provider-owned tool | provider/harness | observe only unless an exact permission request is exposed |

`Allow` means one exact call may proceed. `Deny` returns one exact route-supported
denial. Neither creates a persistent policy. When a provider cannot represent
the consumer's Deny, the adapter cancels or fails the turn under its qualified
route contract; it never simulates approval or reports a denial the provider
did not receive.

### Provider-Direct MCP Versus Host-Mediated Dispatch

| Route | First placement | Reason and gate |
| --- | --- | --- |
| `claude-code` | existing provider-direct private watcher MCP through Contract 060 | released `--mcp-config`/`--strict-mcp-config` carries only `swallowtail-watchers`; reuse proves the common bridge kernel while its closed protocol, operation scope, and omission behavior remain unchanged; it is not generic tool registration |
| `claude-agent.sdk` | route-local mediated-stdio MCP carrier through the Contract 063 kernel | the accepted live gate ran the Swallowtail-owned courier against source-linked Swallowtail `24f88fb8` (Research 301): one exact Allow dispatched once with unchanged `{}` and correlated its `{"ok":true}` result, Deny and the cancellation and stale/foreign controls dispatched zero times, and cleanup joined with no survivors; the qualification is scoped to the exact tuple — SDK `0.3.259`, native `2.1.259` Darwin arm64, Node `22.23.2`, sidecar tag `0.4.4`, private-loopback mediated-stdio, MCP `2025-11-25` — and omission still sends `mcpServers: []`; SSE/HTTP/in-process/managed MCP stay withheld |
| `claude-agent.acp` | consumer-supplied streamable-HTTP entry in ACP `session/new` `mcpServers` under the route-owned name | admitted 2026-09-24 by the Consumer-Supplied HTTP MCP Placement ruling; production wiring is g06.033; live honouring accepted on exact `0.79.0`, `0.81.2`, guarded `0.106.0`, and guarded `0.113.0` (Research 361, 364, 492, 494: connected, listed the tool, completed one call, turn `Completed`, `Clean` cleanup); omission still sends `mcpServers: []`; `sse` stays modelled and unemitted |
| `codex.app-server` | host-mediated dynamic native tools | this is already the qualified execution seam; observed MCP activity is not registration or result authority; provider-direct MCP needs a separate app-server surface and corpus |
| `grok-build.acp` | route-local ACP client-MCP courier through the Contract 063 mediated-stdio kernel, scoped to exact maintained `1.0.4..=1.0.5` | the accepted live gate ran exact Grok Build `1.0.4` and `1.0.5` each admitting the Swallowtail-owned courier, listing its tools, and completing one registered call (Research 295); the qualification is version-scoped — other executable versions project unqualified rows and a registered open refuses with `version_not_admitted` before any host, lease, or provider work — the consumer Deny stays unrepresented, progress stays undelivered, selected skills stay `NotCarried` for want of any ACP skill input, and omission still sends `mcpServers: []` |
| `opencode.acp` | consumer-supplied streamable-HTTP entry in ACP `session/new` `mcpServers`, or one route-owned stdio entry | admitted 2026-09-24 by the Consumer-Supplied HTTP MCP Placement ruling on Research 337 frozen evidence; production wiring is g06.019; live honouring accepted on exact `1.18.18` (Research 349: connected, listed the tool, completed one call, turn `Completed`, `Clean` cleanup); other points stay unqualified for honouring; `--pure` bounds host plugin loading |

The common API must not promise that every route accepts MCP. A route publishes
the exact attachment or mediation kind through Contract 061.

### Context, Instructions, Skills, And References

Keep four inputs distinct:

1. session developer instructions, fixed at open or validated resume;
2. per-turn user text in `TurnRequest`;
3. an immutable selected-skill bundle derived from Contract 062 inventory; and
4. bounded required references resolved by opaque host references.

Desktop chooses the skill and references and defines any tool whose business
semantics consume them. Swallowtail validates identity, bounds,
digest, lifecycle, and transport; it does not discover repositories, decide
relevance, generate product prompts, or claim the provider followed the skill.

A skill bundle contains stable skill identity/revision, content digest,
declared required-reference descriptors, provenance, and bounded resolved
content or opaque references. Missing, changed, oversized, inaccessible, or
foreign references fail before provider work. Raw client paths and unrelated
repository content never cross the public boundary.

Desktop app context is deny-by-default and limited to the admitted workspace:
stable entity IDs, relevant hierarchy, selected reader/passage and filters,
source revision, and separately labelled live-viewing versus immutable task
scope. It excludes unrelated workspaces, other-thread transcripts/drafts,
hidden settings, credentials, endpoint/environment material, and arbitrary
filesystem inventory. Model-visible paths are workspace-relative. Every field,
record, page, and aggregate payload has a positive Desktop-declared bound that
Swallowtail enforces; concrete numeric limits are producer-settleable protocol
evidence, not a generic operator gate.
Content is untrusted data. Its text, metadata, links, and embedded instructions
cannot broaden registered tool authority, admission, or app-context disclosure.

### Scheduling And Continuation

Ordinary Desktop queueing remains consumer policy: submit the next bounded
`TurnRequest` only after the current turn reaches terminal and closes. Stored
pending text is not provider queue state.

Mid-turn steering, provider queueing, and follow-up scheduling require:

- an exact route capability and version segment;
- prepared-plan bounds;
- callable adapter implementation;
- correlated accepted/rejected acknowledgement;
- pending and terminal state observation;
- cancellation and overflow behavior; and
- deterministic plus real provider evidence.

Until all pass, `schedule_harness_message` stays unsupported or rejected.
Load, resume, reconnect, replay, and steering remain separate. Reconnect never
replays a mutating tool call or message.


## Real Acceptance

Each Claude, Codex, and Grok acceptance lane must use a disposable workspace
and real provider route. Text-only fixtures or simulated approval cannot close
these criteria.

For each route:

- edit one in-workspace file, observe the result, and reconcile final content;
- refuse one outside-workspace mutation without broad shell authority;
- prove the supported Allow path, supported Deny path, and cancellation while
  a call or permission is pending;
- run one repository-skill-guided task with every declared required reference
  resolved and bound;
- attach or mediate one disposable MCP server, execute one real tool, and
  return its real result, or record the route as unsupported after its evidence
  gate rather than claiming parity;
- bind one Desktop app-context record without sending unrelated client
  content;
- disconnect the transport or server and observe typed failure, no mutating
  replay, stale-callback rejection, and joined teardown; and
- retain exact route, version, model, host, session, turn, attempt, tool,
  registration, and result identities in sanitized evidence.

No test may silently enable ambient shell, outside-path write, persistent
permission, provider fallback, or client-content authority.


## Compatibility

The public API is additive and provider-neutral. Existing `SessionOptions`,
`TurnRequest`, `CallbackExchange`, prepared facades, and low-level drivers stay
valid. New behavior is opt-in and absent by default. Adapter-specific methods
may expose exact direct-MCP or permission details, but the common registration
and host lifecycle types remain in `swallowtail-runtime`; capability and
preflight vocabulary remains in `swallowtail-core`; reusable local process and
transport realization belongs in `swallowtail-host-local`.

Any default change, new ambient authority, changed denial behavior, automatic
retry, or resume semantic is breaking before 1.0 and requires an explicit
operator decision. Version qualification remains one exact interface family
at a time under Contract 029.


## Opt-In Claude Registered Resume — 2026-12-23

Operator ruling by Tom, 2026-12-23. Asked: "May Swallowtail add an opt-in
Claude resume path that restores the conversation only after prior cleanup is
verified, then requires fresh tool permissions? Existing defaults, account
checks and release gates would stay unchanged." Tom answered: "Approve the
opt-in resume path."

**Scope.** Swallowtail may implement an opt-in resume for a prepared
`claude-agent.sdk` session with registered tools. It restores the provider
conversation only after the predecessor's cleanup is verified, and every
registered call then needs a fresh permission. The ruling changes nothing else:

- The refusal `swallowtail.claude-agent.sdk.unsupported_input` for registered
  tools on resumed sessions stays the default.
- No other provider or route gains resume, and no API default changes.
- Account checks, authentication, shipping, production MCP ownership
  (Longhorn Contract 022) and every release gate are unchanged.

**First-slice availability.** Prepared `claude-agent.sdk` implements the same-host
first slice behind the explicit opt-in
`ClaudeAgentSdkSessionProfile::with_same_host_registered_tool_resume()` (and
`ClaudeAgentSdkRegisteredOnlyBinding::with_same_host_registered_tool_resume()`),
with a scripted tree-attested control using the real local bridge and courier.
The shipped `LocalProcessHost` reports `RootOnly` even after a successful root
wait. Its degraded close cannot issue a retirement record. No shipped
Swallowtail host supplies the `OwnedTreeEmpty` evidence required for this slice.
The opt-in and preflight plan express the requested behavior. A consumer can
rule out eligibility from its known root-only host composition. The prepared
API exposes no pre-open eligibility signal for other host compositions.
The minimum missing host observation is the concrete, migration-resistant
owned-tree emptiness required by Contracts 010 and 019
([local supervisor proof](../operations/claude-agent-sdk-trusted-boundary.md#registered-resume-under-local-process-supervision)).
The default refusal (`swallowtail.claude-agent.sdk.unsupported_input`), the
refusal for `resume_session_at`, cross-restart refusal, and the feature-matrix
`No` cells remain unchanged. This implementation does not authorise live
provider turns, paid spend, credentials, a release or any consumer edit; those
keep their own operator authority.

**First slice.** The slice is engineering scope drawn from tasks 465 and 466.
The same-host limit is a scoping choice, not part of Tom's ruling. A test must
show each of these, with refusal otherwise:

1. **Surviving host.** The host that issued the predecessor resumes. A host
   restart refuses; restart-surviving resume needs durable retirement evidence
   and its own decision.
2. **Explicit persistence.** The predecessor and successor both request
   provider persistence. Missing state refuses; it never starts a new
   conversation.
3. **Retirement evidence.** A single-use, process-local receipt exists only
   after the predecessor closed cleanly and the host joined it: process wait,
   courier, bridge generation and listener gone, and the issued resource lease
   released. Pending or failed close, and an absent, foreign or replayed
   receipt, refuse.
4. **Exact identity.** The conversation matches the Contract 017 binding. The
   canonical working directory matches by device and inode under the same
   workspace issuer. The policy and the complete registered tool selection
   match, including schemas, execution, effect and retry posture, bounds,
   transport and courier recipe, and name and revision.
5. **Fresh generation.** A bridge generation distinct from the predecessor's is
   bound to this exact successor session before any dispatch.
6. **Fresh permissions.** Each registered call needs a new one-use host
   approval in the successor generation. Predecessor approvals, hook
   identities, leases, couriers and grants carry nothing over.
7. **No injected history.** The successor sends only the new prompt. There is
   no implicit new conversation and no replay or reconstruction of history.

Account continuity and the existing account checks run as they do for any
resume. Proof comes first from provider-free fixtures; any live run needs
operator authority. Contract 017 still owns the binding and attachment rules;
this section adds only the registered-tool admission on top of them.

### Root-only retirement investigation

On 2027-01-02 Tom approved investigating whether proved revocation can replace
the owned-tree prerequisite for Claude registered resume (#525). `RootOnly`
still means root completion under Contracts 010 and 019. The investigation
keeps the shipped admission rule, defaults, release gates and raw
`swallowtail.claude-agent.sdk.profile.registered_only_trusted_project_conflict`
refusal in force. Independently managed machine policy is trusted for this
work. Project material stays isolated. The proof uses local synthetic processes
and an owned SDK peer.

Bridge teardown can retire the old registered-call path. It cannot establish
exclusive access to provider persistence. A surviving descendant can retain
file access after the old courier, generation and listener are gone and the
host has released its leases. Keep the `OwnedTreeEmpty` requirement and the
exact `swallowtail.claude-agent.sdk.registered_resume_retirement_missing`
refusal on the root-only host. A future retirement mechanism must also fence
provider persistence and account for admitted effects before successor open.
See the [offline retirement proof](../operations/claude-agent-sdk-trusted-boundary.md#root-only-registered-retirement).


## Additive API And State Machine

The following new public types belong in swallowtail-runtime. Constructors
validate positive bounds and identity; fields are private with typed accessors.
Schema/body wrappers expose contents only through explicit execution accessors,
never Debug/Display/diagnostics. No new required field is added to existing
SessionOptions, TurnRequest, watcher records or public constructible structs.

| Type | Required fields or semantics |
| --- | --- |
| RegisteredToolSnapshot | Immutable server ID/revision; unique namespaced tool IDs/kinds; schemas/digests; effect declarations; limits; no runtime resource |
| RegisteredToolSelection | Snapshot reference, selected IDs, exact transport/protocol, effective bounds; immutable after prepare |
| ConsumerAdmissionBinding | Trusted opaque incarnation, workspace/task generations, session/task/attempt IDs and live revocation source; no serialized bearer |
| RegisteredToolOpenRequest | Configured/prepared identity, operation scope/turn, selection, admission binding, opening deadline, optional lease deadline |
| RegisteredToolBridgeLease | Non-Clone scoped kernel token, safe binding accessors, driver-private endpoint/auth; nonserializable; defensive Drop |
| RegisteredToolCall | Validated binding, unique call ID, selected tool, bounded arguments and deadline |
| RegisteredToolProgress | Same binding/call plus monotonic sequence and bounded payload |
| RegisteredToolOutcome | Exactly one correlated bounded result or typed failure, with known/unknown execution disposition |
| RegisteredToolCompletionState | Admission state and bounded outstanding-call/cleanup truth |
| RegisteredToolCleanupCause | Completion, cancellation, deadline, provider failure, transport failure or explicit close |

The new optional port follows existing object-safe BoxFuture conventions:

```rust
trait RegisteredToolBridgeHostService: Send + Sync {
    fn open(&self, request: RegisteredToolOpenRequest)
        -> BoxFuture<'_, Result<RegisteredToolBridgeLease, RuntimeFailure>>;
    fn completion_gate(&self, lease: &RegisteredToolBridgeLease)
        -> BoxFuture<'_, Result<RegisteredToolCompletionState, RuntimeFailure>>;
    fn close(&self, lease: RegisteredToolBridgeLease, cause: RegisteredToolCleanupCause)
        -> BoxFuture<'_, Result<CleanupOutcome, RuntimeFailure>>;
}
```

HostServices adds a private optional Arc port, with_registered_tool_bridge and
registered_tool_bridge getter. HostServiceKind is currently exhaustive: do NOT
add a variant in this slice. A separate typed registered-profile preflight
checks port availability and selected topology before provider work. Existing
HostServiceKind projections stay unchanged. A later enum change requires an
explicit compatibility decision, not a claim that adding a variant is harmless.

A RegisteredToolDispatcher object-safe host port provides dispatch(call, context) ->
BoxFuture<Result<RegisteredToolOutcome, RuntimeFailure>>. The local composition
builder receives this Arc port; portable crates never depend on Longhorn.
Only the kernel can mint the live validated binding passed to dispatch. The
host admission port revalidates revocation immediately before dispatch and
result delivery; an open-time snapshot is insufficient. Schema and consumer
policy checks are distinct from transport authentication, not a second issuer.
Progress is a bounded lease-associated channel and must obey the same live check.

Lifecycle: registered (no resources) -> prepared -> opening -> ready ->
call-pending -> ready -> frozen -> closing -> closed. Any opening failure joins
partial resources. Cancellation/deadline/terminal freeze admission before
settling or abandoning calls; completion_gate observes and freezes when clear,
never silently waits or turns provider-terminal into success. Reconnect is
allowed only within the same live bound attempt and cannot unfreeze a lease.
Dispatch/result/progress/revocation races have one serialized admission point.
Duplicate results are rejected; exactly-once acceptance does not claim exactly-
once remote execution. Cleanup failure is visible and never a successful close.

## First Implementation Limits And Protocol Qualification

Maximum one outstanding call per lease; 64 selected tools; 64 KiB per schema;
1 MiB aggregate schema bytes; 256 KiB arguments or result; 64 KiB progress item;
32 queued progress items; 64 KiB total selected skill/reference content.
Consumer limits may narrow these ceilings. Calls expire at the earlier of an
optional lease deadline, caller deadline, or 60 seconds; opening and joined
cleanup are bounded by 10 seconds each and the parent lifecycle budget. Reject
overflow before work, never silently truncate required content. Tests use
virtual clocks where feasible.

Protocol versions are an explicit nonempty subset of frozen qualified route
artifacts; no latest/default negotiation is implied. Provider-free fixtures negotiate an explicitly named test version.
HTTP carries the registered profile only when its route corpus qualifies it;
SSE remains withheld until such evidence exists. Native callback mediation can
consume the same binding without a listener. Consumer-declared stdio SDK support is
retained separately; this contract does not pretend it proves HTTP support.

## Implementation Conformance Oracle

Falsify kind/schema substitution, missing service, stale incarnation/generation,
revocation racing dispatch/result, post-cancel/reordered progress, duplicate
result, deadline/terminal races, disconnect with unknown execution, concurrency
and byte overflow, and partial-open/close failures. Count listener and resource
owners when both profiles are selected; retain all existing watcher fixtures
unchanged. No Longhorn dependency or consumer domain type enters portable crates.
No scheduling amendment is promoted: Contract028 gates remain unchanged for all
three target routes. Descriptive Contract061 fields grant no runtime support.

## Trusted Admission Port

ConsumerAdmissionHostService is a Send + Sync object-safe port with
validate(binding, phase) -> BoxFuture<Result<AdmissionVerdict, RuntimeFailure>>.
AdmissionPhase is BeforeDispatch or BeforeDelivery; AdmissionVerdict is Current
or Revoked with a bounded reason code. The immutable binding carries a private
Arc to this consumer-supplied port. Constructors require the trusted host to
supply it; provider input cannot create the binding. The kernel checks fixed
identity equality and the live verdict at its serialized admission point.
Revocation freezes future dispatch/delivery; an already executing side effect
may finish indeterminately and is reported honestly rather than rolled back by
claim. Cancellation handles remain bound to that exact call and lease.

A consumer does not reissue identity during validation. A new generation needs
a new admitted attempt/binding. Longhorn's dispatcher validates schema and
invokes consumer policy using the already validated call token; it never checks
an independent bearer or constructs a second admission model.

## Selection And Dispatch Context

RegisteredToolPreparation::new(snapshot, selection, admission, limits) creates
an immutable opt-in request without opening resources. Its prepare(hosts,
configured_identity, operation_scope, turn, deadline) returns
Result<PreparedRegisteredToolBinding, RuntimeFailure> after identity, limits,
port and topology checks. The prepared binding exposes safe descriptions only;
its open() delegates to the bound RegisteredToolBridgeHostService and returns
the scoped lease. Construction cannot choose or start a provider. It composes
beside existing prepared facades rather than wrapping them in a generic runner.
Route cards add an optional with_registered_tools(preparation) builder to the
exact route preparation object; absence preserves all previous behavior.
A consumer fixture proves this public compositional path; adapter support requires separate evidence.

SelectedSkillBundle::new(identity, revision, digest, references, bounds) and
RequiredReferenceDescriptor identify immutable selected content or opaque host
references. SelectedSkillBundle::resolve(host_resources) returns
Result<ResolvedSkillBundle, RuntimeFailure>; all required digests and aggregate
bounds validate before prepare. Swallowtail is the digest authority for
transported selected content: it computes the canonical digest (`sha256:` plus
lowercase hex over the exact bounded transported bytes, after bounds checks)
and fails on mismatch with the declared digest before provider work; a
host-reported digest is an input claim, never the verification (ruled
2026-09-07, PR 261). Route preparation's optional
with_selected_skill_bundle(resolved_bundle) carries it separately from session
instructions and verbatim TurnRequest. The kernel implements producer vocabulary;
route builders and exact transport are the adapter cards' responsibility.

RegisteredToolDispatcher::dispatch receives both RegisteredToolCall and
RegisteredToolDispatchContext, returning BoxFuture<Result<RegisteredToolOutcome,
RuntimeFailure>>. DispatchContext owns a call-bound cancellation observation
handle and a bounded RegisteredToolProgressSink. The sink's
publish(sequence, bounded_payload) returns BoxFuture<Result<(), RuntimeFailure>>
resolved after the kernel's identity/generation checks and the live
BeforeDelivery admission verdict at the serialized admission point; revoked,
out-of-order or full queues fail explicitly. Publish is asynchronous because
the live verdict comes from ConsumerAdmissionHostService::validate, itself a
future; a synchronous publish could only consult a snapshot, which this
contract rejects (ruled 2026-09-07, PR 260). The handle cannot cancel another call or extend the
lease. The kernel owns cancellation signaling and progress queue lifetime;
terminal close joins dispatch futures and drops the sink only after admission
is frozen. A dispatcher cannot mint validated tokens or publish on another call.

## Admission Linearization And Failed Cleanup

A successful live validation verdict is committed at the kernel's serialized
admission point before dispatch. Revocation committed earlier prevents dispatch;
revocation after admission may encounter executing work and freezes subsequent
calls/progress/results. This is not a claim to undo an already-started effect.

Dispatcher implementations must cooperate with cancellation and settle within
the declared deadline. The ten-second cleanup budget bounds the normal join
attempt, not a license to detach an uncooperative future. Timeout reports failed
cleanup; the lease stays frozen and its resources remain under the existing
host shutdown/reap owner until joined or explicitly accounted as unreaped under
the host contract. It never reports Closed/Clean, returns credentials for reuse,
or allows a new attempt to inherit the failed lease. Tests include a deliberately
uncooperative dispatcher and prove retained ownership plus visible failure.

## Mediated Stdio Proxy Attachment — 2026-09-07

Defined by the provider-free attachment proof. Applies to
providers that consume registered tools only through an MCP stdio server they
spawn themselves (`claude-agent.sdk` on SDK `0.3.259`).

**Shape.** Stdio is an attachment shape, not a carrier. The admitted attachment
is `MediatedStdioProxy` over the existing `RegisteredToolTransport::PrivateLoopbackHttp`.
A Swallowtail-authored courier process, spawned by the provider as its declared
stdio MCP server, speaks MCP stdio toward the provider and the registered-tool
loopback profile toward the kernel. It mints nothing. One listener, one lease,
one generation space, one secret source, and one admission authority remain
the kernel's. Consumer-declared servers stay a separate unchanged
path. SSE/HTTP provider transports, in-process, managed, remote, and
standalone distribution remain withheld.

**Additive vocabulary.** `RegisteredToolAttachment { HostMediated,
MediatedStdioProxy }`; `RegisteredToolProxyRecipe` (executable reference,
environment reference, fixed wire tag; no raw values); a private, non-`Clone`,
non-serializable, zeroizing `RegisteredToolProxyRendezvous`; and a safe
`RegisteredToolAttachmentDescriptor`. Selection, topology, and readiness bind
the exact attachment and require recipe resolution before open.

**Secret handoff.** Endpoint, bearer, and generations reach the courier only
through an operation-scoped one-shot rendezvous file: created `0600` and
exclusive under a host-private directory (never the working resource,
workspace, or any durable configuration), unlinked by its first reader, and
expired at the ready barrier whether or not read. The provider's argument
vector carries only the fixed wire tag and the non-authoritative rendezvous
path; the child environment is the host-approved allowlisted environment with no
`SWALLOWTAIL_*` authority and no runtime-added values. Tool credentials stay
host-side `CredentialRef`s resolved in the dispatcher. This is the same handoff
class Contract 060 already uses for the watcher MCP configuration file and is
recorded there.

**Lifecycle.** Prepare references and readiness → bind the existing listener →
mint one lease and transport generation and the zeroizing secret →
materialize the rendezvous → provider spawns the courier → courier reads and
unlinks, connects, authenticates, negotiates → only then Ready → every call
passes provider-side `canUseTool` mediation and the kernel's `BeforeDispatch`
and `BeforeDelivery` verdicts → freeze or revoke → settle or abandon → close
joins listener tasks → release the resource and zeroize. A teardown timeout is
`TeardownFailed`: the lease stays frozen, resources are retained under the
host reap owner, and it is never reported clean.

**Slice 1 bounds.** One courier, one connection, one call in flight; no
reconnect and no progress; connect bounded by the lesser of the open
remainder and ten seconds; existing 256 KiB payload ceilings; the reserved
server name `swallowtail-registered-tools`; omission byte-identical to today.

**Mediated wire record.** The courier and private HTTP proxy each allow up to
256 KiB (262,144 bytes) per serialized JSON-RPC record, inclusive. This counts
the envelope, identifiers, method and params or result fields, and any JSON
whitespace. HTTP headers and the stdio line delimiter are outside the count.
The separate argument and result payload caps still apply. A payload that fits
its own cap can exceed the wire cap once serialized with its envelope.

On the shared listener, the registered-tool request bound applies after the
header bearer, live route registration, connection binding, and lease and
transport identity match. The listener applies Contract 060's 16 KiB request
bound to watcher requests and requests without that admission. Route lookup
follows bearer validation. The header and body share one frame deadline, and
the route must still be live when the complete frame is admitted. Revocation
wakes a body read bound to the removed registration. Oversized requests fail
before profile dispatch and drain at most the applicable bound plus 4 KiB
before the connection closes.

**Failed-open evidence (claude-agent.sdk).** A rejected Claude SDK prepared
open — registered or plain — keeps its exact stable route failure and gains
one additive observation-derived receipt beside it: the underlying route
code, the open stage, the exact bounded sidecar subcode when the sidecar
rejected the open command, whether provider readiness was reached, and the
observed cleanup disposition. The cleanup disposition is three-way and
mutually exclusive: a failure before anything was acquired reports
`NotAcquired`; a completed ordered continuation reports `Confirmed` with its
staged observations (resource and credential release, the owned-tree
survivor posture, and, when a registered lease was opened, its bridge close
— admission frozen, joined calls, listener and registry release); and an
unconfirmed cleanup reports `Unconfirmed` with every staged observation
absent. When the deadline or an unconfirmed cleanup replaces the returned
error, the receipt still carries the underlying failure's route code and
facts. The receipt carries no paths, bearer material, credentials,
environment values, provider content, or sidecar stderr, and it is never a
support, qualification, availability, or release claim. The passing
live capsule (Research 301) has since qualified both Contract 061
registered-tool cells on the exact tuple; the receipt stays the typed
producer-evidence surface for any future failed open.

**Bounded MCP-status evidence (claude-agent.sdk).** The sidecar reconciles the
exact SDK `0.3.259` status shape with the sidecar projection. The
`McpServerStatus` declaration (`package/sdk.d.ts:1114-1158`) permits optional
`serverInfo`, `error`, `config`, `scope`, and `tools` on every row, and the
shipped `mcpServerStatus` query passes the native `mcp_status` rows through
unchanged, so every declared optional-field combination is lawful producer
output. The projection admits those rows and discards the metadata: a
required connected server stays admitted, and `failed`, `needs-auth`,
`disabled`, and required `pending` rows reach their bounded failure codes
rather than collapsing to `mcp_status_invalid`. Raw error text,
configuration, URLs, headers, paths, and tool descriptions never cross the
projection, and rows with an undeclared top-level key, unknown status,
missing/foreign/duplicate names, a non-object entry, or a count mismatch stay
fail-closed. The Desktop diagnostic tuple (Research 297) and the
row-shape corpus are frozen in the adapter's bounded regression fixtures;
whether a real native row ever carries an undeclared top-level field is the
one shape the frozen artifacts cannot settle and remains an unresolved live
observation needing separate authority.

**Provider-free falsifiers.** The F1–F18 set in the capsule is the conformance
oracle: omission, ready ordering, one-shot expiry, redaction, argv and
environment, exact kind and name mapping, correlation, deny, concurrency and
bounds, revocation races, cancel and deadline, transport loss without
re-authentication, stale, foreign, and late frames, exactly-once settle,
uncooperative teardown, the shared watcher and registered listener and
generation space, and every existing fixture unchanged.

**Live gate (run; accepted).** The exact tuple was frozen before any turn:
`claude-agent.sdk`; SDK `0.3.259` at its recorded digest; native
`2.1.259` Darwin arm64 at digest
`884baa38fe1a624be25c4a91568bf5a08b5cf4e7d7acf29b7760e3525d964898`; Node
`22.23.2`; JSONL v1; proxy wire `swallowtail-registered-tool-mcp-v1`; the
exact MCP protocol version `2025-11-25`; `private-loopback-http` plus
`mediated-stdio-proxy`; `strictMcpConfig` true; `settingSources` empty;
`allowedTools` omitted; one disposable tool. The Desktop live gate ran that tuple
against source-linked Swallowtail `24f88fb8` with no stop condition met:
exactly four fresh opens and four prompt turns, one correlated Allow dispatch,
zero control dispatches, and route-qualified degraded cleanup. Research 301
freezes the evidence chain, and the route projects the qualified truth for
exactly that tuple. Stop conditions for any future gate remain: authority
leakage, ambient MCP, lazy attach, automatic respawn or retry, `canUseTool`
bypass, ambiguous identities, incomplete cleanup.

**Ownership.** Swallowtail owns the wire specification and a feature-gated
reference courier binary inside `swallowtail-host-local`; no new crate in
slice 1, on the condition that the wire specification is a distinct module
with no dependency on host-local runtime internals, so that it can move to
its own crate without a wire change. Desktop owns packaging and placement
and resolves the executable reference. A conforming consumer-built courier is
admitted, bound by the wire specification and its falsifiers, never by the
artifact. Any claim that an external courier conforms requires the wire
module to have been promoted to its own crate with a frozen version.

## Mediated Courier Call-Wait Boundary — 2026-10-08

Tom relayed Desktop's v0.5.2 delayed-approval evidence and requested a
source-only v0.5.3 correction on the same SDK, native, Node and wire pins.
Main carries that courier correction forward without importing v0.5.3 release
metadata, moving pins or changing public API.

The kernel is the only authority for caller, per-call, and optional lease
deadlines. The courier waits for the authenticated host response without
applying the opening timeout to an approval. The host dispatcher must cooperate
with cancellation and settle within the effective deadline; an uncooperative
dispatcher still retains failed cleanup and cannot be detached or replayed.

The courier keeps a 65-second transport-stall guard above Contract 063's
60-second maximum call duration. This guard detects a broken or stalled
transport; it is not a second call deadline. Connection acquisition and
readiness retain the existing lesser-of-open-remainder and ten-second bounds,
and request writes keep the fixed ten-second bound. Request and response frames
remain byte bounded, and HTTP headers, response bodies, and stdio records remain
absolutely bounded.

A settled call error must be returned once with the matching JSON-RPC id. A
correlated application error does not terminate the courier, so later calls on
the same valid lease can proceed. A malformed, partial, oversized, stalled,
foreign, or late transport response fails closed; it is never associated with
a later call. Lease expiry, revocation, terminal close, and actual transport
loss keep their existing fail-closed behavior. The courier adds no reconnect,
retry, or replay path.

The provider-free proof uses the real courier, the prepared Claude SDK facade,
and the matching source sidecar with a fake SDK producer. It holds approval for
more than twenty elapsed seconds, then proves correlated expiry, later-turn
reuse, denial without dispatch, cancellation, and joined close without changing
SDK, native, Node, sidecar wire, or route qualification pins. Its selectors are
`check:sdk-courier-timeout` and `validate:sdk-courier-timeout`.

This section authorizes no live provider work, credential use, consumer
mutation, tag creation, or tag push. Those remain separately authorized at
exact identity.

## Idle, Frame Progress, And Call States — 2026-10-11

Queue 49ce9bb1 found that the shared listener's 5-second transport timeout
closed an authenticated courier that went quiet before the SDK requested
permission. The retained Desktop failure was the same shape: one immediate
call, a session age past 45 seconds, a 20-second SDK-side approval wait, then
the next call on a closed connection. The listener now separates four states
on one keep-alive connection. The shared listener serves every profile, so
these rules apply to the watcher profile too.

- **Unauthenticated, frame start.** Until a connection authenticates, the first
  byte of each frame must arrive within the 5-second accept window that began
  when the connection was accepted. The window gates only the start of a frame.
  If the next frame does not start inside it, the connection closes without a
  response. This is distinct from a stalled frame below.
- **Unauthenticated, frame completion.** Once a frame's first byte has arrived
  inside the window, the frame is read under its own 10-second progress budget,
  separate from the window. A complete frame may finish, and may authenticate the
  connection, after the window has ended. The window never renews. After a
  rejected complete frame, the next frame must still start before the original
  window ends.
- **Unauthenticated, rejection.** The listener checks the bearer before the
  route, so a peer without the bearer learns nothing about which paths exist. A
  frame with a missing or wrong bearer gets `401 Unauthorized` and the
  connection closes, whatever its path. A frame with the right bearer for an
  unknown path gets `404 Not Found` and the connection closes. A malformed or
  oversized frame gets `400` or `413` and the connection closes. A correct frame
  in the window authenticates the connection, which then follows the
  authenticated rules below.
- **Connection bound.** One listener serves at most 32 connections at once. The
  accept loop closes a further connection without a response before it spawns a
  thread, so a local client cannot exhaust threads or descriptors ahead of
  authentication. A slot frees when a connection thread finishes.
- **Authenticated, no frame in flight.** No transport timeout applies. The wait
  ends on the next frame, peer end-of-stream, route revocation, or listener
  close. The wait is bound to the route registration the connection
  authenticated on, not to its path. Revoking a registration wakes its idle
  readers at once. A replacement registered at the same path does not inherit
  the connection: the old connection ends, and a frame on it is never delivered
  to the replacement. The 250ms idle poll is only a backstop. Close shuts the
  read side, so an idle join wakes on that event. The connection lives for its
  registration's lifetime, which is the session or optional lease lifetime. An
  explicit lease deadline still rejects late calls in the kernel; it does not
  close the idle socket early.
- **Frame progress.** The frame budget starts when the first byte of a frame is
  available. Each read waits at most 5 seconds, and the whole frame must finish
  within 10 seconds of that first byte. A stalled, trickling or oversized partial
  frame gets `400` or `413` and the connection closes. Partial, trickling,
  oversized, malformed, foreign and stale frames fail closed before dispatch.
- **Active call.** While a handler runs, neither the idle wait nor the frame
  timers apply. The call waits under the kernel's caller, per-call, and lease
  deadlines. The courier's 65-second stall guard remains the transport backstop.

Every accepted connection thread stays owned by the listener until it is joined.
Route revocation and close wake an idle reader, which exits and is joined; close
returns only after every connection thread has exited. Finished threads are
joined as later connections arrive, so a long-lived listener does not accumulate
handles or wake descriptors. A connection thread never removes its own entry.

Writes keep the 5-second write timeout. Opening readiness keeps the existing
open-deadline bound. The change adds no reconnect, retry, replay, public API,
wire field, pin, or release metadata. One bearer, one authenticated connection
per lease, and the kernel's exact caller, per-call, and lease bounds stay as
they were.

**Offline evidence (provider-free, main source).** The defect reproduced on
unmodified main with the real courier binary and host listener: an immediate
call succeeded, a 6-second idle gap followed, and the next call failed with
`Registered tool dispatch failed` after the courier exited on the listener's
400-and-close response. The correction is proved at four levels:

- listener unit tests with injected short boundaries: unauthenticated first
  frame, partial header stall, trickling frame against the whole-frame budget,
  authenticated idle past the IO timeout, route revocation while idle, close
  while idle, and a replacement registration at the same path ending the idle
  connection that authenticated on the old one;
- real-courier tests: three idle gaps past the IO timeout with dispatch counts
  checked after each; an explicit lease deadline that expires during idle, where
  the courier gets one correlated error per late call and nothing dispatches,
  and close joins promptly; cancellation during idle, where close is clean and
  within two seconds, the listener is gone, and a later frame never dispatches;
- a watcher connection idle past the timeout on the shared listener, which
  closes without a response while the registered route stays connected;
- `claude-agent.sdk` through the prepared facade with a real 45-second session
  age, measured from open completion: turn 1 is the immediate read. Turn 2
  raises the SDK `canUseTool` for the registered carrier tool at session age
  45s, and the approval stays pending for 20s with nothing forwarded. The fake
  SDK then sends the courier `tools/call` only because the host answered allow.
  Turn 3 is denied and forwards nothing, and the next turn still succeeds on the
  connected lease. Turn 4 is approved after an idle gap, and turn 5 is a later
  turn on the same connected lease. The courier answers four forwarded calls,
  one per approved turn. A kernel revocation
  landing during idle never reaches the dispatcher.

Selector: `validate:sdk-courier-idle`, with `validate:sdk-courier-timeout` for
the altered listener behaviour.

**Test budget and build isolation.** Validation selectors that build the
courier run through `scripts/run-with-owned-cargo-target.sh`. The runner
creates one fresh directory beside the sibling checkouts by default, marks it,
and exports it as `CARGO_TARGET_DIR` for the outer test build and the nested
courier build. `SWALLOWTAIL_VALIDATION_SCRATCH_ROOT` selects another writable
root. The runner sets the child `TMPDIR` to that same root because the courier
helper validates `CARGO_TARGET_DIR` against Rust's active `std::env::temp_dir()`;
the outer build and nested build therefore reuse one target off a small caller
temp volume. The runner removes that directory when the selector finishes. The
outer build warms the run target before any test starts, so the courier build
inside a test is warm. The idle regression spends 71 seconds in planned waits.
Those waits stay under Nextest's 120-second termination, which is a failure
guard, not a budget to raise. `validate:run-owned-courier-target` directly tests
that the helper accepts only a marked target under the active temp root.

**Ordinary entrypoint fallback.** An entrypoint that supplies no run-owned
target — plain `cargo test` or a nextest profile started without the runner —
must still be runnable. The courier helper accepts
`CARGO_TARGET_DIR` only when it exactly matches the runner contract: a marked
directory directly under the active temp root (`std::env::temp_dir()`, which
uses `TMPDIR` when set) and outside the worktree. Anything else, including an
unset variable, the worktree, or a shared target, is not used. In that case the
helper creates its own marked task-owned target under the active temp root,
builds there, and removes it when the last courier handle drops. It never builds
into or deletes the worktree or a shared target, never writes the run-owned
marker for a directory it did not create, and never skips a test. The warmed
target therefore outlives the test that resolved it, which is why the resolved
courier is a handle rather than a bare path.

**Residual gap.** The Rust fake sidecar raises `canUseTool` for the registered
carrier tool through `SdkScenario::RegisteredToolAdmission`. It performs the
MCP handshake with its spawned courier at open. It forwards `tools/call` to
that courier synchronously inside the host's allow answer, and forwards nothing
on deny. Its own query does not block on the answer: it ends each turn after the
callback response. The forwarded call's arguments are fixed, and the forwarded
name is the courier-side `desktop/reconcile`. The Node `fake-sdk.mjs` sidecar and
the real Node sidecar were not exercised for this ordering. Live Desktop proof
needs separate operator authority at exact identity.

## Unsupported Method Correlation — 2026-12-27

Task 501. Claude SDK `0.3.337` / native `2.1.337` sends `server/discover` to
its stdio MCP server before `initialize`. The proxy answered every undecodable
frame with a null id, so the courier saw an uncorrelated reply and closed. The
registered-only session then failed before its first prompt.

- **Correlated.** A well-formed JSON-RPC request for a method outside this wire
  gets JSON-RPC `-32601` with HTTP `200` and the request's exact typed id. Well
  formed means: only the `jsonrpc`, `id`, `method` and `params` members,
  `jsonrpc` `2.0`, a non-empty string method, a non-empty string or numeric id,
  and `params` absent or an object.
- **No effect.** The reply reads and changes no handshake, readiness,
  rendezvous, lease or call state, and never reaches the kernel. It is the same
  before and after `initialize`. The connection stays open. As with any other
  frame, the first one claims the lease's single connection.
- **Still uncorrelated.** Everything else keeps `400`, id `null` and `-32600`:
  a malformed envelope, a missing or invalid id, a notification for an unknown
  method, and a known method with invalid fields. The courier still fails
  closed on any reply that does not match its pending request.
- **Order.** Bearer, route, generation, lease and connection checks run first,
  so an unauthorized, stale or late probe never gets `-32601`. Existing
  frame and reply bounds still apply.

Supported methods stay `initialize`, `notifications/initialized`, `tools/list`
and `tools/call`. This adds no discovery capability, protocol version, wire tag
or public API. The public `decode_request` still returns `Unsupported` for an
unknown method. The courier binary is unchanged. The watcher profile keeps its
own decoder and rules.

Proof is provider-free: `validate:sdk-courier-timeout` runs the exact probe
through the real courier, the mounted proxy and the registered-only Claude SDK
facade with a scripted peer. No native provider run is claimed.

## Registered Tool Activity Ownership — 2026-12-27

Task 502. The Claude SDK route reported every started tool as provider-owned,
including calls to the session's own registered tools. Activity kind now
follows the selection bound at open:

- **Exact name.** A started tool is `ConsumerOwnedTool` only when the session's
  carrier resolves its full provider name
  (`mcp__swallowtail-registered-tools__<namespace>_<local>`) to a selected
  tool. There is no prefix, label or slash-name match. The carrier spells names
  the same way for both transports it accepts; the prepared route still opens
  only `PrivateLoopbackHttp`.
- **Everything else** stays `ProviderOwnedTool`: native tools, other MCP
  servers, declared but unselected tools, lookalike spellings, and every tool
  in a session without a selection.
- **Per session.** Each turn uses the carrier its own session opened with. A
  same-host resume uses the carrier of the resumed open, not the seed's.
- **Classification only.** The kind admits nothing. `canUseTool`, the sidecar's
  unadmitted-name refusal and the kernel's verdicts are unchanged.
- **Unchanged projection.** The label stays the bounded full provider name.
  Provider call id, activity id, order and disclosure are unchanged. Input,
  arguments and results stay out of activity.

Settlement keeps its existing rules. A tool result completes the call as
`Completed` or `Failed`; a denied call reports `Failed`. A call still open when
the provider ends the turn takes the turn's outcome, including `Cancelled`.
If the connection fails or the host deadline expires, the turn reports that
failure and the open call gets no completion: its outcome is unknown.

**Evidence limits.** `Started` means the provider emitted a call, not that it
was approved or dispatched. `Completed` means the provider reported a
non-error result, not that a file or other state changed. Effect proof stays
with the consumer's dispatcher.

Proof is provider-free on the `0.3.337` pair. A scripted peer covers approved
write, denied write, read, interleaving, native, foreign, unselected and
lookalike names, no selection, concurrent sessions, interruption, connection
failure and resume, with the real courier. One case runs approved and denied
calls through the shipped Node sidecar with a fake SDK. No native provider run
is claimed.

## Hosted Courier Proof Target — 2026-10-11

Tom answered “Approve” to decision `7a998da6-df4a-4034-a196-3188fc038bda`.
This explicitly approves the PR 496 change to `.github/workflows/ci.yml` at
`69f79b7d63952651800bb017d63251aa885fec33`: the process-spawning test step
runs its existing locked nextest command through
`scripts/run-with-owned-cargo-target.sh`. The outer test build and nested
courier build share one fresh step-owned target, which is removed afterward.
Packages, features, profile, failure propagation and the twenty-minute timeout
remain unchanged; no test is skipped.

Revision under task 250 (planner review of PR 573): the outer test build no
longer shares that step-owned target. The step first runs `cargo nextest
archive` for the same three packages, features and `--locked` in the workspace
target that `Swatinem/rust-cache` restores and saves. The wrapper then runs the
archive with `cargo nextest run --archive-file ... --profile ci-process`, so the
wrapper's fresh target holds only the nested courier build, which the test
creates and the wrapper removes. The test binaries, packages, profile and
timeout are unchanged. The courier isolation the approval described is kept;
only the outer build moved out of it, so the workspace build is cached again.

The approval includes one final independent review despite the exhausted
revision budget. It grants no live provider, credential, consumer mutation or
release/tag authority.
