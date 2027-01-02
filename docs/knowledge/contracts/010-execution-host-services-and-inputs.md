# 010 Execution Host Services and Inputs

Status: active
Owner: Tom
Updated: 2026-09-03

## Purpose

Define capability-scoped host authority for tasks, time, processes, networks,
credentials, working resources, durable stores, attachments, schemas, events,
and diagnostics.

## Service Registration

The execution host registers object-safe services by stable service kind. One
service set carries the stable execution-host id that owns every registered
service. Drivers declare required kinds per role. Preflight rejects missing
services, and execution rejects a service set from a different host before
using it.

There is no mandatory god trait requiring every host to support process,
network, credential, or filesystem operations. A typed service set or registry
may carry optional service trait objects while preserving static service kinds
for preflight.

## Task And Time Services

The task service owns scoped async and blocking work and joins all child tasks.
The time service provides monotonic time and deadline observation. A
`wait_until` future resolves to a `DeadlineObservation`; it does not request
cancellation or choose a terminal outcome. Wall-clock time may annotate safe
records but never controls timeout correctness.

Ordinary scoped-task ownership remains joined: `spawn` returns a `JoinedTask`,
explicit `join` observes its completion, and a concrete host may retain
join-on-drop ownership. A caller-bound operation that reaches its deadline
while such a task is unfinished must not drop or synchronously join the handle
on the caller path.

Before a route starts work that may need that return path, the exact selected
task service grants one operation-scoped reap reservation, or an equivalent
atomic capability with the same guarantees. The grant is bound to one exact
execution host and `ScopeId` and reserves the capacity and lifecycle authority
needed to accept one later unfinished task. It is acquired before provider
work and before credentials, working resources, processes, or tasks are
acquired or started. Unsupported hosts, closed reservation admission, and
unavailable capacity reject at this point with no such effect.

Before its work is polled, the grant is bound atomically to one new task by an
additive reapable-task start operation, or by an equivalent combined reserve-
and-start operation. Once bound, reserved capacity cannot be released
independently from that task. Ordinary completion and join release it; accepted
relinquishment transfers it with the task. A reservation that was never bound
may be released without starting work.

Starting join on a reservation-backed task transfers the worker into
cancellation-safe host ownership before returning its observation future.
Dropping that future before polling or after a pending poll may abandon the
observation, but it cannot discard the live worker or release the shutdown
barrier. The host still joins or reaps the worker and settles the reservation.
Moving both worker and reservation only into a lazy join future is detached
execution when that future is cancelled. Ordinary unreserved join and concrete
join-on-drop behavior remain unchanged.

A service-kind check or boolean `supports_reap`-style probe is explicitly
insufficient. Host shutdown or capacity exhaustion can race the gap between a
probe and a later transfer. Only the held reservation, or an atomic
reserve-and-start operation with equivalent ownership, authorizes a route whose
caller may return before task completion.

`ScopedTaskService::relinquish` is the narrow ownership-transfer seam for the
reserved case. It accepts only an unfinished reservation-backed task created
under the same exact `ScopeId`, execution host, and owning task lifecycle.
Independent compositions with the same execution-host ID have separate
authority. Success clears the caller's task slot only after the host has
accepted autonomous ownership and returns
`TaskRelinquishOutcome::AcceptedForReap`. The outcome means neither finished
nor joined. The host must reap the task after it finishes without a second
adapter call or adapter-global parking. A valid reserved exact-host/exact-scope
transfer cannot fail because shutdown began, capacity was consumed elsewhere,
or the host lifecycle advanced after the grant. Wrong-host, wrong-scope,
already-finished, repeated, forged, or released reservations fail closed and
leave ordinary task ownership with the caller.

The concrete selected-host composition retains and supervises accepted work and
its reapers through an outer lifecycle owner. Shutdown first stops new
reservations, then waits for every issued reservation to be released unused or
settled and for every accepted task to finish, then joins all retained reapers
outside the task tree. Task-service clones carry only weak reservation and
handoff authority and never join reapers on drop; discarding a reaper handle is
detached execution, not host ownership.

Relinquishment preserves the caller deadline; it is never cleanup-completion
evidence. An adapter may use it only to record that the selected host took
back ownership. It cannot derive `CleanupOutcome::Clean`, a joined task, or a
completed provider/session cleanup stage from acceptance for reap.

