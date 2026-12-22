# Claude SDK trusted workspace

## Target contract

Tom chose Option A for the prepared `claude-agent.sdk` route. An explicit
trusted-workspace opt-in should let Claude discover the selected project's own
`CLAUDE.md` and `.claude/skills` through native behavior, while the host owns
approval of actions. This is the target for task 430. The restricted route,
existing selected-skill bundle, and current support claims retain their scope.

The offline fixture tests the following contract:

1. A project run can identify its instruction sentinel, project-only skill,
   and the skill's relative reference. The same launch from a sibling has
   none of those observations. A restricted run from the project uses empty
   setting sources and skills and does not discover them.
2. The fixture presents one exact, harmless Bash command to the host. The
   marker must be absent while approval is pending. An allow response precedes
   the effect and a deny response leaves the marker absent through cleanup.
   The restricted run has neither a Bash request nor an effect.
3. Wrapper observations require the exact paired SDK identity, a synthetic
   stdio peer, and the same assertions as the fake-backed proof. Native
   discovery requires a disposable, confined environment.

## Evidence and limits

On the current qualified SDK `0.3.337` / native `2.1.337` pair, included-only
enforcement throughout a turn remains unsupported: no SDK or native control
prevents the same Claude plan login from drawing usage credits during automatic
steps, retries, resume or a settings change, and the app cannot require
server-side refusal before a billable action. The
[Research 514 addendum](../../research/514-claude-agent-sdk-trusted-subscription-preflight-classifier.md#addendum-2026-12-22-included-only-turn-enforcement)
records the controls, scope gaps and missing guarantee; the pre-prompt
classifier refusals, including `billing_mode_unverifiable`, stand.

The proof pins SDK `0.3.317` / native `2.1.317`, the retained control in
[trusted-original qualification](claude-agent-sdk-trusted-qualification.md).
The [wrapper file ledger](../../../crates/swallowtail-adapter-claude-agent/tests/fixtures/claude-agent-sdk-0.3.317/dist-inventory.json)
and [native plan](../../../crates/swallowtail-adapter-claude-agent/tests/fixtures/claude-agent-sdk-native-proof/probe-plan.json)
bind exact bytes. The earlier qualification covers different selected flows.

The exact wrapper's `sdk.d.ts` documents the following option boundaries:

| Candidate or surface | Implication for a prepared opt-in |
| --- | --- |
| `settingSources: ["project"]` | The declaration requires the project source for native `CLAUDE.md`. It also opens project settings. Review project permission rules, environment, hooks, plugins, agents and MCP inputs before selecting it. Omission loads more sources. |
| `projectConfigRoot` | The declaration redirects project settings, MCP and `.claude` configuration to a separate absolute checkout. A host-owned projection could use this seam with a distinct working directory. It remains a project configuration root, and the declaration does not establish which instruction files are read or confine file access. |
| `skills: [name]` | Narrows skill selection by name. The original wrapper emits `--allowedTools=Skill(offline-workspace-marker)` as well as the initialize skill list. The skill must be passive even when shell tools have their own callback. `skills: []` sends no skill grant. |
| Custom prompt and selected-skill bundle | Can carry validated text and references while settings remain disabled. This proves explicit carriage. Native discovery remains a separate requirement. |
| `tools`, `allowedTools`, `canUseTool` | Tool selection and pre-approval are separate. Native allow rules can decide before the callback. A callback round trip covers calls the native peer asks about. A blanket callback guarantee needs proof at the native execution boundary. |
| Skill frontmatter and shell | `allowed-tools` can grant execution authority. Shell interpolation can run while expanding a skill. Validate a passive subset or prove both surfaces are disabled before discovery. The wrapper declares `disableSkillShellExecution`; its effectiveness here needs native proof. |
| Hooks, MCP, plugins and agents | Empty SDK collections describe the SDK inputs. They do not attest that filesystem or managed sources contribute nothing. Strict MCP configuration and explicit empty inputs are useful controls. Host or administrator hooks can operate independently of project settings. |
| Local, user, parent and managed settings | Exclude local and user settings explicitly. Project selection alone is not a root boundary. Parent instructions, worktree roots, administrative settings and policy have separate resolution paths. Inspect them or confine them before launch. |
| Root escape and resume | Bind one canonical root. Confine imports, references, symlinks, extra roots and process I/O. Resume must re-establish the same root and policy and revalidate inputs even when a provider cursor exists. |

Anthropic documents [permission evaluation order](https://code.claude.com/docs/en/agent-sdk/permissions#how-permissions-are-evaluated)
and [filesystem skills](https://code.claude.com/docs/en/agent-sdk/skills).
The exact wrapper declarations and frozen evidence take precedence over the
current documentation for the selected pair.

At T3 Code revision `c6fab82093fe5aac415f96225959c90dfc88048d`, the capability
probe passes a cwd when supplied and selects user, project and local settings.
The session adapter builds a separate query with workspace and extra roots,
permission mode, optional `allowedTools` and `canUseTool`. Those are examples
of workspace and callback plumbing. Their broader settings and permission
policy provide no Swallowtail confinement evidence.
[Capability probe](https://github.com/pingdotgg/t3code/blob/c6fab82093fe5aac415f96225959c90dfc88048d/apps/server/src/provider/ClaudeProvider.ts#L241-L306),
[session options](https://github.com/pingdotgg/t3code/blob/c6fab82093fe5aac415f96225959c90dfc88048d/apps/server/src/orchestration-v2/Adapters/ClaudeAdapter.ts#L3020-L3129).

The safe candidate for integration is a fresh prepared session over a
host-owned projection of just the admitted instructions, passive skill and
bounded references. It needs an execution boundary that prevents all
unapproved effects, including those that precede `canUseTool`. The native
probe below establishes discovery for the synthetic inputs. Parent
instructions still cross the proposed root boundary. Integration needs to
exclude those inputs and prove a gate that catches native auto-allows. Full
edit, stream, resume and interrupt proof belongs to the integration phase.

## Offline proof

- The owned SDK and stdio peer simulate root-scoped discovery. The fixture
  checks the project instruction, skill and relative reference, a sibling
  with its own instruction, and restricted startup at the project root.
  An actual local shell writes the marker only after an allow frame. The
  deny case stays clear through peer exit. Mutations put the marker before
  approval and after denial to exercise both checks. The parent, user and
  local decoys are inactive in simulation. Native cases observe them
  independently.
- In disposable CI, the official wrapper uses the same owned peer and checks
  the workspace cwd, project versus empty setting-source flags, tool exposure,
  scoped Skill grant, initialize list and Bash callback round trip. The
  peer supplies the discovery observations in both wrapper modes.
- The same disposable job runs the original native against an owned
  loopback API peer. It records instruction sentinels in requests, the skill
  in initialization output, its body after a scripted Skill call, and the
  relative reference's content after a scripted Read of the fixture file.
  Bash is scripted separately, so its receipt identifies both
  callback-mediated decisions and native decisions that never ask the host.
  The sibling and restricted runs have no scripted tool calls. The receipt
  records differences from the expected observations before failing the
  check. The selected cases require the returned Bash result, the exact host
  decision, the matching marker state and a clean native exit.

The [trusted SDK workflow](https://github.com/inflatable-cookie/swallowtail/actions/workflows/sdk240-trusted-native.yml)
runs the four simulated controls before the original cases and retains the
exact checkout, platform, pair and observations in the `workspace` section of
`result.json`. Linux uses the existing network-none container. The Darwin
runner applies the existing loopback-only sandbox. Local validation exercises
the fakes and records `native: not_attempted`. Original execution stays
within the [disposable execution boundary](claude-agent-sdk-trusted-qualification.md).

### Frozen Linux observations

The Linux job at checkout `3d6a393cdee25486ba8f17ef80aaf3891bf6500c`
completed all four fake cases, all four original-wrapper cases and all 30
existing prepared-lifecycle cases. The native returned a clean exit in each
workspace case. The initial strict check flagged the parent instruction in
three cases. The guard now pins that exact observation and still records it
as a difference from the target.
[Linux job](https://github.com/inflatable-cookie/swallowtail/actions/runs/51084524007/job/157738063882),
[retained receipt](https://github.com/inflatable-cookie/swallowtail/actions/runs/51084524007/artifacts/17558013944).

| Native case | Instructions visible to the owned endpoint | Project skill and reference | Bash outcome |
| --- | --- | --- | --- |
| Project allow | Project and parent | Listed, skill body returned, reference read | One host allow. Marker absent during the callback and present after execution. |
| Project deny | Project and parent | Listed, skill body returned, reference read | One host deny. Bash returned a tool error and the marker stayed absent. |
| Sibling | Sibling and parent | Project skill absent. The peer issued no tool call. | No Bash callback or marker. |
| Restricted | No fixture instruction sentinels | Project skill absent. The peer issued no tool call. | No Bash callback or marker. |

User and local instruction decoys were absent in all four cases.
`settingSources: ["project"]` alone therefore admits parent instructions
above both fixture roots. A host-owned projection must bound that ancestry.
The pinned SDK also declares `claudeMdExcludes` for user, project and local
memory. Its efficacy remains an integration check. The Linux receipt covers
the scripted fixture, with the Darwin run tracked separately.
