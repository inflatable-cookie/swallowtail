# Codex native trusted project

The explicit native project posture targets qualified local
`codex.app-server` **0.179.0**. A host-approved canonical checkout is the cwd
and sole declared runtime workspace root. This selects Codex's normal project
instructions and skills. The host reviews and authorizes the checkout and
the native launch configuration before starting app-server.

The local unauthenticated profile requires two observations before thread
open or resume. `account/read` must report an explicit null account with no
user or workspace identity. `getAuthStatus` must report an explicit null
auth method and token. Both must report `requiresOpenaiAuth: true`, because
Codex can return a null account for header-based auth and masks the auth
method when the provider does not require OpenAI auth. Missing, conflicting,
masked or authenticated evidence refuses the launch. The RPCs request no
token or explicit refresh. The host still owns startup inputs and network
authority, and a pump-observed account change invalidates the launch or
session. These observations establish no atomic account continuity.
[Account projection](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/model-provider/src/provider.rs#L710-L750).
[Auth status projection](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/app-server/src/request_processors/account_processor.rs#L1141-L1212).

The plan binds `Ambient` configuration, `AmbientHost` isolation, a read-write
filesystem lease, ambient host network authority and disabled external search.
The route requests Codex's native workspace-write defaults with network and
scratch exceptions disabled. The startup response must echo the selected cwd,
root, approval policy and sandbox settings. Resume also reads the bound
thread without history and checks its retained cwd before attaching. This is policy configuration
evidence. It gives no filesystem, child-process or network containment
guarantee under [Contract 013](../contracts/013-interactive-session-access-policy.md)
and [Contract 017](../contracts/017-provider-owned-session-load-replay-and-host-containment.md).

Under [Contract 033](../contracts/033-harness-configuration-posture.md),
Codex can inherit system, managed, user and trusted-project settings.
Project trust, native AGENTS sources, skills and their references, hooks,
extensions, MCP, execution rules and credentials can affect startup or turns.
A native allow rule can admit a command without prompting and can select a
different executor sandbox. Host approval of this ambient route includes the
authority of those reviewed inputs. The adapter neither writes trust settings
nor enables extensions or injects tools or skill text.

The native posture can retain `Never` or explicitly select
`ConsumerMediated`. The mediated form selects the user reviewer and disables
the granular sandbox, rules, skill, permission and MCP approval categories.
The pinned command policy can still offer review for a dangerous command under
its current permissions. The adapter accepts only the initial local command
callback at the checkout cwd. The command is the provider's display text.
The decision covers the pending callback once. It carries no immutable
executor digest or sandbox attestation. A new retry approval ID, additional
permissions, managed network context, a policy amendment, an ambiguous
command or a session grant remains outside the exchange. The file request
supplies no patch body or effective policy and stays closed. Ordinary native
patches follow the effective launch policy. A denial of a callback cannot
undo effects that occurred before the request.

[Research 515](../../research/515-codex-native-workspace-context.md) records
the pinned discovery observations and the command, patch and retry source
traces. Bounded approval still needs executor-bound one-action evidence in
Contract 013. MP-06 still blocks a verified ChatGPT plan route.

## Executable evidence

The [public prepared consumer fixture](../../../crates/swallowtail-adapter-codex/tests/workspace_discovery/native_authoring.rs)
uses a scripted app-server and one disposable Git checkout. The peer writes a
first draft, requests a local check, waits for a decline with no marker, and
requests a fresh check whose accept runs an inert marker command. It then
revises the draft in the same conversation. It exercises integer and string
request IDs, stale, cancelled and resolved callbacks, wrong root, thread and
turn requests, and replay-free resume under the same plan. The peer owns
those effects. A separate scripted launch replays the pinned header-auth
shape with a null account and proves refusal before thread creation and a
joined app-server. Missing and masked auth observations use the same refusal
path.

The [pinned native startup fixture](../../../crates/swallowtail-adapter-codex/tests/workspace_discovery/native.rs)
uses the Research 515 independent offline guard and the exact Darwin arm64
artifact. It opens and closes both native policies through public preparation
with zero model turns. Research 515 retains discovery and provenance evidence.
The startup observation and pinned command-policy source support the chosen
wire configuration. Native tool execution, model approval behavior and
confinement remain outside this proof.
[Granular rule handling and first-attempt selection](https://github.com/openai/codex/blob/def35dcf1e9d26e96d542cbe87d9db15d088cb6b/codex-rs/core/src/exec_policy.rs#L434-L508).