An unused reservation that was never bound to a task is released explicitly or
by its non-blocking drop path. Release does not join a task. A bound reservation
cannot be dropped away from its task. Ordinary `spawn`, explicit `join`, and
concrete join-on-drop behavior remain unchanged; the reserved path is additive
and cannot silently make every task detachable.

A concrete host composition may derive a deadline from its monotonic clock and
one caller-supplied duration. The caller still decides whether a deadline
exists and selects the duration. The host owns conversion into its monotonic
tick representation and saturates overflow at the latest representable
instant. This convenience supplies no default timeout and observes no deadline.

## Caller-Bounded Interactive Cleanup

Every public `InteractiveSessionHandle::close` consumes one
`SessionCleanupRequest` and the exact `HostServices` set for that session. The
request carries one absolute caller-selected `Deadline`; it carries no
duration, default timeout, provider setting, or ambient-clock authority.

The close boundary covers the whole remaining session lifecycle: active-turn
interruption, provider-native close, required escalation, pump and task joins,
resource release, and credential release. A stage cannot select a later
deadline or keep the public close future pending after the shared boundary.
Post-open abort and cleanup after turn expiry use the same rule.

Pi RPC and Pi SDK sidecar give graceful process shutdown up to 500 ms,
capped at half the time remaining to the caller's deadline. That leaves time
for force-stop, process reaping, and lease release if graceful shutdown
expires.

The runtime validates the execution-host identity and requires that host's
time service before polling cleanup. It observes host time before cleanup and
again before accepting a ready cleanup result. Missing or cross-host time, an
already elapsed deadline, or expiry while cleanup is pending returns an
honest failed cleanup outcome and drops the remaining cleanup future. Expiry
is never reported as clean. Duration-to-tick conversion, when wanted, remains
the caller's host-time operation described above.

Contract 037 permits a host crate to compose these services through one
inspectable per-host builder or result. Composition retains one exact host id,
registers only explicitly supplied services, and owns joined task work. It is
not a global executor and grants no service, process, network, credential, or
resource authority by default.

## Operation Policy

`OperationPolicy` keeps provider-side access separate from route transport:

- `ExternalNetworkPolicy::Denied` or `HostApproved`
- `ExternalSearchPolicy::Disabled` or `Enabled`
- an optional exact `ReasoningMode`

External search cannot be enabled while provider-side external network access
is denied. Host-approved means the selected execution host may apply its own
network policy; it is not unrestricted network authority. Transport access to
a selected hosted API endpoint does not enable provider tools or web search.
Catalog defaults never silently fill operation policy.

## Process Service

The process service may:

- resolve a host-approved executable reference
- run one Contract 032 target-aware installed-executable version probe without
  ambient search
- spawn with approved arguments, environment references, working resources,
  stdio, and limits
- exchange bounded stdin, stdout, and stderr
- request graceful stop, force-stop owned children, and wait for exit
- report root exit and, where a concrete mechanism proves it, owned-tree
  completion
- report cleanup state

The local host publishes process wait and output state before waking callers,
and releases the corresponding lock before invoking the wakers. An executor
can poll the same handle inline from its wake callback. Every local `wait`
returns the first published result, including after a later stop. The testkit
scripted handle follows the same latch once a result is published.

If either output reader fails to start after the root spawns,
`ProcessService::start` returns `swallowtail.local_process.reader_start_failed`.
If both readers start and the supervisor thread fails to start, it returns
`swallowtail.local_process.supervisor_start_failed`. In both cases the host
cancels started readers, attempts to terminate and reap the process using its
ownership anchor, and joins every started reader before returning the failure.
`RuntimeFailure::cleanup` carries `Clean` when those actions succeed, or
`Failed` with the first safe cleanup diagnostic. The primary diagnostic still
identifies the startup stage.

Process completion evidence separates two facts. Root exit reports whether the
one spawned root process ended and with which platform code. Owned-tree
completion reports whether the host observed that no member of its exact owned
descendant tree remains. A host reports the attested state only from a
concrete mechanism that made that observation. Exit code, a graceful stop
request, a successful force-stop request, and a successful nearest-child wait
are never that observation, and no host infers it from a platform name. A bare
process-group number, an inherited descriptor's end-of-file, and an ancestry
walk are each insufficient: a descendant escapes them by calling `setsid`, by
closing or not inheriting the descriptor while alive, or by being reparented
after its intermediate parent exits. A sound observation needs a mechanism whose
owned-tree identity a descendant cannot leave by any of those, with exclusive
host ownership and denied migration out of the owned set. A host whose mechanism
cannot observe emptiness reports root-only evidence. Root-only evidence is
honest, not a failure, and does not weaken that host's enrollment, termination,
or cleanup authority.

