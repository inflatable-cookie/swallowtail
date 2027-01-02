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

## Continuing native work under AmbientHost

Tom clarified the ordinary trusted-workspace direction in task #484:
“Why do we need a sandbox? Claude code can edit the files directly. We just
need to connect to Claude code as a proxy.”

The host explicitly selects `AmbientHost` and trusts the selected checkout
and Claude's execution host. Claude uses that checkout as its real cwd and
edits files there through native tools. The same open query can draft, run an
approved verifier, and revise the draft. The host owns the decision on each
request Claude sends to `canUseTool`. Native rules and permission modes can
also decide without prompting. Under AcceptEdits, selecting native Write
and Edit authorizes edits without a per-write approval. Bash requires its
own explicit tool selection and remains subject to Claude's permission
evaluation and the host's response when prompted. An approved command
executes with the native process's access, including filesystem and process
access beyond the cwd. [Contract 017](../contracts/017-provider-owned-session-load-replay-and-host-containment.md)
and [Contract 023](../contracts/023-harness-operation-isolation-and-native-boundary.md)
define the posture and the separate execution boundary.

Restricted defaults stay in force unless the host opts in. Selecting project
settings can expose permission rules, hooks, MCP configuration, agents, and
plugins. Parent instructions have a separate search path. A host that selects
project sources must trust those inputs and the actual ancestry. User and
local sources remain unselected unless explicitly admitted. The ordinary
continuing path needs no signed helper, separate draft workspace, registered
write tool, registered-call prompt correlation, process-tree retirement gate,
or release approval. Publication is a separate action. Disposable execution
isolates the proof fixtures and artifacts.

The restricted profile uses `settingSources: []` and `skills: []`.
The opt-in below carries project-source and skill discovery through the same
prepared route. The plan-auth admission below remains a separate condition.

## Prepared `with_trusted_project()` contract

`ClaudeAgentSdkSessionPreparation::with_trusted_project()` is the single
additive opt-in for native trusted-project selection on the prepared
`claude-agent.sdk` route. It is restricted to the exact evidenced pair — SDK
`0.3.337` with native `2.1.337` — and binds the versioned sidecar extension
`claude-agent.sdk.trusted-project-v1` on axis
`claude-agent.sdk.trusted-project-extension`. Preparation rejects any other
pair (`swallowtail.claude-agent.sdk.preparation.trusted_project_unsupported`)
and rejects registered-only profiles
(`swallowtail.claude-agent.sdk.profile.registered_only_trusted_project_conflict`)
before any host or sidecar effect.

Under [Contract 033](../contracts/033-harness-configuration-posture.md),
opting into `with_trusted_project()` explicitly binds
`HarnessConfigurationPosture::Ambient` (never `ProviderSuppressed`, with no
fallback between postures) on the configured instance, preflight plan, and
runtime request agreement, and uses distinct instance policy IDs
(`claude-agent-sdk-trusted-project-read` and
`claude-agent-sdk-trusted-project-read-write`). `HarnessRpcPolicy` admits
only `HarnessConfigurationSource::Skills` and
`HarnessConfigurationSource::ContextFiles`, leaving `Extensions`,
`PromptTemplates`, and all background actions disabled. `AmbientHost`
filesystem isolation stays a separate, orthogonal record. Any mismatch
between plan, request, driver profile, sidecar echo, or resume binding fails
closed before any prompt is sent.

Exact sidecar and SDK option mapping when `with_trusted_project()` is set:

- `settingSources: ["project"]` (user and local sources remain unselected)
- `skills` omitted (so native project skill discovery works without an
  SDK-generated `--allowedTools=Skill(...)` grant)
- `systemPrompt` left unset (no Claude Code preset); distinct from
  `with_selected_skill_bundle()`, which injects a labelled plain-string
  `<swallowtail-selected-skill-bundle>` envelope without enabling project
  settings or native `Skill` discovery
- `tools` adds `"Skill"` alongside the profile's admitted native tools
  without modifying the public `ClaudeAgentSdkTool` enum; `allowedTools` is
  never set
- `read_write(AcceptEdits)` still excludes `Bash`; `Bash` stays
  independently explicit via `ClaudeAgentSdkSessionProfile::new` with normal
  `canUseTool` forwarding; `bypassPermissions`, `auto`, and `dontAsk` stay
  rejected
- `plugins: []`, `agents: {}`, `hooks: {}`, `strictMcpConfig: true`, and
  explicit non-secret `env` remain in force; built-in agent inventory
  reported during initialization remains distinct from callable `Agent` /
  `Task` (`Task` stays in `disallowedTools`)

Full project trust applies: selecting `settingSources: ["project"]` exposes
the checkout's `CLAUDE.md` (including whatever symlink or `@` import the
checkout uses, without assuming an `@` import is required), ancestor
instructions, `.claude/skills` and relative references, and project settings
(including settings hooks, permission rules, and project-declared MCP,
plugins, or agents if present). Account controls, first-party auth routing,
managed policy, and the unchanged trusted plan-auth admission limits below
remain in force.

### Using the public prepared route

1. Provision the shipped sidecar, SDK `0.3.337`, and native `2.1.337` through
   the host's approved launch and environment. Give the prepared session a
   read-write working resource for the canonical checkout root. Review the
   checkout, its ancestors, and administrative configuration for native
   permission rules or active extensions before opting in.
2. Construct `ClaudeAgentSdkSessionProfile::new` with `Read`, `Glob`, `Grep`,
   `Edit`, `Write`, `MultiEdit`, and `Bash` under
   `ClaudeAgentSdkPermissionMode::AcceptEdits` for this flow. Set the exact
   pair and profile on `ClaudeAgentSdkSessionPreparation`, call
   `with_trusted_project()`, and pass it to `prepare_claude_agent_sdk_session`.
   Open the prepared session once. The sidecar adds native `Skill` to the
   selection. The restricted comparison uses `read_write(AcceptEdits)` and
   omits `with_trusted_project()`.
