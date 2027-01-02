# 033 Harness Configuration Posture

Status: active
Owner: Tom
Updated: 2027-01-02

## Purpose

Bind the configuration authority visible to one harness operation. Keep that
authority separate from process isolation, credentials, retained provider
state, working resources, and consumer policy.

## Postures

`HarnessConfigurationPosture` is operation-shape neutral across harness
structured runs and interactive sessions:

- `Ambient` — the consumer explicitly accepts the harness configuration sources
  ordinarily visible under the selected host invocation
- `ProviderSuppressed` — the selected driver and exact interface-version
  segment suppress provider configuration sources through a qualified
  invocation
- `HostScoped` — the harness sees only configuration supplied through a
  separately bound host lease

No posture grants configuration-file discovery, parsing, mutation, migration,
installation, or deletion authority. `Ambient` does not prove that any
configuration source exists. `ProviderSuppressed` does not claim suppression
of credentials or provider runtime state. `HostScoped` does not authorize an
adapter to create a temporary home or copy ambient files.

Contract 058 may observe global or project skills resolved by the harness
under the selected posture. That exact harness result does not grant the
adapter direct configuration or filesystem enumeration authority.

## Exact Binding

A migrated harness route binds one posture in its configured instance and
requires the same posture for each operation. The immutable preflight plan
retains that binding. The runtime request policy must agree exactly before any
provider or host effect.

A Contract 037 provider-specific profile may bind the posture fixed by its
selected qualified driver and derive the matching runtime request echo. The
expanded posture remains inspectable before effects. This does not choose a
different posture, infer ambient agreement, or add configuration authority.

An absent posture means the route has not migrated to this contract. It is not
an alias for `Ambient`. New and migrated harness routes bind a posture
explicitly. Direct-model inference cannot declare one.

There is no fallback between postures. Failure to realize
`ProviderSuppressed` or `HostScoped` rejects the operation; it never retries
with ambient configuration.

## Provider-Suppressed Evidence

`ProviderSuppressed` is valid only when the selected driver has qualified the
exact interface-version point or behavior segment and exact invocation that
suppresses provider configuration. A command name, installation method,
platform, clean test machine, or lack of observed customization is
insufficient.

The configured-instance posture records the qualified result. Provider-specific
flags, environment handling, and configuration-source vocabulary remain
adapter-private. Version dispatch remains governed by Contract 029.

## Host-Scoped Lease Gate

`HostScoped` requires a separate opaque, operation-scoped host configuration
lease and a capability-scoped host service. The lease must bind the execution
host and operation scope, expose no raw host path or secret, and define joined
cleanup independently from credential and working-resource leases.

The current runtime has no such lease or host service. Pure preflight therefore
rejects `HostScoped`, even when instance and requirement records agree. A later
contract may activate the posture by defining that port and its lifecycle.

## Trusted Machine Policy And Isolated Project Context — 2027-01-02

Operator ruling by Tom, 2027-01-02. This records an approved design. It adds
no posture, API, route opt-in, default change or availability claim.

The host explicitly trusts the user's Claude installation, machine and
independently administered policy. Administrator hooks and independently
managed policy stay active and may act beyond editor approvals. The adapter
must not suppress or work around administrator policy. No trusted-machine
selection makes a global no-write or sandbox claim. The host must disclose
that limit transparently and refuse the operation when the caller requires
stronger guarantees.

Project material is separate from that machine trust. A future passive
project context must not silently include project-originated effects,
repository hooks or settings, or user or local settings sources. Its
testable boundary is:

- the context lives outside Git and has separate typed checkout authority;
- an immutable revision and digest binds each session and turn;
- inputs are host-chosen passive instructions and skills only, with no
  executable inputs;
- effects reach the checkout only through canonical approved registered
  reads and edits;
- no grant survives a revision or turn (no stale grants), and there is no
  silent refresh or migration from an old canonical working directory.

`Ambient` remains the current trusted-project posture. The future context is
not a new value of `HarnessConfigurationPosture`, adds no API, and does not
widen to a CLI route, automatic reference preloading, product UI or an opt-in
implementation. [Contract 044](044-observable-agent-activity-and-disclosure.md)
keeps activity observation distinct from a write outcome, and
[Contract 063](063-registered-tool-operation-bridge.md) keeps registered
admission, resume and dispatch truth unchanged. Any revocation-based
registered resume investigation must demonstrate effective retirement
independently of tree evidence, and Stop intent must stay distinct from
write outcome.

**Still shipped.** The prepared `claude-agent.sdk` route keeps its current
postures, defaults, raw conflict and evidence: `with_trusted_project()`
selects `Ambient` for project sources, a registered-only profile still fails
with the raw
`swallowtail.claude-agent.sdk.profile.registered_only_trusted_project_conflict`,
and no production context API exists. Route-specific design, shipped
restriction, resumption and interrupt decisions and remaining evidence live
in [the trusted workspace operations record](../operations/claude-agent-sdk-trusted-workspace.md#machine-trust-and-isolated-project-boundary--2027-01-02).

## Independent Boundaries

Configuration posture does not imply or satisfy:

- `AmbientHost`, provider-enforced, or host-enforced process isolation
- delegated, API-key, OAuth, or other credential authority
- temporary or durable provider transcript retention
- provider-managed recovery or resume
- filesystem working-resource access
- network, search, approval, or tool policy

Those records remain independently bound and validated. In particular,
provider-suppressed configuration may still use an ambient credential store or
durable provider state when separate contracts permit them.

## Conformance

Provider-neutral fixtures prove:

- exact ambient and provider-suppressed agreement for structured-run and
  long-lived harness operation shapes
- configured-instance and operation-requirement mismatch rejects before effects
- direct inference rejects a harness configuration posture
- host-scoped configuration rejects until its lease boundary exists
- request policy cannot omit or change the preflight-bound posture
- changing configuration posture makes an immutable plan stale
- configuration, isolation, credential, and retention records remain
  independently selectable

Provider adapter fixtures additionally prove the exact invocation and
interface-version segment behind every `ProviderSuppressed` claim.

## Exclusions

This contract does not standardize provider configuration schemas, file names,
environment variables, discovery order, credential stores, transcript paths,
temporary homes, containers, or consumer routing policy. It grants no
workspace-write, provider fallback, or secret-copy authority.