By default on macOS the private process-group owner starts with only standard input,
output, and error connected to `/dev/null`. A spawn-time descriptor allowlist
keeps the owner from retaining an inheritable host lock. The allowlist
applies to the owner. Approved payloads use their existing launch path.

The live owner anchors process-group signals while the host supervises the
operation. The host keeps the owner unreaped until group signalling is done
and reaps it before publishing successful process exit. Handle drop requests
asynchronous cleanup. If the host exits before its supervisor completes
cleanup, the default macOS owner, payload root, and same-group descendants can
remain running after the host exits successfully or is killed. Descriptor
isolation limits which resources the owner can retain in that case.

On 1 January 2027 Tom approved the opt-in macOS parent-aware owner following
#521. Swallowtail supplies its source. The host selects the bundled,
SHA-256-pinned executable under its own custody. A selected launch refuses
on missing or changed custody, failed spawn, or failed readiness. The host
keeps exclusive wait and reap ownership of both direct children.

The owner establishes its own group and binds a private Darwin process-exit
notification to its actual parent before reporting readiness. The readiness
channel is bounded and carries no payload data or signal targets. Parent
liveness has no writer for another process to inherit. The host admits the
root through synchronous Darwin spawn after readiness, using an absolute
approved program on macOS 10.15 or later. Rust 1.97.1 and 1.100.0 use this
spawn path for the selected command, including the Darwin working-directory
action. On parent exit the live owner signals its own group. If the owner dies
first, the live host reports failed ownership and attempts cleanup with the
unreaped group anchor and its direct root handle. The host still reports
root-only evidence when it observes root
exit. Escaped descendants and simultaneous loss of the host and owner are
outside this cleanup guarantee.

Executable selection and host approval may occur before installed discovery.
That host action produces one opaque approved target. It does not change
Contract 032: the discovery role receives one target and performs no ambient
search or fallback.

One executable reference may resolve to either one native program or one
host-private launch recipe. A launch recipe contains:

- one exact interpreter or native program
- bounded immutable prefix arguments, such as one exact script path
- optional bounded bootstrap environment owned by the execution host

The host appends driver-supplied process arguments after the immutable prefix.
It clears ambient environment, applies bootstrap values first, then applies
explicit environment references carried by the process request. The composed
argument vector remains subject to the same host limits as a native launch.
Bootstrap environment is only launcher authority. It cannot carry credentials,
provider configuration, model selection, working-resource authority, or
consumer prompt content.

The recipe remains behind the opaque executable reference. Stable records,
default formatting, events, and diagnostics expose no program, script path,
prefix argument, or bootstrap value. A process host does not invoke a shell,
search `PATH` at execution time, infer a provider-specific launcher inside an
adapter, or substitute another recipe after a request begins. Native execution
is the zero-prefix, empty-bootstrap case.

For the separately guarded Claude Agent ACP launch, Tom's 2026-11-13
decision `fdd2eb69-e5c7-4743-bde5-fd5be30f7c1f` v2 selects explicit trusted
execution-host runtime custody. The host selects and verifies the exact
interpreter and owns its custody through spawn; the trust boundary excludes
hostile same-user replacement. A path hash followed by path-based spawn is
not an OS-enforced verified-execution guarantee. This ruling does not extend
other host or SDK claims.

Tom's same-day decision `d0a0761f-3c47-4cf2-b198-242d232b20cc` v2
requires support for the installed compatible Node. The ACP invocation requires
Node>=22 and synchronous module hooks, checked before captured entry effects;
22.23.2 is retained reference evidence, not a consumer prerequisite. The host
pins the actual executable and complete non-system loader closure per
invocation. A changed identity needs fresh host admission and route proof;
this supplies no standalone SDK/Node compatibility claim.

