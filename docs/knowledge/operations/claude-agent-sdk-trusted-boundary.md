# Claude SDK trusted boundary proof

Offline integration evidence for the
[trusted workspace contract](claude-agent-sdk-trusted-workspace.md), task 439.
Exact pair: SDK `0.3.337` / native `2.1.337`, bound by the
[frozen identity](../../../crates/swallowtail-adapter-claude-agent/tests/fixtures/claude-agent-sdk-0.3.337/identity.json).
The `0.3.317` workspace control keeps its own fixture and assertions.
Defaults, the restricted route and support claims are unchanged.

## Candidate

- **Projection.** The host copies `CLAUDE.md`, its in-root imports and named
  passive skills into a new directory outside the project. In-root links
  become regular files. The source is only read.
- **Refusals.** Escaping links, hard links, unsupported imports, skill scripts,
  shell or substitution syntax, and frontmatter beyond `name` and
  `description` stop the projection before its first write.
- **Discovery.** The projection is the native cwd, with
  `settingSources: ["project"]`, one named skill, exact `claudeMdExcludes` for
  ancestors and user files, `disableSkillShellExecution` and strict MCP.
- **Gate.** An SDK `PreToolUse` hook with `onFailure: "block"` sees every call.
  It allows the admitted skill and unchanged admitted files, sends Bash to
  `canUseTool`, and denies everything else.
- **Bash.** The callback is bound to the call the hook saw. One host decision
  covers one exact command. A replay is denied.

## Observations

Owned fakes run first. Their discovery and permission rules are assumptions,
labelled `simulated`. Original results come from requests that reached the
owned endpoint, host callbacks and effect files. The
[SDK workflow](https://github.com/inflatable-cookie/swallowtail/actions/workflows/sdk240-trusted-native.yml)
stores both in the `boundary` section of `result.json`.

All 11 original cases passed on Linux x64 and Darwin arm64 at checkout
`6c156c1a976544214288252a5cea63cb59d990b2`, with clean native exits
([run](https://github.com/inflatable-cookie/swallowtail/actions/runs/51146748534)).
Its restricted case started from the projection. That case now starts from the
raw project and requires an empty tool list.
[PR 763](https://github.com/inflatable-cookie/swallowtail/pull/763) links the
receipts for the current fixture. Artifacts expire after seven days.

| Case | Original pair result |
| --- | --- |
| Allow | Project instruction, skill body and reference reached the endpoint. The outside read failed. Bash ran once after approval, and its replay was denied. |
| Deny | Same discovery. Bash failed and left no marker. |
| Retargeted | Source links changed after admission had no effect. A link planted in the projection was denied. |
| Gate throws or hangs | Skill, both reads and Bash were all blocked. |
| Callback only | Skill and pre-approved Read never reached `canUseTool`. The outside file's content reached the endpoint. |
| Separate `projectConfigRoot` | Skill and reference loaded. The projected `CLAUDE.md` did not. |
| Raw project, open | The parent instruction loaded. Project hook, MCP server, skill shell and Bash all ran with no host callback. |
| Raw project, settings only | Skill shell and MCP stayed off. The project hook and Bash still ran with no callback. |
| Raw project, gated | Skill shell and Bash were stopped. The project hook still ran. |
| Raw project, restricted | No instruction, skill or tool was advertised. The project and user hooks, MCP server and skill shell did not run. |

Parent, user, local and sibling decoys were absent from every projected case.

## Limits that block enablement

- `canUseTool` is not a boundary for auto-allowed tools. Without the blocking
  hook, launch must fail closed.
- The gate does not cover settings hooks. The project's own settings must stay
  out of the native configuration root.
- Working in the real project is unsolved. The projection must be cwd for
  instructions to load, so project reads and edits need their own root policy.
- The gate checks a file before native opens it. The host must keep the
  projection immutable between those steps.
- Approval authorizes a Bash command; it does not confine it. A process
  sandbox is still required.
- `InstructionsLoaded` cannot attest what loaded. Delivery varied between
  cases and runs on both platforms while the instruction loaded every time.
  The receipt records it without requiring it.
- `initializationResult` listed a skill outside the `skills` option.
- Managed settings and hooks, resume, subagents, streaming edits and other
  tools were not exercised.

The fixture pins these limitations as exact expectations. A changed result
fails the proof. Candidate requirements are checked separately, so an edited
expectation cannot admit a leak.
