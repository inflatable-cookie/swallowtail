# Pi SDK Sidecar Prepared Integration

Use the prepared facade for the Pi SDK sidecar route: Pi's official
TypeScript SDK running inside a host-owned Node sidecar over the private
strict LF-JSON wire. Preparation defaults to `swallowtail-pi-sdk-jsonl-v1`.
The application provisions
the exact approved Node runtime, the source-tagged sidecar entry point, and
the exact SDK package through a host-approved interpreted-script launch
recipe; preparation binds the configured instance, exact version bindings,
restrictive policy, preflight plan, and session request.
New to the shared vocabulary? Read [Key Concepts](key-concepts.md).

The route is `pi.sdk-sidecar` in `swallowtail-adapter-pi`, with driver ID
`swallowtail.pi.sdk-sidecar`. Choose it for Pi's configured model catalogue
or an interactive session with durable provider-session continuation:
persistent new, load with bounded typed replay, and replay-free resume under
the exact host-leased working directory. Reject it when the application
cannot provision the Node runtime, sidecar asset, and SDK package, or needs
structured runs, typed UI questions, writes, permission
exchange, or provider-session lifecycle management. Optional portable
`ReasoningSelection` is available only for the closed Research 228 row:
`anthropic` / `claude-opus-4-5` with `off`, `minimal`, `low`, `medium`, or
`high` on the exact SDK points admitted by the selected wire.

The sidecar requires the provisioned Node/SDK boundary and a Swallowtail-owned private wire.

## Explicit Inputs

Admission requires an admitted instance record for the `pi.sdk-sidecar`
addable route carrying opaque host-owned references only:

- a launch-recipe reference binding the approved Node runtime and sidecar
  entry point (`LocalExecutableLaunch::interpreted_script`)
- an environment reference whose approved body carries
  `PI_SDK_SIDECAR_SDK_MODULE` (exact SDK entry path),
  `PI_SDK_SIDECAR_AGENT_DIR`, and `PI_SDK_SIDECAR_SESSION_DIR`
- a delegated harness credential reference

`PiSdkSidecarSessionPreparation::from_admitted` lifts those references into
the explicit preparation input without exposing paths, environment values,
or credential bytes. Direct construction takes the same pieces explicitly:
configured-instance identity and revision, execution host, launch target,
environment, credential, access profile, provider, model route, model,
working-resource reference, and request identity.

The prepared build currently synthesizes access readiness and authorization;
explicit consumer access evidence is deferred to Nucleus lead `i-9d9f3f08`.

For v2, provision the shipped `pi-sdk-sidecar-v2.mjs` asset in the launch
recipe and call `with_wire(PiSdkSidecarWire::V2)` on the preparation input.
For low-level session or catalogue preflight, use the descriptor for the
selected wire and bind the matching wire, source tag, Node and SDK versions
explicitly. The driver launches the bound recipe once and verifies
the selected identity during bootstrap.

Swallowtail does not choose the provider, model, account, credential,
workspace, Node runtime, SDK package, or fallback route, and never runs
`npm install` or ambient discovery.

The host binds task, process, time, credential, and working-resource
services. The task service must reserve cleanup reaping before Pi acquires
leases or starts a process. The delegated harness credential remains an opaque scoped lease;
the sidecar's environment is fully cleared except the approved entries. The
working resource is read-only and `ProviderSuppressed` configuration is not
a sandbox.

Caller turn and scheduled-command IDs can each be up to 1 KiB. The sidecar
keeps bounded ID histories for the lifetime of the connection and rejects new
IDs at capacity so duplicates remain detectable through close.

## Version Posture

Four separate axes carry qualified-only claims.

| Wire | Exact source tag | Exact SDK points |
| --- | --- | --- |
| `swallowtail-pi-sdk-jsonl-v1` | `swallowtail-pi-sdk-sidecar@<crate version>` | `0.84.2`, `0.84.3`, `0.84.4`, `0.85.0`, `0.85.1`, `0.86.0`, `0.86.1`, `0.87.0`, `0.87.1`, `0.99.0`, `0.99.1`, `0.99.2`, `1.0.0`, `1.0.1`, `1.0.2`, `1.0.3`, `1.0.4` (Research 400), plus the shared points below |
| `swallowtail-pi-sdk-jsonl-v2` | `swallowtail-pi-sdk-sidecar-v2@<crate version>` | Shared points below |

The shared exact SDK points are `1.1.0`, `1.2.0`, `1.3.0`, `1.4.0`, `1.5.0`, `1.5.1`, `1.5.2`, `1.6.0`, `1.6.1`, `1.7.0`, `1.8.0`.
Unlisted points, including gaps and prereleases, are incompatible.
[Research 507](../research/507-pi-sdk-sidecar-1-8-0-qualification.md) records
the shipped source digests and the offline proof for each pairing.