`LocalRuntimeTrust` names the users and groups whose updates the host controls.
The default rejects group-writable files and ancestors. Explicit installed
runtime capture may admit group writes only for named trusted groups; it still
rejects other-writable files and untrusted owners/groups (root-owned sticky
ancestors remain bounded exceptions). The Darwin component host trusts root,
the fixture-owning execution user and the administrator group80, whose members
must coordinate updates with the host. This is a host operating precondition,
not an advisory lock that prevents package-manager updates. Admission records
file/ancestor identity, source digests and principals, rechecks the complete
closure before spawn and serializes revocation with spawn. Dependency drift,
replacement, permission/ancestor changes or revocation refuse. Host-controlled
principals must preserve custody across the remaining path-spawn interval;
The host also owns loader-alias resolution and system-loader custody; canonical
file pins do not lock package-manager symlinks or the OS loader. No OS
verified-execution or hostile-same-user resistance is claimed.

A local checked Node registration is host policy, not caller attestation. It
binds one opaque checked reference and executable to a captured recipe, the
host's independently approved compound fingerprint, exact allowed argument
vectors and a revocable runtime pin. Preflight and start verify the same
registration; start serializes revocation with spawn. It rechecks before any
graph bootstrap bytes and holds registration plus runtime/native/helper custody
while writing the final admission byte. No synchronous guard crosses an await;
a refusal stops and joins the spawned child before returning. Unknown references,
different targets, prefixes, startup controls, fingerprints or revoked custody
refuse before spawn, without stock fallback. External `OPENSSL_` startup
configuration/module controls are rejected alongside `NODE_`, `LD_` and
`DYLD_` controls. The fixed Node prefix selects `--openssl-config=/dev/null`
before runtime startup, preventing compiled-in default OpenSSL configuration
from loading external modules before the guard. Registration does not qualify a
vendor graph. The host must independently approve the ACP factory's exact
selected dependency/native edges and compound policy before registration.

The guarded ACP factory accepts only packaged per-hop source/format/import
manifests, a host-admitted compatible installed Node and the matching held SDK
native executable. It captures the complete statically linked closure,
including modules linked before ACP v1 negotiation, and explicitly binds the
wrapper's SDK-root `createRequire`. JavaScript and JSON load from captured
bytes. The module facade resolves only admitted captured/native/builtin edges;
Node22's unhooked `createRequire().resolve()` is not used. The child-process facade
permits only the pinned native path, rejects shells and unsafe startup controls,
and rechecks the native source identity before invoking it. Worker realms,
addons and string code are not implicitly admitted. Unclassified source or
edges refuse; there is no stock fallback.

The Darwin idle-component owner additionally compares an approved Rust custody
identity and launch-policy revision digest, rather than treating its own JSON hash or
compound fingerprint as outside approval. Principals come from the host-owned
record; the fake host resolves the macOS `admin` group (gid80 on the proved host).
The policy revision tag is distinct from confinement. Original mode also
requires the approved exact normalized Seatbelt template digest before spawn;
only the fresh owned scratch-root literal is substituted. The wrapper records
the actual generated profile bytes and their digest, plus that template digest,
so the confinement can be reconstructed. Other platforms refuse component execution. The existing local process-group
owner requires the pinned root-owned `/bin/sleep`: the component's process-exec
allowlist contains only that helper, selected Node and the initial owned Rust
executable. Libraries are read/map-only. The inherited policy deliberately permits the idle
class to exec `/bin/sleep`; this is not a hostile-JavaScript sandbox. Readable `/bin/echo` must fail an exec
canary; file and network canaries remain independent.

The selected Darwin component launches Node by absolute Mach-O path. Its
command configures a process group and leaves pre-exec hooks, uid, gid,
supplementary groups, root directory, session and working directory at their
defaults. The retained Rust 1.97.1 standard-library source shows synchronous
`posix_spawnp` for that command, with nonzero errors propagated. The
process-group owner is started separately by synchronous `posix_spawn` on
macOS. The retained profile already permits the owner's exact `/bin/sleep`
executable and the read-write `/dev/null` open used for its stdio. The host
coordinates runtime, loader and helper custody through bootstrap admission.
The Node spawn-path claim rests on the Rust source for the selected build.

The idle guard patch is appended after module evaluation. It does not intercept
arbitrary original top-level effects. Component admission pins the audited
constant/function prefix, bounded intrinsic Set allocation and full class
source, rejects static/computed members, and executes no original ACP entry or
SDK. Output describes the admitted graph and held runtime digest; proof-like
constant qualification/native-execution flags are not used as evidence.