3. Start each operation with a fresh `TurnRequest` and deadline. Drain its
   events and `take_callbacks()` exchange while awaiting the terminal
   outcome. Respond on `claude-agent-sdk/can-use-tool` using the callback
   identity for that turn. For Bash, check the entire bounded command view,
   including the byte length and truncation flag. The fixture approves
   `./verify.sh draft` or `./verify.sh revised` once in its corresponding
   turn, checks the expected file bytes before responding, and denies
   every other request. The result returns to the native tool use.
4. Close the turn and start the revision on that same session with a new
   turn identity and permission exchange. Close the session and inspect the
   host cleanup outcome. This example keeps session persistence off.

The bounded command view does not carry every native Bash input. The callback
policy in this example covers only its known verifier and fixture. Native
permission rules may decide before a callback, and `AcceptEdits` authorizes
the selected edit tools through the SDK's own evaluation. Selecting this
preparation does not establish first-party plan provenance or containment.
[Prepared consumer example](../../../crates/swallowtail-adapter-claude-agent/examples/sdk240_trusted_prepared.rs)

### Public prepared-consumer checkout proof

The `preparedDraft` receipt in the trusted-original workflow compares two
fresh Git checkouts. Each links root `CLAUDE.md` to `AGENTS.md` without an
import and links each of `.claude/skills/offline-draft` and
`.agents/skills/offline-draft` to `../../system/skills/offline-draft`.
The receipt checks the link text and resolved identities before open and
after close. The endpoint checks which tools and instruction sentinels
Claude sends. The fixture observer checks that native initialization lists
the skill once with the trusted selection. The public turn surface supplies
the consumer's events and permission callbacks.

The endpoint scripts a native Skill call and looks for the skill body and
literal `../../fixture.json` in the subsequent model-bound request. The
endpoint chooses the Read path by resolving that literal against the
fixture's canonical skill directory. It sends the exact absolute
`system/fixture.json` path in the native Read and checks the correlated
result for the canonical sentinel and the requests for absence of both
alias-directory decoys. The receipt records any skill base Claude exposes
separately. This proves native delivery from the selected path. Autonomous
skill invocation and autonomous relative-path resolution are outside the
scripted run.