Both wires qualify Node `22.23.2..=22.23.3` on `pi.sdk-sidecar.node`
(Research 396). The prepared facade binds Node `22.23.3` and SDK `1.8.0`.
When upgrading the adapter, provision its matching sidecar asset and prepare
a new plan with the updated source binding. V2 bootstrap checks the source
digest and the identity embedded in the qualified script bytes.

Provision the SDK's published entry point and lock its matching Pi
dependencies. On both wires, SDK `1.1.0` and later require the verified
`@earendil-works` dependency pairing before SDK import. Pin Pi Agent Core,
Pi AI, Pi Codemode, Pi MCP, and Pi TUI to the SDK's exact version. For SDK
`1.1.0` and `1.2.0`, pin Pi Telemetry to `1.8.0`. SDK `1.1.0` also uses
Chord and its Pi Schema dependency at `1.8.0`. Later releases use the SDK
version for the Pi packages they declare. Use the
[resolved dependency ledger](../../crates/swallowtail-adapter-pi/tests/fixtures/pi-sdk-sidecar-1.8.0/identity.json)
to provision the exact package set. A mismatched or missing Pi dependency
rejects bootstrap before any SDK code runs.

Node `22.23.3` carries a version-specific bundled TLS root snapshot (NSS
3.125): the frozen comparison has 145 roots at `22.23.2` and 119 at
`22.23.3`, with 26 prior identities removed or changed. The sidecar keeps
Node's default certificate and hostname verification and adds no CA or TLS
override. This qualifies the runtime's default trust boundary; it does not
claim compatibility for a provider endpoint that depends on a removed root,
custom CA, or system trust store. No provider endpoint was contacted
(Research 396).

## Execution Boundary

The prepared plan binds:

- the selected private wire over one owned sidecar process per attachment
- ambient-host execution with provider configuration sources suppressed by
  construction (in-memory settings, no extensions, skills, prompts, context
  files, themes, aliases, update checks, retry, or catalogue network)
- read-only workspace access and exactly the `read`, `grep`, `find`, and
  `ls` tools
- durable provider-session state preserved on close inside the
  application-provisioned session directory
- one caller-selected provider and model route
- the restrictive prompt, steering, follow-up, configuration, and background
  action bounds from the harness RPC policy

`AmbientHost` is an explicit posture, not containment. The adapter does not
add permission prompts or infer filesystem or process isolation.

Before any provider work the driver verifies the bootstrap response: wire,
behavior revision, SDK package and version, Node version, the exact leased
working directory, provider, model, the read-only tool set, optional
`thinkingLevel` when the prepared plan binds `ReasoningSelection`, and a state
re-check. Every mismatch fails startup before a prompt exists.

V2 also checks the entry-point SHA-256 and source tag before importing the
SDK and returns both to the driver. An incompatible wire or source fails
startup and joins cleanup. V1 uses the existing host-approved source recipe
and v1 identity fields.

V2 accepts up to 2 MiB per command record, counting UTF-8 bytes and LF. A
prompt can carry one PNG of up to 1 MiB with the attachment capability
enabled. The sidecar retains a 1 MiB output record cap and the existing
replay limits. An SDK rejection before prompt preflight returns the typed
`swallowtail.pi.sdk-sidecar.prompt_rejected` failure.

`prepare_pi_sdk_sidecar_session` accepts optional `SessionOptions` carrying
one exact `ReasoningMode` for the qualified row only. Omission uses empty
options and emits no bootstrap `thinkingLevel`.

`PiSdkSidecarPreparedSession::open_session` returns the interactive session
handle with the opaque provider-session reference and the exact Contract 017
restart binding. Export the binding only through
`SessionResumeBinding::export_persisted`; restore requires the current exact
plan, resource, and policy, and failure never falls back to a new session.

`load_session` switches the fresh sidecar to the bound session with the
expected-cwd gate, rejects a substituted session reference, transports the
bounded ordered typed replay (1,024 messages, 4 MiB of content), and becomes
ready only after the replay response and state re-check. A replay item after
that response fails the load before readiness (`replay_incomplete` while the
collector is still armed, `replay_unexpected` after it is taken) and still
joins process, resource, and credential cleanup. `resume_session`
attaches to the same bound session with no replay phase; replay evidence
during resume fails the transport. Close and disconnect preserve the durable
provider state while joining process, resource, and credential work.

`take_callbacks` returns no exchange: the sidecar surface has no UI,
question, or permission callbacks. A turn handle can abort, steer, or queue
a follow-up only while its exact prompt owns the active slot. Completion
expires those controls even if the handle is retained. A stale abort returns
an error and stale scheduling returns a rejected acknowledgement. A dispatched
control holds successor admission while its response is pending. Both sidecars
check the turn identity and keep the slot unavailable while the SDK control is
running. Retry a busy start after the control settles.