The ACP guarded factory now consumes exact per-hop manifests, including
caller-specific ESM/CommonJS/JSON resolution, native resolver edges and the
session-index `ps` helper. The helper binds a root-owned exact system binary
and only the upstream bounded PID/start-time query. Other child programs,
worker realms, hook replacement, native addons and dynamic string code refuse.
These controls constrain reviewed sources under the trusted-host boundary;
they do not promise a general JavaScript security sandbox. Runtime/native
custody must remain stable for active uses; revocation prevents future launch
and never replaces cancellation and joined cleanup of an active process.

The host maintains runtime and native custody for the admitted invocation,
including later native spawns. Pins and pre-spawn hashes detect observed
replacement; the trusted host prevents races between checks and path-based
spawn. Revocation fences new checked starts; already admitted processes retain
their owned lifecycle and joined cleanup. These rules do not establish a
general JavaScript sandbox or authorize original-artifact execution. Exact
route proof remains a separate qualification gate.

Runtime custody includes the host-selected executable and explicitly pinned
non-system interpreter dependencies. The host owns their complete selection
and stable custody, including system-loader dependencies; file hashes cannot
discover that closure. The pin rechecks files and ancestor metadata through
spawn. This relies on the trusted host maintaining custody and does not
protect against hostile same-user replacement. Captured JavaScript is loaded
from verified retained bytes, independently of later source-path replacement.

Renderer or remote-client data cannot establish authority by naming an
executable path, environment variable, or working directory. Process output is
not a safe diagnostic until normalized and redacted.

Drivers may write opaque operation content to bounded stdin. Executables,
environment, and working directories remain host-owned references. Default
formatting must not expose argument, environment, stdin, stdout, or stderr
bodies.

Long-lived process drivers may concurrently read framed output and write
correlated requests through one shared process handle. The driver owns framing,
correlation, and protocol state; the host retains process ownership, I/O
bounds, and stop authority.

## Network Service

The network service resolves host-approved endpoint references and policy for
destination, proxy, TLS, connection timeout, and execution-host placement.

Swallowtail does not force SDKs and provider clients through one lowest-common
denominator byte transport. A driver may own its protocol client internally,
but it must use approved instance configuration, remain cancellable through the
common lifecycle, and expose safe normalized diagnostics.

Contract 014 makes authorization operation-scoped and audience-bound and
requires one redacted driver-usable endpoint value. Route transport remains
separate from provider-side network and search policy.

## Credential Service

Public records use opaque credential references. The credential service may
return:

- a scoped secret lease bound to one endpoint audience
- delegated authentication owned by a harness, SDK, cloud environment, or
  credential helper
- a supported sign-in action requiring host and operator authorization

Secret leases are non-serializable, redacted in `Debug` and `Display`, scoped
to the operation or instance, and released during cleanup. Drivers cannot scan
unrelated credential stores or replay credentials across endpoint audiences.

Contract 014 requires exact operation-scope and audience binding plus an
explicit awaited release boundary. Delegated harness authentication still
exposes no secret.

## Interactive Sign-In Ports

Contract 057 sign-in loops require optional host service kinds that do not
collapse into Credential, Process, or Network:

- open a host-approved URL
- bind a loopback callback for one sign-in operation
- display a device code

Spawning an approved login helper stays process authority. These ports never
return secret bytes to portable records, never embed a browser or keychain,
and never start sign-in by being registered. A loop that needs a missing port
fails closed.

## Working Resources

Consumers identify product resources. The host resolves them into scoped
read/write capabilities on the execution host. Public requests do not carry
arbitrary paths. Resolution receives the owning operation scope.

The working-resource service may also create a temporary resource for one
operation. For consumer and temporary resources, a `ResourceLease` records
access, representation, and cleanup authority:

- a resolved consumer resource has `Consumer` cleanup authority and must not
  be deleted by Swallowtail
- a host-created temporary resource has `OperationScope` cleanup authority and
  is released only after provider/process cleanup

Host-owned durable stores use the separate lifecycle below.

Every resource lease records its owning scope. `WorkingResourceService::release`
is the explicit awaited cleanup boundary: consumer-owned leases return
`NotApplicable`; operation-scoped leases remove only material owned by the same
host and scope. The local host checks the lease issuer before cleanup.

Temporary resource creation validates that it can issue the requested
representation before registering the resource. Failure to issue the lease
cleans up any temporary material created for the attempt.

