# 501 OpenCode 2.4.5 HTTP feasibility

OpenCode 2.4.5 has the attached-server, session, and replay primitives needed
for most of the specialised route. Its shipped session APIs lack the
harness-validated inline JSON Schema input required by
[Contract 040](../knowledge/contracts/040-generation-control-application-and-enforcement.md#structured-output).
That gap blocks structured runs. On 2026-12-07 Tom approved the v2
cutover with structured runs classified as a provider limitation until an
official release ships inline schema input. [Qualification](504-opencode-http-2-4-5-qualification.md).

## Exact artifact

Observed 2026-12-07 on `opencode.server`. npm `latest` for
`@opencode/cli`, `@opencode/client`, and `@opencode/sdk` and GitHub's
stable `v2.4.5` agreed. The selected server artifact is the Darwin arm64
executable in [the official GitHub release](https://github.com/anomalyco/opencode/releases/tag/v2.4.5)
and the npm `@opencode/cli-darwin-arm64` payload. Both contain the same
235,846,720-byte executable with SHA-256
`946d56e33f6887931a8b4a77169084ac9efe8da5865d3f4f5b71cfb9f38d726d`.
The npm launcher, native payload, client, and SDK tarballs each match their
registry integrity values. [Identity and digests](../../crates/swallowtail-adapter-opencode/tests/fixtures/opencode-http-2.4.5/identity.json)
and the [complete selected archive trees](../../crates/swallowtail-adapter-opencode/tests/fixtures/opencode-http-2.4.5/shipped-tree.tsv)
include every shipped entry across those four npm archives and the release
ZIP. Other platform payloads and the desktop application are outside this pin.

The npm provenance statements name build checkout
`6e474f60d61ae1fd2863b4bd00a7a0c5bf783d37`, distinct from the release tag
commit `891bb1ba27226896e237752663fa4d9e5067ed1d`. Their subject digests match
the downloaded tarballs. The archive bytes and the executable's own OpenAPI
response are the authority for this record. The build-source links below
provide handler context. This run checked the statement digests, with
signature-chain verification outside the proof.

In an isolated, locally contained `serve` process, the exact executable
reported `opencode v2.4.5`. Authenticated `GET /api/info` returned HTTP 200
JSON with `version`, `pid`, `urls`, `paths`, `hostname`, and
`capabilities`. The old `GET /global/health` returned HTTP 200 HTML.
`GET /openapi.json` returned 544,431 bytes with SHA-256
`98d5910adef63bb23b3337b0d00248cd33d045d48958bf436c1838ed6a77a46d`
on repeated captures. Its OpenAPI document version `0.0.1` is schema
metadata. Server identity comes from `/api/info`. No live provider turns,
session mutation, or real credentials were used in the artifact probe.
[Selected schema and reproduction notes](../../crates/swallowtail-adapter-opencode/tests/fixtures/opencode-http-2.4.5/README.md).

## Guarantee map

Classification describes the v2 API surface relative to
[today's production route](../guides/provider-route-matrix.md#attached-harness-network)
and its [prepared profile](../guides/opencode-attached-prepared-integration.md).
Carried means a matching upstream primitive survives. Changed means the
adapter must remap the wire or establish equivalent behavior. Missing means
the selected surface lacks an equivalent for the named guarantee. Only the
read-only attachment observations above came from the running artifact.

| Current guarantee | Fit | v2 surface and proof needed |
| --- | --- | --- |
| Attached externally owned HTTP server and local close | Carried | `serve` and `GET /api/info` supply the server boundary. Close the adapter's stream and release local leases. The server and durable interactive data survive. Resolve only the host-approved target and ignore `urls`, `pid`, and `paths` as authority. |
| Exact preparation and verified endpoint | Changed | Replace `/global/health` with `/api/info` and check the exact server version before effects. The probe used Basic auth with a fixture password. Prove the actual delegated access profile within its approved custody and audience. A version report alone cannot qualify an executable. |
| Model catalogue and catalogue-gated reasoning | Changed | `GET /api/model` and `GET /api/model/default` take location. `Model.Ref` uses `id`, `providerID`, and optional `variant`, selected at create or with `session.switchModel`. Prove model readiness and exact variant fidelity. The catalogue can precede plugin settlement. |
| Resource-scoped provider-session catalogue | Changed | `GET /api/session` filters by exact directory and supports body cursors. A cursor carries its original filters and overrides fresh query filters. Bind it to endpoint, resource and scope, then recheck every returned `location.directory`. |
| Provider-session import and exact resume | Changed | Resolve an existing ID with `session.get`, compare directory, title, update time, active status and server binding before issuing the portable binding. v2's experimental import writes a copied transcript. Swallowtail's import is a read-only adoption of the existing session. |
| Newest-first paged history and bounded load replay | Changed | `GET /api/session/{sessionID}/message` returns `data` and body `cursor`. Start with descending order, follow the opaque next cursor and keep the message-type filter fixed. Normalize the v2 union of message and assistant part variants, including file entries, and prove bounded chronological load and replay-free resume independently. There is no transcript representation for the missing structured output. |
| Interactive prompt, streaming and cancellation | Changed | `session.prompt` enqueues an inbox item. The server-wide volatile `/api/event` carries typed execution, text, reason, tool and usage events. Correlate inbox delivery and terminal records by exact session and execution window, and prove settlement and races around `session.interrupt` without resuming queued work. |
| Exact cumulative usage evidence | Changed | `Session.Info.tokens`, `session.usage.updated` and message usage expose native counts. Prove cumulative and incremental mapping across continuations and private runs without double counting or silently importing session totals into turn usage. |
| PNG input and callback exchange | Changed | `session.prompt.files` declares typed attachments. Session-scoped permissions and forms replace the v1 permission and question wire. Prove bounded PNG custody and replay, deny-first rules, one-shot permission answers, and complete ordered question correlation, including expiry and rejection. |
| Read-only interrupted-turn reconciliation | Changed | Use `session.active`, `session.get` with `time.busy`, `time.idle` and `outcome`, inbox and exact message evidence. Snapshot gaps, newer activity and restart ambiguity must fail closed before optional bounded load. The active list covers the serving process. Experimental wait observes idle but does not identify the settled turn. |
| Callback-free active-turn detachment | Changed | Close the local event subscription without interrupting the remote session, retain the durable binding and reconcile from read-only state. `session.background` changes tool execution posture and is outside this detach path. Prove callback absence, remote continuation, and race-safe settlement against the shipped server. |
| Inactive deletion and private-run cleanup | Changed | `session.remove` returns 204 and deletes descendants. Prove inactivity and race behavior. Preserve provider-defined descendant scope, exact ownership of private session IDs, confirmed cleanup, and server preservation. |
| Operation-private structured run with harness validation and zero schema retries | Missing | `session.prompt` accepts text, attachments, metadata, delivery and resume. `session.generate` accepts a text prompt and returns text, tokens and cost. Both shapes exclude an inline schema and retry count. Experimental decisions accept a closed predicate, choice or score vocabulary. None exposes the route's arbitrary bounded JSON Schema, validation or structured output record. |
| Harness-managed recovery and stream reattachment | Missing | No positive managed-recovery or stream-reattachment claim exists on the qualified v1 route. v2 retry and compaction events expose some recovery evidence. They establish neither pre-effect retry and compaction fences nor an exact structured-output continuation budget. Volatile SSE misses disconnections. The experimental durable session log exposes sequence-based replay and follow, which would need separate correlation and gap proof. |

## Selected-path proof

The loopback fake accepts the OpenAPI-shaped version probe and
location-scoped session create. The proof attempts the existing inline
schema and zero-retry request on the two session generation surfaces,
one fresh fake per attempt. Both declared request schemas reject the
extra `format` field, so the fake returns the declared HTTP 400 error
shape. Each attempt then receives HTTP 204 from deleting its private
session. The wire trace has one request per step and no server shutdown.

This exercises the shared Rust transport and the declared wire boundary.
The fake's refusal message is synthetic. The probe did not send a prompt
to the shipped executable. The declared contract has no successful
structured-run shape, so this proof stays in the adapter test suite.

## Client design

Keep the v2 codec and driver private to `swallowtail-adapter-opencode`.
Keep the existing typed prepared facades and host-owned work, network,
delegated credentials and resource leases. Give the v2 attachment a
single exact production binding at qualification. Decode `/api/info`
on the approved origin and recheck it on execution. Never cross the
major-line boundary via the v1 newer-version posture or try one
protocol after a failed prompt on the other.

Partition the private implementation by model catalogue, session reads,
event and prompt handling, and lifecycle. Prefer caller-assigned
operation-private session and inbox IDs only after proving the upstream
same-ID semantics. Validate all bindings and terminal evidence before
returning success. Keep native body cursors opaque. Check exact location
scope on records that carry it and keep provider IDs and opaque data out of
public diagnostics. For an interrupted stream, reconcile read-only first.
Interrupt, delete and close retain separate meanings.

Reopen structured runs after a release ships inline schema input with proven
harness enforcement, zero schema retries, and unambiguous terminal and replay
evidence. Treat schema loss under recovery as a refusal. Ordinary prompt
instructions, the decisions API and local post-validation cannot provide
the existing enforcement source. A change to that guarantee requires
its own operator ruling. Cut over once the required shaped effects and
authority are proven, delete the v1 HTTP implementation and live
selection then, and retain its historical evidence. The ACP descriptor
migration is independent.

[Pinned server session handlers](https://github.com/anomalyco/opencode/blob/6e474f60d61ae1fd2863b4bd00a7a0c5bf783d37/packages/server/src/handlers/session.ts) ·
[Pinned generation handlers](https://github.com/anomalyco/opencode/blob/6e474f60d61ae1fd2863b4bd00a7a0c5bf783d37/packages/server/src/handlers/generate.ts) ·
[Pinned native session event schemas](https://github.com/anomalyco/opencode/blob/6e474f60d61ae1fd2863b4bd00a7a0c5bf783d37/packages/schema/src/session-event.ts)

## Feature-matrix findings

| Route | Feature | Kind | Shipped finding |
| --- | --- | --- | --- |
| `opencode.http` | `structured_run` | `provider_limitation` | No session execution surface accepts inline JSON Schema and a retry limit. |
| `opencode.http` | `structured_output` | `provider_limitation` | Prompt and generation expose text and files without a schema or validated output record. |
| `opencode.http` | `reasoning_selection` | `provider_limitation` | A variant can set arbitrary settings, headers, and body. The catalogue does not classify generic variants as portable reasoning modes. |