Session close issues the sidecar `close` command, joins the process, then
releases the resource and credential leases in contract order.

`PiSdkSidecarDriver::list_models` spawns the sidecar in catalogue-only mode,
reads the bounded configured catalogue from the explicitly constructed
offline runtime, then closes and joins the process. It does not select or
invoke a model.

See the compile-tested
[`prepared_pi_sdk_sidecar` example](../../crates/swallowtail-adapter-pi/examples/prepared_pi_sdk_sidecar.rs).

## Restart, Failures, And Promotion

Load and resume re-derive the provider working directory only from the host
lease resolved for the binding; provider-stored roots and ambient state
cannot replace it. A stale, substituted, malformed, or drifted binding fails
before any provider work. Disconnect invalidates the runtime attachment but
never deletes the durable provider session.

Handle failures through portable classification and retain the exact
`swallowtail.pi.sdk-sidecar.*` diagnostic for support. Do not parse sidecar
records, stderr, SDK state, or provider prose to infer authentication,
retry, terminal, or cleanup truth.

Unsupported capabilities include structured runs, typed question and
permission exchange, structured output, consumer tools,
writes, external search, provider-session catalogue/import, archive,
restore, delete, recovery attachment, and billed cost. Reasoning selection
outside the closed `anthropic` / `claude-opus-4-5` row remains unsupported.
Promotion requires
exact SDK, Node, sidecar, and wire evidence, immutable prepared-plan
binding, bounded fixtures, and route-matrix coverage.

## Deterministic Validation

```sh
effigy format:package swallowtail-adapter-pi
effigy check:current swallowtail-adapter-pi
effigy lint:current swallowtail-adapter-pi
effigy validate:current-pi-sdk-sidecar
effigy validate:current-pi-sdk-sidecar-node
effigy validate:pi-replay-cleanup
```

The `pi-replay-cleanup` proofs occupy an owned tree on the fake host, reap
it on wait, and assert `OwnedTreeEmpty` plus wait/resource/credential order.
Host-local stays `RootOnly`.

Run the sidecar proofs with an approved Node `22.23.2` or `22.23.3` on
`PATH`. They run the actual assets against an owned fake SDK and use no
provider credentials or provider calls.

## Pi SDK Node Bundled TLS Roots

Tom's 2026-10-08 chat answer “approve” to decision
`1e7a9fff-9472-4e5b-93db-250779aa5c8e` accepts Node `22.23.3`'s shipped
bundled TLS-root update as a version-specific provider trust boundary for the
Pi SDK Node axis. Preserve exact `22.23.2`, the approved Pi package, wire and
sidecar-source tuple, host environment and normal certificate/hostname
verification. Do not restore removed roots, inject CAs, disable verification
or change proxy, authentication or network policy.

Before qualification, prove exact root identities/removals and selected Pi
HTTP/TLS trust-source and failure paths through bounded task-owned offline
fixtures, and complete the remaining Node-hop semantic review. No actual
provider endpoint compatibility or live evidence follows from root inventories
or fake fixtures. Custom/system trust needs, affected required endpoints,
further authority or public-contract narrowing return for a separate ruling.
No real credentials, provider traffic, installation, host mutation or tag
approval is included. This axis belongs to the separate currentness minor;
Claude's Node proof does not qualify Pi's provider-HTTP trust path.

## Pi Sidecar Replay Failure And Cleanup Repair

Tom answered “Approve” on 2026-10-09 to decision
`21daeebe-1d60-4dfe-8f5b-7bac5c6ab685`, authorizing a bounded repair of the
recurring late-replay load failure and cleanup hang.

A `replay_item` after the `session_replay` response is a protocol failure.
The pump may still hold the armed collector (`replay_incomplete` count
mismatch) or the load path may already have taken it (`replay_unexpected`).
Pump shutdown and command registration share the pending lock, so a later
`state` command cannot register after that drain and wait for a pump that
will never answer. Fake-child controls force both orderings without a sleep
race. Load returns no handle; process, resource, and credential cleanup still
join. The fake host occupies its exact owned tree on start; wait reaps that
tree and attests `OwnedTreeEmpty`. Proofs assert that empty tree and
attestation, not only wait/resource/credential order. Host-local remains
`RootOnly`; real-host cleanup classification is unchanged.

Raising CI timeouts, skipping the failing test, weakening assertions or
waiting for lower machine load does not establish correctness. Keep provider
versions, compatibility claims, public API, permissions and lifecycle
promises unchanged. Any required change to those boundaries returns for a
separate ruling. No vendor execution, live provider work, credentials,
installation, host mutation or release authority is included.