Driver requests for working-resource representation and access mode participate
in preflight. A write-capable harness cannot run against a read-only resource
capability without an explicit failure.

Contract 015 adds a distinct `WorkingResourceIo` service for bidirectional
protocols whose agent calls back into the client filesystem. The resource
service and callback port share an opaque lease issuer. Distinct host
instances have distinct issuers even when they approve the same reference.
The port rejects foreign and unbound leases before resolving a path or
performing I/O, then checks scope, access, representation and traversal.
The read bound applies to the full file before line selection. The local
host consumes at most the requested byte count plus one byte to detect
overflow. Adapters need the callback port as well as a lease to perform
host-mediated I/O.

Contract 017 extends that port with bounded text replacement under an exact
`ReadWrite` filesystem lease. Callback mediation does not approve a provider
tool or contain other process filesystem paths. A driver whose harness can
bypass the callback requires separately preflight-bound and tested provider or
execution-host containment before claiming bounded filesystem access.

### Host-owned durable stores

An optional `DurableStoreService` opens storage for an approved configured
instance. It returns an opaque store ID and an opaque generation. Both
survive host process restart while the generation exists. Authorized
deletion retires that generation. Provisioning after deletion preserves the
store ID and issues a new generation. An identity alone grants no custody,
filesystem path, or deletion authority.

Start verifies the exact generation and acquires exclusive custody as part
of the approved process launch. The host retains custody until it observes
root exit. A stop acknowledgment, cancelled wait or dropped handle cannot
release custody early. Release preserves the generation and its contents.
Another host may obtain custody only after it can prove the predecessor has
exited. An active or potentially live predecessor reports `InUse`. An
unverifiable launch reports `CustodyUnverified`.

The host control plane distributes `DurableStoreDeletionService` separately
from the execution registry. Each deletion requires explicit authority for
the exact instance and generation and checks for idle custody under the
same exclusion used at launch. An interrupted deletion keeps the generation
unavailable for launches until an authorized retry finishes. An old
generation cannot delete its replacement.

The local implementation supports Unix on a private host-controlled local
filesystem. The host grants a configured instance's exact approved
executable a generation-specific `HOME` while preserving its separately
approved working directory. A per-instance OS advisory lock serializes
access. The host records launch intent before spawning and records the
root PID before handing back a handle. The supervisor clears custody after
observed exit. After restart in the same PID namespace, a signal-zero probe
establishes that a recorded PID is absent. A live or reused PID blocks
conservatively. An interruption between recording intent and recording the
PID leaves custody unverified. These checks cover the launched root.
Approval requires a launch whose store use ends with that root. The store
root, its metadata, and its lock must stay under trusted host custody.
Windows support is parked under lead 17518642.

## Attachments

A portable attachment contains safe metadata and an opaque host reference:

- media type
- optional display name
- declared role
- known length when available
- optional digest

The attachment service may materialize an approved stream, bounded bytes,
temporary file, or provider upload according to driver capability. Raw client
paths and arbitrary URLs are not portable attachment references. Requests are
bound to an operation scope.

For file-oriented drivers, `materialize_file` accepts the safe attachment
descriptor and returns an `AttachmentFileLease`. The lease exposes one
host-authorized `MaterializedFileRef` through an explicit driver accessor,
redacts it from formatting, and fixes cleanup authority to `OperationScope`.
`AttachmentService::release_file` is awaited after provider/process work and
must finish removal before returning `Clean`.

The runtime's bounded inline reader and file-lease materialization helpers
(`materialize_attachment_file`, `materialize_schema_file`) reserve reap custody
before asking the host to materialize a file. The host task keeps the lease
through blocking reads, process startup, execution, and awaited release.
Dropping preparation, startup, the last returned handle, or a pending release
hands remaining work to the selected host under the original scope. A handoff
records ownership transfer, with cleanup still pending.

Count, size, media, representation, and transport limits participate in
preflight. Temporary materialization and uploads belong to the operation scope
and clean up after provider/process work.

For attachment and schema file materialization, ownership transfers when the
lease is returned. The host settles provisional files if the pending
materialization is dropped at a deadline.

## Schemas And Results

A structured-output request carries a bounded schema document or opaque schema
reference plus media type, dialect, and optional digest. Drivers declare
accepted dialects and transport limits. `SchemaService::materialize_file`
resolves either document form within the owning scope and returns a redacted
operation-scoped `SchemaFileLease` usable by a file-oriented driver.
`SchemaService::release_file` provides the matching awaited cleanup boundary.
Hosts reject release attempts for material they do not own or for a different
operation scope.