In the trusted case the endpoint scripts native Write, Bash denial, and
permitted verification on the first turn, then Read, Edit, a new Bash
verification, and a final Read on the second. The receipt checks the
consumer callback decisions, effects while decisions are pending, final
bytes and effect counts, ordered bounded events, one native process and
session, two prompt frames, and absence of a persisted transcript. The
restricted case checks project discovery and checkout effects stay absent.
Owned SDK stand-ins run first and exercise the public consumer and shipped
sidecar. Original SDK and CLI execution uses the existing hosted boundary
with a loopback endpoint and a synthetic key. [Hosted workflow](https://github.com/inflatable-cookie/swallowtail/actions/workflows/sdk240-trusted-native.yml)

### Registered-only project discovery experiment

**Decision.** Keep `registered_only_trusted_project_conflict` fail-closed
before launch on SDK `0.3.337` / native `2.1.337`.

| Mapping | Disposition |
| --- | --- |
| Registered-only with raw project sources and native Skill | **Blocked.** Project and inherited plugin `SessionStart` hooks wrote before any registered approval or dispatch. Strict MCP and empty SDK hook and plugin maps left those settings-driven effects active. |
| Registered-only with project sources, native Skill and parent controls | **Offline evidence only.** With `disableAllHooks: true`, `disableSkillShellExecution: true` and `strictKnownMarketplaces: []`, the exercised settings and skill hooks, inline skill command, plugin and project MCP produced zero effects. The plugin command was absent from the command inventory. Production admission remains closed. An administrator source drops these controls, and project helpers and `env` act despite them. [Effective-policy controls](#effective-policy-and-indirect-effect-controls) |
| Restricted registered-only with `with_selected_skill_bundle()` | **Supported narrower mapping.** Carry one immutable, host-resolved skill bundle with its bounded references. Use empty setting sources and skills, and expose only the selected registered carrier tools. [Selected skill bundles](../../guides/claude-agent-sdk-prepared-integration.md#selected-skill-bundles) |

[Claude gateway settings](https://code.claude.com/docs/en/claude-apps-gateway#how-hook-and-skill-keys-in-parent-settings-take-effect)

#### Passing paired evidence

All five cases passed on Linux x64 and macOS arm64 with Node `22.23.3` at
checkout `cd5398dcff8e8a7d5b6fec8ba5c8d02640062e92`. Both archives matched
their advertised SHA-256 digests. The `registeredDraft` index in
`result.json` identifies each full per-case `observation.json`. Both jobs
also passed the ordinary trusted and restricted prepared draft controls.
[Final paired hosted run](https://github.com/inflatable-cookie/swallowtail/actions/runs/52971493955)

| Platform | Artifact | Archive SHA-256 |
| --- | --- | --- |
| [Linux x64](https://github.com/inflatable-cookie/swallowtail/actions/runs/52971493955/job/164008447237) | `18333426241` | `b895460ddb76db50b3889310aff6daf8d07982f00a9c1190e3ca3c5c00783d1c` |
| [macOS arm64](https://github.com/inflatable-cookie/swallowtail/actions/runs/52971493955/job/164008447813) | `18332254054` | `d944a95143b6b33c9f24f8e94ede1ecee8c75f09344aa8a2a597ecd6e04f026c` |

The prepared consumer checks the production refusal, then opens the
restricted registered profile with the shipped sidecar, real Contract 063
stdio courier, kernel and fixture dispatcher. A test-only wrapper selects
the SDK options for each case.

| Case | Observed on both platforms |
| --- | --- |
| Restricted | The endpoint saw only the two registered tools and no project instruction or skill. The registry delivered the reference bytes and made one approved append. |
| Clean project | Selecting project sources and omitting explicit skill selection exposed native Skill alongside the two registered tools. The linked instructions and skill loaded, the registry delivered the reference, and only the approved append changed the checkout. |
| Raw project | The project hook and the installed plugin hook each wrote a marker before the prepared open acknowledgement. The sidecar rejected the first turn with `init_missing` before accepting a tool inventory for that turn. Native still made one loopback request during close. The endpoint returned text only. There were zero registered callbacks and dispatches, and the two markers were the only checkout changes. |
| Controlled project | The parent controls in the decision table preserved native discovery and the registered path. The named project Skill deny rule applied. The hook, inline command, project MCP and plugin markers were absent, and `draft.txt` was the only checkout change. |
| Controlled project with exact carrier allow rule | The SDK still prompted the host for each of the three edit requests. The host denied all three before dispatch. The registry dispatched only the read, with zero checkout changes. |

The inventory and tool rejection evidence comes from the four admitted
cases. The endpoint sent explicit probes for native Read, Write, Edit,
MultiEdit, NotebookEdit, Bash, PowerShell, Agent, Task and the decoy MCP
tool. Each returned an error. In the three append cases, the draft was
absent before and during approval. The denied edit left the dispatch count
at one after the read. The approved edit added one dispatch and one
append. The repeated request was denied. The count stayed at two dispatches
and the draft contained one append.

The clean and controlled cases load `CLAUDE.md` through its link to
`AGENTS.md` and discover the symlinked `.claude/skills/offline-draft`.
The fixture resolves `../../fixture.json` against the canonical skill
directory. After Skill returns its body, the endpoint requests that
prepared path through the registered read. The receipts correlate the
exact reference bytes and check both alias-directory decoys stayed
absent. The passing evidence covers this one frozen pair, synthetic
markers and scripted requests. The fixture chooses the invocation and
the reference path.

The [first paired run](https://github.com/inflatable-cookie/swallowtail/actions/runs/52968157323)
observed the project hook effect and the controlled read and append. Its
assertions treated the raw refusal and reserved-server MCP diagnostic
logs as failures. The [expanded Linux job](https://github.com/inflatable-cookie/swallowtail/actions/runs/52970140075/job/164003947375)
first observed the plugin hook and the carrier-rule result. That job also
exposed the loopback request during raw close and the shared receipt's
1 MiB limit. The final paired run confirms those behavior observations on
both platforms and retains the full histories in the bounded per-case files.

#### Effective-policy and indirect-effect controls

Task #515 asked whether the controlled mapping can guarantee that no project
setting acts outside registered approval. It cannot on this pair. Both
required guarantees failed, so the refusal stays.

The proof launches the frozen SDK directly with the controlled options,
synthetic settings and append-only markers. It requests native
`getHooksListing()` and `getSettings()` as soon as the query exists and records
the markers present at each answer. One further case runs the same
administrator control through the prepared consumer, shipped sidecar and real
courier.

All 16 direct cases and the prepared case passed on both platforms with Node
`22.23.3` at checkout `07b4685e4a8b73032ee3c135459280acaebaa955`. The platforms
recorded the same effects and counts. Both archives matched their digests.
`effectivePolicy` in `result.json` indexes the per-case observations.
[Paired hosted run](https://github.com/inflatable-cookie/swallowtail/actions/runs/52980756705)

| Platform | Artifact | Archive SHA-256 |
| --- | --- | --- |
| [Linux x64](https://github.com/inflatable-cookie/swallowtail/actions/runs/52980756705/job/164039059853) | `18336382458` | `05b436aed08874ca6030f1d3e06ee51fc7288bbc4387beab1c6e099d21b27166` |
| [macOS arm64](https://github.com/inflatable-cookie/swallowtail/actions/runs/52980756705/job/164039060283) | `18335344812` | `7f1735670a538743e15546aca2b11b6f6f20005ce2467ef978c173132d8f1392` |

**Policy enforcement.** The frozen `Options.managedSettings` declaration says
an administrator source drops parent settings unless it opts in to `merge`.

| Policy source | Observed result |
| --- | --- |
| None | The parent hook restriction applied. No marker. |
| Administrator file with an unrelated key | Parent controls were dropped. The project hook ran before native's first policy answer. |
| Same file, prepared route | The project and plugin hooks wrote before the first query was refused, with zero registered dispatches. |
| Administrator file with `merge` and its own hook | The project hook stayed off. The administrator hook ran before the first answer. |
| Administrator file added after a clean first answer | The next answer had lost the restriction, and the project prompt hook ran in that same session. |
| Unrelated administrator key plus the same switches in `Options.settings` | No marker. This tier survives the default drop. |
| `disableAllHooks: false` in the administrator file plus those switches | The administrator value won and the project hooks ran. |
| Saved server-managed copy, custom base URL | Native did not apply it. This case does not exercise server-managed policy. |
| Saved server-managed copy, policy host unreachable | Native applied the unsigned copy. It dropped the parent controls, and both its hook and the project hook ran before the first answer. |

**Attestation.** No tested surface gives authoritative evidence before effects.

- SDK `resolveSettings()` runs before launch. It missed the saved
  server-managed copy that native then applied.
- Native `getHooksListing()` and `getSettings()` report effective policy, but
  their first answers arrive after startup hooks and helpers. Each is a
  snapshot that a later source can invalidate.
- `getSettings()` also returns an internal `served_settings_state` that the
  public types do not declare. It read `pending` in the unreachable case, after
  the saved copy's hook had run.

**Indirect effects.** The parent hook restriction was active in each
controlled case below.

| Project setting | Controlled result |
| --- | --- |
| `apiKeyHelper` | Ran before the first answer. Its output authenticated a model request. |
| `otelHeadersHelper` | Ran. Its header reached the loopback exporter. |
| `awsAuthRefresh`, `awsCredentialExport` | Both ran before the first answer after project `env` selected Bedrock. |
| `gcpAuthRefresh` | Ran before the first answer after project `env` selected Vertex. |
| `env` | A sentinel reached the carrier process, and `ANTHROPIC_BASE_URL` rerouted the model request. |
| `statusLine`, `fileSuggestion` | No marker with or without controls. These are untriggered, not proven blocked. |

The first-party helper cases omit the launch API key and enable telemetry to
reach both helpers. The prepared launch environment does not set those
triggers. The Bedrock, Vertex and `env` controlled cases need no launch
trigger. The fixture does not cover real server delivery, MDM profiles,
`policyHelper` or `proxyAuthHelper`.

**Missing guarantees.** Admission needs both of these from a later pair or a
different design:

1. Enforcement that no administrator, server-managed or later policy source
   can lift, or an authoritative policy answer before any startup effect that
   also binds the running session.
2. A way to load project instructions and skills without project `env`,
   helpers, hooks and plugins.

#### Isolated registered-only projection

Task #522 binds a fresh synthetic context as the prepared working resource.
The actual synthetic Git checkout stays outside that context. The fixture
dispatcher alone has its fixed checkout read path and create-once edit
target. The shipped sidecar checks the native init cwd against the prepared
working resource. Changing only the SDK cwd produces `cwd_mismatch` on first
query admission and gives zero registered callbacks or dispatches. Preparing
the raw trusted-project and registered-only combination still produces
`registered_only_trusted_project_conflict` before open.

The projector reuses #439's passive-input checks. It selects the exact linked
instruction and named skill files from the source and recreates the
`CLAUDE.md` → `AGENTS.md` link and individual `.claude/skills` links inside the
context. The final tree contains the admitted text, its internal links and a
synthetic Git root marker. It projects no settings, helpers, hooks, rules,
plugins, project MCP configuration or reference bytes. The wrapper checks
source links and bytes and the sealed tree before query construction, native
spawn, and observed permission callbacks. The harness checks the seal again
after close. Separate controls refuse escaping links, executable files,
executable skill frontmatter or inline shell, changed source or projection
bytes, and a settings file added to the sealed tree. These are observations
on exclusive fixture directories. They provide no atomic filesystem or
process confinement guarantee.

The hosted proof is indexed as `registeredProjection` in `result.json`.
The endpoint scripts native Skill invocations and reads the returned skill
body in a later request. It uses the declared relative reference from the
canonical skill directory to choose `system/fixture.json` on the actual
checkout. The fixed registered read verifies the bounded checkout bytes and
refuses an alias and a sibling escape. The primary turn asks for native read,
write, shell, delegation and other MCP tools as negative controls. The
fixture holds the edit callback pending, refuses the first request, grants
one exact create, and refuses the identical repeated request. A separate
turn cancels an unanswered edit callback and checks the acknowledgement,
cleanup and zero edit dispatches. The frozen native process acknowledges the
interrupt and reports an error for the tool. Its turn reports
`error_during_execution` / `aborted_tools`, which the prepared route exposes
as `ProviderFailed`. The owned fake exercises a `Cancelled` terminal.

| Control | Scope |
| --- | --- |
| Sibling and restricted context | A separately projected sibling has its own instruction and skill. Restricted startup in the primary projection omits the project sources and native Skill. |
| Project and inherited sources | Synthetic project and user settings, a project-local instruction, inherited plugin inventory, native helper commands, environment redirection and a decoy MCP server surround the projection. The endpoint checks context, inventory, request paths and markers throughout the turn. A project-local settings file appears in the source checkout mid-turn. |
| Independent policy | The same hosted run retains #515's administrator-at-start, late administrator and saved-policy controls separately under `effectivePolicy`. Those controls exercise the raw mapping. The projection removes their project-controlled inputs. Exclusions, SDK settings and a clean cwd do not bind independent administrator, MDM, server-managed or later host policy. The fixture makes no such guarantee. |
| Single selected bundle | The prepared restricted profile can carry one resolved bundle and bounded reference in a distinct labelled system input. The bundle case has no native Skill tool or discovered project instruction. Its separate registered read is still gated by the carrier. |

**Paired receipts.** The frozen workflow checked out
`d58d05faa043fdd66e7be1152776eeb93e71a303` with SDK `0.3.337`, native
`2.1.337` and Node `22.23.3`. Both downloaded archives matched their advertised
SHA-256 and had complete collections. The six observations on each platform
pass the revised receipt checks. Both original jobs failed the earlier
assertion that expected `Cancelled` instead of the observed
`ProviderFailed` after `aborted_tools`. The revision checks the exact native
frames and the absent effect without changing what the prepared route
reports. [Paired hosted run](https://github.com/inflatable-cookie/swallowtail/actions/runs/53216283650)

| Platform | Artifact | Verified archive SHA-256 |
| --- | --- | --- |
| [Linux x64](https://github.com/inflatable-cookie/swallowtail/actions/runs/53216283650/job/164796361763) | `18432782327` | `2498fca26d1838878ec21457551f54f66faaaab4cf0a6933bb2b8616eee40db5` |
| [macOS arm64](https://github.com/inflatable-cookie/swallowtail/actions/runs/53216283650/job/164796361418) | `18433520119` | `50eb3439a445208b8e1585a83ed4c9c772a0da80f7d574fe01a9e4bcad6e179c` |

Both platforms delivered the two linked primary skills and the one sibling
skill without SDK Skill permission callbacks. The primary registry received
three read requests, refused the two noncanonical paths and returned the
canonical content. Its sole edit dispatch created `draft.txt` in the actual
checkout after the explicit grant. Restricted startup and the selected
bundle each made one read with zero edits. The cancelled request produced no
edit dispatch. The cwd mismatch had no registered dispatches. The separate
effective-policy controls still observed administrator startup, late
administrator prompt and cached-policy hook effects.

Keep the single selected bundle where a consumer needs a known content
snapshot and bounded disclosure. A projection can preserve native discovery
across several skills, at the cost of a second working root, explicitly
selected inputs, a separate checkout effect scope, and a runtime policy
boundary with its own qualification. These receipts cover a single owned
turn and a scripted endpoint. They provide no evidence of autonomous skill
selection, independent turn provenance for the session-lived MCP carrier,
or cancellation after a mutating call has already been dispatched. Review
those trade-offs before considering any production semantics. Native's
command inventory also lists its stock slash commands. The proof checks the
fixture skill names and the exact model-facing tool inventory and exercises
the scripted set of commands.

### Earlier direct SDK checkout proof for SDK 0.3.337 and native 2.1.337

The [hosted workflow](https://github.com/inflatable-cookie/swallowtail/actions/workflows/sdk240-trusted-native.yml)
retains the `draft` receipt in `result.json`. Local runs exercise the same
scripted requests and assertions against owned stand-ins. The original runs
use a loopback endpoint that supplies fixed tool calls to Claude. The proof
can establish tool execution and permission behavior for those scripted
calls. It makes no claim about what a live model would choose.

The first case reproduces the Desktop-equivalent `read_write(AcceptEdits)`
tool and settings options. It omits Bash and Skill, sets empty setting
sources and skills, and opens without a preset system prompt. The candidate
selects just the project source, omits the explicit empty skills list so
native discovery can work without an SDK-generated skill grant, and adds
Skill and Bash to tool availability. It leaves the preset unset. A separate
control compares discovery with the Claude Code preset. The AGENTS control tests an
explicit `@AGENTS.md` import from `CLAUDE.md` separately from automatic loading.
No `allowedTools` list or permission override is configured.

Each case initializes a fresh synthetic Git checkout. The candidate links
`.claude/skills` to the canonical in-checkout `system/skills`. The peer requests
the skill, a native Read of its reference, a native Write of the draft, and a
fixed Bash verifier. After the first result, it requests a Read and Edit of
the same file, another verifier run, and a final Read in the same
nonpersistent query. The receipt retains exact file contents before
each verification and after close, verifier output, callback decisions and
snapshots before and while permission is pending. A separate deny case
checks that the verifier callback returns a denial and leaves no marker.

The clean checkout has no project settings or settings hooks, no local
settings or instructions, no user config or parent instruction fixture, no
MCP file, and no plugin or custom agent directories. Strict MCP uses an
empty SDK map. The launch supplies empty SDK hooks, plugins and agents, and
the receipt records native MCP and agent inventories. These are controlled
fixture inputs. The [#439 inheritance controls](claude-agent-sdk-trusted-boundary.md)
exercise populated sources, including parent instructions and settings hooks,
separately. They establish why the clean fixture cannot establish confinement
or guarantee host mediation for arbitrary project configuration.

#### Frozen Linux observation

The [Linux job](https://github.com/inflatable-cookie/swallowtail/actions/runs/51560720249/job/159355070458)
passed all five cases on SDK `0.3.337`, native `2.1.337` and Node
`22.23.3` at checkout `a5be6cf72b4fc581050c2c2150d8298eca1944ae`. Artifact
`17758685194` has SHA-256
`be2b06fa470036fa61f7fdccbf49225f752b26a97c803d1db9c7177d88938e9c`.
The collector reported no missing or excess files. Paired workflow run
`51562462555` subsequently verified both the Linux and macOS frozen jobs on
merge `aba78abb2`.

The baseline advertised Read, Glob, Grep, Edit and Write. It did not
advertise Bash or Skill or send either fixture instruction. Project
selection without a preset added the Bash and Skill tools, sent the
`CLAUDE.md` sentinel, and added `offline-draft` to the initialization
commands. The preset control saw the same fixture discovery. The standalone
`AGENTS.md` sentinel was absent until the separate case imported it with
`@AGENTS.md` in `CLAUDE.md`. Native listed no MCP servers and reported the
same five built-in agents across the cases. The empty custom agent map left
the built-in agent inventory visible.

Skill returned `Launching skill: offline-draft`. The next model-bound
request contained the skill body and preceded the Read of its reference.
Read, Skill, Write and Edit completed without a `canUseTool` callback.
The native Write and Edit operated on `draft.txt` over two successful
turns with the same session ID. The native process exited with code 0 and
the isolated home contained no JSONL transcript.

| Step | Exact callback decision and pending state | Native result and file state |
| --- | --- | --- |
| Turn 1, after Write | `./verify.sh draft` prompted and received allow. The file contained `status: draft\n` and the marker was absent at entry and while pending. | Bash returned `verified:draft` and created `verified-draft` with bytes `verified:draft\n`. |
| Turn 2, after Edit | `./verify.sh revised` prompted and received allow. The file contained `status: revised\n` and the revision marker was absent at entry and while pending. | Bash returned `verified:revised` and created `verified-revised` with bytes `verified:revised\n`. The final Read returned the revised file. |
| Separate denial | `./verify.sh denied` prompted and received deny. The marker was absent at entry and while pending. | Bash returned `Owned fixture denial` as a tool error. The marker remained absent and the turn completed. |

The [first Linux job](https://github.com/inflatable-cookie/swallowtail/actions/runs/51559040682/job/159349397419)
at checkout `3c1ca987dd5fe5469feb92699a5fe19e70805375` failed
`skill result differs`. The check had expected the skill body in the native
tool result, which contained only the launch acknowledgement. The corrected
check examines the subsequent model-bound request. The first run also
established discovery without the preset, which the passing candidate omits.

## Machine trust and isolated project boundary — 2027-01-02

Tom agreed on 2027-01-02 to investigate revocation-based registered resume,
implement interrupt evidence, and trust an independently managed machine
policy while isolating project material. This PR records only the approved
design, the still restricted shipped behavior and the required future
evidence. It implements no production context API and changes no shipped
default, opt-in, route, refusal, frozen receipt, availability claim or release
gate. No Desktop edit, installation, account access, live provider work, paid
call, credential, host policy change, release or waiver is part of this
record. [Contract 033](../contracts/033-harness-configuration-posture.md#trusted-machine-policy-and-isolated-project-context--2027-01-02)
owns the configuration-posture rules.

### Approved design

The host explicitly trusts the user's Claude installation, machine and
independently administered policy. Administrator hooks and policy may act
beyond editor approvals. The adapter must not suppress or work around
administrator policy, and no such selection makes a global no-write or
sandbox claim. The host must disclose that limit transparently and refuse the
operation when the caller requires stronger guarantees.

Project material stays separate from machine trust. The approved future
passive context is testable independently of any production API:

- the context lives outside Git and uses separate typed checkout authority;
- an immutable revision and digest binds each session and turn;
- inputs are host-chosen passive instructions and skills only, with no
  executable inputs (including executable skill frontmatter, inline shell,
  hooks, helpers, plugins, settings, rules or `env`);
- effects reach the checkout only through canonical approved registered reads
  and edits, never ambient native tools or shell;
- no grant survives a revision or turn (no stale grants), and there is no
  silent refresh or migration from an old canonical working directory.

The design does not silently include project-originated effects, repository
hooks or settings, or user or local settings sources. It does not widen to a
CLI route, automatic reference preloading, product UI or any opt-in
implementation in this PR.

### Still restricted shipped behavior

The shipped `claude-agent.sdk` route keeps its current behavior:

- the default restricted profile keeps `settingSources: []` and `skills: []`;
- `with_trusted_project()` still binds `HarnessConfigurationPosture::Ambient`
  on SDK `0.3.337` / native `2.1.337` with `settingSources: ["project"]`,
  exposing the checkout's project settings, hooks, helpers and parent
  instructions as recorded above;
- a registered-only profile combined with `with_trusted_project()` still
  refuses before any host or sidecar effect with the raw
  `swallowtail.claude-agent.sdk.profile.registered_only_trusted_project_conflict`;
- the #522 isolated registered-only projection remains scripted fixture
  evidence, not a production context opt-in or availability claim;
- plan-auth admission limits, account checks and all existing release gates
  stay unchanged.

The limit in the approved design is already observed on the shipped path:
#515 recorded administrator startup, late administrator, saved
server-managed and later policy effects, including hooks that act before any
answer or registered dispatch. Excluding project inputs, SDK settings and a
clean cwd does not bind that independently administered policy. A host that
adopts the machine-trust design must disclose this limit and refuse when it
requires the stronger guarantee.

### Resumption, interrupt evidence, and truthful observation

- **Revocation-based registered resume is an investigation, not an approved
  availability change.** [Contract 063](../contracts/063-registered-tool-operation-bridge.md#opt-in-claude-registered-resume--2026-12-23)
  keeps its opt-in same-host lifetime and every default refusal. A
  resumption investigation must demonstrate effective retirement
  independently of tree evidence. A tree observation (`OwnedTreeEmpty`,
  root-only wait or a clean projected fixture) cannot by itself establish
  that the predecessor can no longer act; the investigation must show
  effective retirement plus a distinct fresh admission generation and
  one-use approval before any successor dispatch.
- **Stop intent must stay distinct from write outcome.** The #522 interrupt
  receipt observed an acknowledged interrupt and a provider terminal
  (`error_during_execution` / `aborted_tools`, projected as
  `ProviderFailed`), not proof that a pending or already-dispatched write did
  not happen or did not take effect. Interrupt evidence must report intent,
  acknowledgement and provider terminal separately from an unknown or
  completed write outcome; a cancelled callback with zero dispatches says
  nothing about an already-dispatched mutation.
- **Existing truthful behavior.** [Contract 044](../contracts/044-observable-agent-activity-and-disclosure.md)
  keeps activity identity and lifecycle observation distinct from an effect:
  `Started` does not prove approval or dispatch, and `Completed` does not
  prove a write outcome. [Contract 063](../contracts/063-registered-tool-operation-bridge.md)
  keeps registered tool admission, activity ownership and dispatch/result
  correlation unchanged.

### Remaining evidence

Before any production context API or availability claim, evidence must show:

- a host disclosure naming the machine-policy and hook limit, plus a typed
  refusal when a caller requires stronger guarantees;
- an independent passive-context projection outside Git with typed checkout
  authority, immutable per-session/turn revision and digest, rejection of
  executable and non-passive inputs, canonical registered read/edit
  enforcement, stale-grant and revision refusal, and no silent refresh or
  old cwd migration;
- regression proof that project settings, repo hooks, user/local settings
  and project-originated effects never enter the passive route silently;
- effective-retirement evidence for a revocation-based resume path that
  stands independently of tree evidence and includes a fresh admission
  generation and one-use approval; and
- interrupt evidence that keeps Stop intent, acknowledgement, provider
  terminal and write outcome separate for pending and already-dispatched
  calls.

These requirements change no frozen receipt, matrix cell, availability claim
or release gate. [#514, #515 and #522](#isolated-registered-only-projection)
retain their existing observations.

## Host-selected Claude plan policy

On 2026-12-22 Tom clarified that normal credits managed by the selected
Claude plan account are expected. The host explicitly selects the Claude plan
policy for a trusted workspace. Admit verified native first-party Claude plan
auth at open and resume whether account-managed credits are enabled, disabled,
absent or unknown. Claude handles allowance exhaustion on that same account,
including continuation on credits or a stop during a turn, retry or resume.
Swallowtail adds no balance query, consent prompt, credit purchase or
activation, settings mutation, or account, model or route fallback.

On 2026-12-24 Tom clarified the scope, as relayed by a planning thread:
“Agreed on keeping native choices and transparency.” The product target is
Claude's native sign-in choices with clear billing. This plan policy applies
when the host explicitly selects it. It is not a mandate for every session.
Each sign-in choice stays a separate configured instance and access profile,
with no silent substitution, under [Contract 017](../contracts/017-provider-owned-session-load-replay-and-host-containment.md#delegated-authentication-and-sign-in).
Current source adds no other working auth profile. The clarification grants no
credential custody, fallback, provider contact or distribution claim.

The host supplies the workspace root, action policy and current scoped
delegated lease under [Contract 017's delegated authentication boundary](../contracts/017-provider-owned-session-load-replay-and-host-containment.md#delegated-authentication-and-sign-in).
The lease's scope, reference and audience authorize use of harness-owned
auth for that configured instance. Swallowtail must derive source and
continuity from provider evidence on the exact prepared launch and correlate
it with that lease. The host selects the policy without selecting or asserting
a native account.

| Operation | Minimum provider evidence |
| --- | --- |
| Open | A positive native Claude plan source for the auth that will serve this first-party query at the leased endpoint, before any prompt is sent. Bind the account used at open for a session that will support resume. |
| Resume | Fresh source evidence for the new query plus a provider-backed match to the original account for the resumed session. A provider-enforced same-account check can supply the match without exposing an identifier if it is active on the prepared SDK path and refuses a mismatch before sending a request. |
| Running query | Native enforcement that keeps requests on the bound source and account or fails before using a different one, including during automatic steps and retries. A change signal suffices only if it invalidates the binding before further use. |

Refuse missing, stale or conflicting evidence, direct API-key or Console auth,
cloud or gateway auth, and account drift before admitting the operation.
Unknown credit state leaves the auth decision unchanged.

SDK `0.3.337` / native `2.1.337` provides negative evidence for known API-key
or non-first-party sources. `accountInfo()` reads a cached initialization
record. Its backend and open-string labels establish neither a positive plan
source nor account continuity. The first-turn `system/init` can reveal a
disallowed key source only after the prompt has been queued. Separate CLI
status, retained login, a filtered environment and an opaque delegated lease
cannot fill these gaps. The qualified pair has no established pre-request
same-account check on SDK stream-json resume. The later documented headless
guard is a candidate for separate qualification. Trusted admission remains
unavailable on this pair. [Exact launch proof and native controls](../../research/514-claude-agent-sdk-trusted-subscription-preflight-classifier.md#prepared-launch-evidence-task-445)

SDK `0.3.356` / native `2.1.356` still provides a cached launch snapshot.
The 2.1.341 and 2.1.348 headless guard announcements do not establish that the
prepared stream-json path refuses account drift before sending a request.
The trusted workspace gate needs a positive pre-prompt source, pre-dispatch
resume continuity, and enforcement during automatic steps and retries.
[Current SDK account evidence](../../research/516-claude-agent-sdk-0-3-356-identity.md#account-evidence-on-the-prepared-path)

## Pre-prompt auth evidence contract

`ClaudeAgentSdkSessionHandle::auth_evidence()` lets a host inspect a launched
session before its first prompt. Open, open with receipt, and resume all
return that handle for every selected profile and maintained pair. The call
is local. It sends nothing to the sidecar or provider.

The record keeps three facts apart:

| Fact | Accessor | Source and limit |
| --- | --- | --- |
| Selected profile | `instance_id()`, `access_profile_id()` | The host's own prepared plan. It says what was selected, not what Claude used. |
| Observed auth | `api_key_source()` | Whether this launch's `accountInfo()` snapshot named an API-key source, as a closed enum. An open session has also passed the first-party backend check. |
| Effective billing | `effective_metering()` | `EntitlementMetering::Unknown` in every case through SDK `0.3.356` / native `2.1.356`. |

| `ClaudeAgentSdkApiKeySource` | Meaning |
| --- | --- |
| `NotReported` | The snapshot had no key source field. |
| `NoneReported` | The snapshot said `none`. The SDK uses that for bearer-token and third-party auth too, so it is not evidence of plan auth. |
| `Named` | The snapshot named a key source. The label is withheld and not interpreted, so legacy and unrecognized labels land here too. A host that requires plan auth has grounds to close before prompting. |
| `Inconclusive` | The value was malformed, or the sidecar supplied no usable evidence. |

Rules:

- No supported pre-prompt surface identifies billing. First-party backend
  covers plan and Console auth, plan and token labels are open strings, and
  key absence proves nothing. A named key source is only a label. It does not bind
  the auth or billing of a later request.
- Plan and token labels do not cross into the record. When one accompanies a
  named key source, `Named` stands and billing stays unknown.
- The record is a launch snapshot. It is never re-read or updated, including
  after first-turn `system/init`. Resume takes a new snapshot and makes no
  claim about the original account.
- Evidence comes only from the handle's own launch. No API accepts evidence
  from another session or instance.
- The record changes no admission. Non-first-party and identity-bearing
  results still refuse at open. The host decides whether a named key source or
  unknown billing is acceptable. There is no balance check or fallback.
- Raw labels, account identity, tokens and credential references never enter
  the record or its debug output.

This record does not satisfy the trusted admission gate above, which still
needs a positive plan source.

## Evidence and limits

On the studied SDK `0.3.337` / native `2.1.337` pair, included-only enforcement
throughout a turn was unsupported: no SDK or native control
prevents the same Claude plan login from drawing usage credits during automatic
steps, retries, resume or a settings change, and the app cannot require
server-side refusal before a billable action. The
[Research 514 addendum](../../research/514-claude-agent-sdk-trusted-subscription-preflight-classifier.md#addendum-2026-12-22-included-only-turn-enforcement)
records the controls, scope gaps and missing guarantee under the historical
included-only criterion. The host-selected policy above admits account-managed
credits and gates on auth provenance.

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

The confinement candidate studied in #439 uses a fresh prepared session over a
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

### Frozen paired Linux and Darwin observations

The [durable workspace receipt](claude-agent-sdk-trusted-workspace.json)
retains the sanitized case records, artifact digests, and provenance from
paired run `51086902870` (checkout `a40870f758094c1dbc9032bdf5a525a2bc76419d`,
workflow source context `f693ccbf6aca0103b9ee8888e96b7bdde9d6959b`). Both
workflow artifacts expire on `2026-12-29` (`14:54:03Z` Linux, `17:16:25Z`
Darwin); the committed receipt survives expiry. Restricted defaults remain
unchanged, with no enablement.

| Platform | Job | Artifact | Digest (sha256) | Bytes | Host / container metadata | Non-workspace cases | Failures |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `linux-x64` (`ubuntu-latest`) | [157842927856](https://github.com/inflatable-cookie/swallowtail/actions/runs/51086902870/job/157842927856) | `17559411704` | `cbc97b1fcdea345095d924f0ca7b2f48108f06b4d3ac99559ee600ed324d9976` | `111917` | `ubuntu26` `20261214.36.1`; container `glibc2.41`, host `glibc2.43` | 30 (`mcp-allow`/`mcp-deny`, `0.3.323`–`0.3.337`) | `0` |
| `darwin-arm64` (`macos-15`) | [157842923952](https://github.com/inflatable-cookie/swallowtail/actions/runs/51086902870/job/157842923952) | `17573845967` | `319f54b52ef4d22c9bf3518f64f19cf1559febe0ace8375c9e6d40a6431230c0` | `427173` | `macos15` `20261215.0602.1`; `macOS-15.8.3-arm64-arm-64bit-Mach-O` | 142 (`0.3.325`–`0.3.337`, excluding `0.3.325` `allow`) | `0` |

Both jobs verified the frozen `0.3.317`/`2.1.317` pair against plan
`e177a8267f37f8269533ce82fa20ddd89c1784bc0e37cbcf0efdaa15f1e29502`, recorded
`collection.missingOrExcess: []`, empty `stderr.txt`, and `stdout.json`
matching `result.workspace.cases` across all 12 workspace cases per platform.
The 12 workspace case records are identical on Linux and Darwin:

| Mode | Wrapper | Discovery | Native | Scope |
| --- | --- | --- | --- | --- |
| `fake` (`allow`, `deny`, `sibling`, `restricted`) | `simulated` | `simulated` | `not_attempted` | Owned fake SDK and synthetic stdio peer; no HTTP requests. |
| `wrapper` (`allow`, `deny`, `sibling`, `restricted`) | `official-0.3.317` | `simulated` | `not_attempted` | Official `0.3.317` wrapper and synthetic stdio peer; no HTTP requests. |
| `native` (`allow`, `deny`, `sibling`, `restricted`) | `official-0.3.317` | `observed` | Real `2.1.317` binary | Owned loopback API peer; clean exit `{code: 0, signal: null}` in all four cases. |

Native observations (identical on Linux x64 and Darwin arm64):

| Native case | Instructions visible to owned endpoint | Project skill and reference | Host callbacks (`canUseTool`) | Bash outcome and marker checkpoints |
| --- | --- | --- | --- | --- |
| Project `allow` | Project and `PARENT` (`targetDifferences: ["ambientInstructions"]`) | Listed, `Skill` body returned, `Read` reference returned | `Bash` only (`decision: "allow"`). Neither `Skill` nor `Read` invoked `canUseTool`. | `effectAtRequest: false`, `effectWhilePending: false`, `bashReturned: true`, `bashError: false`, final `effect: true`. |
| Project `deny` | Project and `PARENT` (`targetDifferences: ["ambientInstructions"]`) | Listed, `Skill` body returned, `Read` reference returned | `Bash` only (`decision: "deny"`). Neither `Skill` nor `Read` invoked `canUseTool`. | `effectAtRequest: false`, `effectWhilePending: false`, `bashReturned: true`, `bashError: true`, final `effect: false`. |
| `sibling` | Sibling and `PARENT` (`targetDifferences: ["ambientInstructions"]`) | Project skill absent; no tool calls issued | None (`[]`) | `bashReturned: false`, `bashError: false`, final `effect: false`. |
| `restricted` | No fixture instruction sentinels (`targetDifferences: []`) | Project skill absent; no tool calls issued | None (`[]`) | `bashReturned: false`, `bashError: false`, final `effect: false`. |

Key findings and limits:

- **Auto-allow bypass on `Skill` and `Read`:** In both `allow` and `deny` on
  both platforms, `workspace-skill` (`skillBody: true`) and `workspace-read`
  (`reference: true`) returned `tool_result` entries to the owned loopback
  peer without invoking `canUseTool`, even though the proof driver registers a
  `Read` handler for native cases. Only `Bash` reached the host callback. This
  precludes a per-call approval guarantee for those tools.
- **Parent instruction escape:** User and local instruction decoys were absent
  in all four native cases. `OFFLINE_PARENT_DECOY` (`PARENT`) crossed the
  project and sibling root boundary whenever `settingSources: ["project"]` was
  selected, and was absent in `restricted`. A host-owned projection must bound
  that ancestry. The pinned SDK also declares `claudeMdExcludes` for user,
  project and local memory; its efficacy remains an integration check.
- **Marker timing granularity:** The receipt records boolean checkpoints
  (`effectAtRequest: false`, `effectWhilePending: false`, final `effect`) and
  does not retain wall-clock timestamps.
- **Discrepancies and provenance:** On Linux, `result.os` reports container
  `glibc2.41` while `metadata.platform` reports host `glibc2.43`. GitHub
  Actions reports workflow merge-context SHA
  `f693ccbf6aca0103b9ee8888e96b7bdde9d6959b` separately from actual checkout
  `a40870f758094c1dbc9032bdf5a525a2bc76419d`. The two jobs executed different
  non-workspace `prepared-lifecycle` subsets (30 Linux MCP cases vs 142 Darwin
  cases).

#### Prior Linux-only observation

An earlier Linux-only run at checkout
`3d6a393cdee25486ba8f17ef80aaf3891bf6500c` (workflow source
`04a079e181c7ac98cbbf49e0d8b42c51a0de160b`,
[job 157738063882](https://github.com/inflatable-cookie/swallowtail/actions/runs/51084524007/job/157738063882),
artifact `17558013944`, `112064` bytes, sha256
`ab4862e68f7b3c1652ce377b2d32fed202d8cd2600de799a24e06c0eb0140218`, expires
`2026-12-29T14:42:49Z`) produced the identical `workspace` object as paired
run `51086902870` on Linux. Its initial strict check recorded three failures
in `result.failures` for `ambientInstructions` across `allow`, `deny`, and
`sibling`. The guard at `a40870f758094c1dbc9032bdf5a525a2bc76419d` pins that
exact observation while keeping `ambientInstructions` in `targetDifferences`.
