# Repository Authority Map

Status: active
Owner: Tom
Updated: 2026-12-07

## Ownership

| Repository | Owns | Does not own |
| --- | --- | --- |
| Swallowtail | Portable adapter contracts, runtime mechanisms, provider integrations, conformance fixtures | Consumer prompts, tools, workflows, product persistence |
| Bovine Desktop (acowtancy) | Agent prompts, tool schemas and policy, permission UX, sessions, product state | Shared Codex and Claude Agent SDK connector mechanics |
| Soundcheck | Plugin taxonomy, tagging prompts and schemas, review workflow, product state | Shared Codex/process connector mechanics |
| Longhorn | `agent-control` MCP server, tool dispatch and validation | Swallowtail's registered-tool operation bridge |
| Nucleus | Swallowtail's plan, lanes and tasks | Nothing in Swallowtail's runtime; no dependency |
| Monkey | Local model execution and model-serving behavior | Swallowtail's cross-provider contract vocabulary; no dependency |

## Evidence Flow

Consumer code is source evidence ([current
consumers](consumer-runtime-evidence.md#current-consumers)). Findings must be
promoted into Swallowtail specs, contracts, architecture, or logs before they
become Swallowtail decisions.

## Dependency Direction

- Consumers depend on released or pinned Swallowtail crates.
- Swallowtail must not import consumer crates or use consumer repositories as
  runtime configuration.
- No sibling project becomes a submodule of Swallowtail by default.

Consumer migration plans remain in each consumer. Shared API and adapter plans
remain here.

## Bounded Task-Execution Seam

Swallowtail owns the provider-neutral interactive access-policy vocabulary,
preflight enforcement, host-resource resolution contract, Codex sandbox and
callback translation, deadlines, terminal outcomes, and joined cleanup.

The consumer owns task and goal admission, the execution host and resource choice,
the selected exact policy, prompts, mandates, task/work-item identities,
provider-reference persistence, waiting/recovery projection, checkpoints,
diffs, review, receipts, and UI.

An observed provider approval or user-input request crosses the seam only as a
bounded correlated runtime observation. It grants neither repository authority
nor product mutation authority.

## Contracted Registered-Tool Boundary — 2026-09-07

Contract063 and the Contract060 amendment define the next implementation seam;
this section records ownership, not realized generic MCP support. Swallowtail
owns the sole immutable registration snapshot and operation bridge kernel.
Longhorn supplies the production MCP server (Contract 022 `agent-control`),
with its earlier linked dispatch/validation counterpart withdrawn for that role
by Longhorn `7ea44d23`; consumers own domain schemas/policy, durable admission
IDs, bounded context and app startup.
One internal kernel serves distinct watcher and registered-tool profiles.
Existing WatcherBridge remains closed and source-compatible. No second listener,
registry authority, daemon or product schema enters the producer runtime.