Swallowtail owns transport compatibility and result media preservation. The
consumer owns schema meaning, validation, repair, ranking, and acceptance. An
optional validation helper may be composed later but is not implicit runtime
success.

## Event And Diagnostic Services

The runtime supplies an operation-scoped event-emission port to adapters and
exposes a bounded stream on the operation handle. There is no global event
callback.

Provider normalization and default redaction occur before common event
delivery. A host diagnostic observer may receive restricted internal details
under explicit policy. Raw provider payloads, prompts, outputs, stderr, tokens,
secret values, credential-store paths, and sensitive host paths never enter
public events or default formatting.

`DiagnosticObserver` is optional host registration. When present, adapters and
runtime helpers may emit:

- `Diagnostic` records that carry safe public fields plus optional restricted
  `internal_detail`
- structured `DebugObservation` records governed by Contract 053

When absent, emission is a no-op. Observer registration is never required for
ordinary preparation or execution. Observer sink failure must not alter
lifecycle, classification, cleanup, or route selection. Contract 053 owns the
observation vocabulary, bounds, redaction, and non-interference rules.

## Extensions And Fallback

Host-service and input extensions use stable namespaces and cannot weaken
authority, ownership, access audience, redaction, cancellation, or cleanup.

Contract 059 adds one optional stable watcher service kind. It owns only
turn-scoped watcher requests accepted under host policy, bounded status and
summary output, model and operator stop, deadline propagation, and joined
cleanup. Registration alone starts nothing and grants no arbitrary process or
PID authority. A process-backed watcher may use the ordinary process service
when the host binds its root handle and available process-tree cleanup before
publishing watcher identity, retains stop authority, and joins process and
supervision work before turn completion. This is lifecycle ownership, not a
security-containment claim. Deliberately detached or daemonized work is outside
the watcher contract and must not be approved as a watcher operation.

Contract 060 adds a separate optional stable watcher-bridge service kind. It
opens one operation-scoped, provider-neutral listener lease bound to the exact
execution host, runtime operation, turn, and registered watcher service.
Registration binds nothing. Endpoint and authentication material are
driver-only, non-serializable, and redacted. The bridge carries only the
bounded reserved watcher protocol and completion query, freezes admission
before successful completion, and joins listener and dispatch work before
releasing private material. It cannot reuse the sign-in loopback callback,
network service, serving-endpoint publication, or watcher registration as
listener authority.

No host service performs route fallback. Consumers explicitly authorize any
change of execution layer, credential mechanism, entitlement, endpoint,
billing, support authority, privacy posture, ownership, or topology.

## Acceptance

- caller-bounded relinquishment returns after exact-host/scope acceptance,
  without waiting for unfinished task completion
- unsupported or closing hosts reject the reservation before credential,
  resource, process, provider, or task work
- a held reservation makes later exact-host/scope relinquishment immune to
  shutdown and capacity races; a boolean capability probe does not
- the reservation binds to one task before its work is polled and cannot be
  released independently while that task remains live
- wrong-host, wrong-scope, finished, repeated, forged, and released-reservation
  relinquishment retain ordinary caller ownership; accepted-for-reap never
  means joined
- selected-host shutdown stops reservation admission, waits existing
  reservations and accepted tasks, then joins every retained reaper outside
  the task tree even when a worker captures a task-service clone
- ordinary spawn, explicit join, and join-on-drop behavior remain unchanged
- a hosted API driver executes without process service
- a one-shot CLI fails preflight without process service
- delegated harness authentication does not require secret extraction
- interactive sign-in ports do not embed a browser, keychain, or secret
- a 057 sign-in loop fails closed when a required port is missing
- raw paths and secrets are absent from portable requests and diagnostics
- native and interpreted launches both clear ambient environment
- immutable launcher prefix arguments participate in host argument limits
- launcher recipes expose no program, path, prefix, or bootstrap value
- attachment and temporary-resource cleanup remains operation-scoped
- consumer-resource cleanup remains consumer-owned
- materialized host paths remain redacted and are available only through
  explicit driver accessors on scoped leases
- structured-output transport does not imply consumer validation
- service extensions cannot bypass host authority
