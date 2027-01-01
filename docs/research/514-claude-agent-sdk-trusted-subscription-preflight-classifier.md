# Research 514: Claude Agent SDK Trusted Subscription Preflight Classifier

Date: 2026-12-22
Scope: `swallowtail-adapter-claude-agent` internal preflight classifier
([`subscription-preflight-classifier.mjs`](../../crates/swallowtail-adapter-claude-agent/sidecar/subscription-preflight-classifier.mjs))
and synthetic regression suite
([`claude_agent_sdk_subscription_preflight.rs`](../../crates/swallowtail-adapter-claude-agent/tests/claude_agent_sdk_subscription_preflight.rs))
Authority: frozen `@anthropic-ai/claude-agent-sdk` `0.3.284..=0.3.337`
declarations and sidecar fixtures ([Research 278](./278-claude-agent-sdk-route-evidence.md),
[Research 420](./420-claude-agent-sdk-0-3-295-qualification.md),
[Research 505](./505-claude-agent-sdk-0-3-337-identity.md));
official Anthropic public documentation cited in §5.

No live provider turn, account, credential, user data, paid call, release,
waiver, public API change, or shared entry-asset edit occurred in this work.

## Prepared launch evidence (task 445)

The Desktop audit at `c1bee79cd0` found separate CLI status, retained login,
environment filtering and a static delegated lease. None report the auth used
by the SDK child. Under [Contract 017](../knowledge/contracts/017-provider-owned-session-load-replay-and-host-containment.md#delegated-authentication-and-sign-in)
the lease authorizes the configured instance and endpoint. The
[trusted workspace contract](../knowledge/operations/claude-agent-sdk-trusted-workspace.md#host-selected-claude-plan-policy)
requires Swallowtail to derive provenance from the launched query. The host
owns root, policy and lease.

### Exact pair and supported controls

The official [SDK 0.3.337 release](https://github.com/anthropics/claude-agent-sdk-typescript/releases/tag/v0.3.337)
pairs with native `2.1.337`. The npm wrapper tarball matched
`1f83c81579465d1a641ae76cc6d34b1a0cc3c1a87f73eeb61e5265d4f2e704b2`
(SHA-256). The [frozen inventory](../../crates/swallowtail-adapter-claude-agent/tests/fixtures/claude-agent-sdk-0.3.337/dist-inventory.json)
also binds the executed `sdk.mjs`. The native version and declarations were
reviewed through [Research 505](./505-claude-agent-sdk-0-3-337-identity.md)
and the frozen artifacts. Only the wrapper was executed, against a synthetic
stdio peer.

| Surface | Evidentiary limit |
| --- | --- |
| `query.accountInfo()` and `initializationResult()` | The wrapper resolves `(await this.initialization).account` on each account call. `AccountInfo` has six optional fields and no stable account reference, account comparison, or freshness marker. A second call reads the same launch snapshot. Known cloud/gateway and key sources remain reasons to refuse. |
| Experimental `get_usage` control | The 0.3.337 declaration describes `subscription_type` as a Claude.ai plan label or null for API-key and third-party sessions. `rate_limits_available` describes plan-window availability and can be false with missing profile scope. The usage reply is a potential source observation from the same query. The SDK marks the API unstable, and the reply carries neither an account binding nor a guarantee about the auth that will serve a model request. |
| `system/init` and `credential_expires_at` | The first init is consumed after the sidecar queues a prompt. The closed `ApiKeySource` values can expose a disallowed key then. An expiry on a result arrives even later and describes the login's known end, with early revocation undetected on this pair. Neither surface binds pre-prompt auth to the launch. |
| `forceLoginMethod` and `forceLoginOrgUUID` | The method constrains login selection on supported paths. Managed organization pins check claude.ai organization membership at startup, within which different accounts can sign in. Saved Console credentials and Anthropic profiles have different coverage. The prepared sidecar sends no auth pin and receives no effective-policy receipt. [Authentication](https://code.claude.com/docs/en/authentication#restrict-login-to-your-organization) |
| `Options.settings` and `managedSettings` | The frozen SDK puts `settings` in the flag tier. Parent `managedSettings` is filtered and subordinate to admin policy. Passing a value is not evidence that the native process enforced it against its effective auth. [Parent settings precedence](https://code.claude.com/docs/en/settings-reference#parentsettingsbehavior) |
| `allowedProviders` and `enforceAnthropicSignIn` | Machine-managed provider policy can refuse a disallowed backend on its next request. The `anthropic` choice spans plan and Console auth. The separate managed sign-in requirement can also accept Enterprise Admin Console sign-in. Neither control pins an individual plan account. [Provider restrictions](https://code.claude.com/docs/en/authentication#restrict-which-api-providers-a-machine-may-use), [managed sign-in](https://code.claude.com/docs/en/settings-reference#enforceanthropicsignin) |
| `resume` and `auth_status` | The resume ID selects a transcript. The auth event reports authentication progress, output and an optional error. On `2.1.337`, these SDK surfaces give no established same-account pre-request check or running-query invalidation. [SDK resume](https://code.claude.com/docs/en/agent-sdk/sessions#resume-by-id) |

Open needs a positive effective native plan source for this launch and
endpoint before sending a prompt. A resumable session also needs a binding
to the account used at open. Resume needs a fresh source check plus a
provider-backed match to that account. An active native check that refuses a
mismatch before any request can establish the match. An opaque reference
is sufficient only when it comes from the provider and carries documented
account equality semantics.
A running query needs an immutable binding or native refusal before any
request can use changed auth, including within a turn. A separate status
sample, identity labels, a hash of those labels or a prompt-time observation
cannot supply these guarantees. Credit state stays with Claude.

### Native account-switch protections

Static inspection of the Darwin arm64 `2.1.337` binary confirmed a resume
refusal path whose surrounding messages address organizations with limited
conversation retention. Separate account-dialog checks use feature flags
with false defaults and honor `CLAUDE_CODE_DISABLE_ACCOUNT_DIALOG`. The native
archive and binary matched the frozen identity ledger and the wrapper
manifest. Static findings establish the presence of conditional code. The
binary was not executed and neither check was shown to be active on this
pair's prepared SDK stream-json resume. [Frozen identity ledger](../../crates/swallowtail-adapter-claude-agent/tests/fixtures/claude-agent-sdk-0.3.337/identity.json)

- `2.1.339` documents an interactive prompt before continuing on a different
  account or organization. [Claude Code 2.1.339](https://code.claude.com/docs/en/changelog#2-1-339)
- `2.1.341` documents a rolling rollout of refusal in `claude -p` before
  continuing a session started on another account or API key.
  `--allow-account-switch` and `CLAUDE_CODE_DISABLE_ACCOUNT_DIALOG=1` bypass
  that protection. SDK `0.3.341`, released December 9, pairs with this native
  version. [Claude Code 2.1.341](https://code.claude.com/docs/en/changelog#2-1-341),
  [CLI flags](https://code.claude.com/docs/en/cli-reference#cli-flags),
  [error reference](https://code.claude.com/docs/en/errors),
  [SDK 0.3.341](https://github.com/anthropics/claude-agent-sdk-typescript/releases/tag/v0.3.341)
- `2.1.348` documents a headless refusal when a Claude plan session would
  continue using a Console API key. [Claude Code 2.1.348](https://code.claude.com/docs/en/changelog#2-1-348)

The headless guard is the leading resume-continuity candidate. A separate
qualification must show that it is active on the exact prepared SDK
stream-json launch, permits a same-account resume, and refuses drift before
any request can send the new prompt or prior history. The check guards entry
to an existing transcript. Open still needs positive plan-source evidence
and a running query still needs enforcement against later auth changes.

### Executable limitation

The [account-source regression](../../crates/swallowtail-adapter-claude-agent/tests/native_proof_support/account_source.rs)
launches the shipped sidecar. A test-only SDK entry runs the private classifier
on that query's actual account record and returns the record to the existing
readiness check. The proof caller withholds input after refusal and checks
that the joined peer saw zero user frames. A restricted control sends one
synthetic prompt and establishes the fixture session ID used by both resumes.
The proof entry has no identity or lease-verification callback.

- Direct API-key and saved Console-key evidence refuse as metered. Cloud
  provenance refuses as non-first-party. An unrecognized token source
  refuses as uncertain.
- A plausible plan and a synthetic keyless Console counterexample share the
  same bounded observations and both refuse. The fixture demonstrates the
  limits of the declared record. It makes no claim about the labels a real
  Console run emits. [Keyless Console sign-in](https://code.claude.com/docs/en/authentication#sign-in-without-an-api-key)
- The peer changes from no key to an API key after initialization and
  acknowledges an unrelated control. A second `accountInfo()` classification
  still sees the original snapshot. A separate resume with simulated account
  drift produces the same evidence as a same-account resume. Both refuse
  before a prompt with the original session ID available.
- With credits absent, enabled or disabled, the plan snapshot has the same
  decision. The existing classifier's positive controls independently show
  that credit state does not affect admission when the required evidence
  is supplied synthetically.

Ordinary integration runs this proof with the owned wire SDK. To repeat
against the official wrapper, set `SWALLOWTAIL_CLAUDE_ACCOUNT_PROOF_SDK` to
the extracted pinned `sdk.mjs` before running
`effigy validate:claude-agent-sdk-native-proof-harness`. The fixture checks
the file digest before importing it, clears the launched environment, and
supplies only the owned peer as the native executable. The proof adds no
prepared route or public switch.

## Claude plan source admission (task 443, 2026-12-22)

The [host-selected Claude plan policy](../knowledge/operations/claude-agent-sdk-trusted-workspace.md#host-selected-claude-plan-policy)
supersedes the included-only classifier criterion below. The pre-prompt
evidence in §2 and the included-only control findings in the addendum still
apply. The frozen account record cannot verify the effective native login or
establish included-only billing. Usage credits managed by the selected
account are compatible with verified Claude plan auth.

The private v2 classifier accepts the existing `AccountInfo` input and a
bounded verification result in `options.delegatedAuth`. Its closed fields describe
the check's `phase`, verified auth `source`, and launch/account `binding`.
Admission requires the current open or resume phase,
`source: "native_claude_plan"`, `binding: "matched"`, and SDK backend
`firstParty` with no disqualifying source evidence. Task 443 anticipated a
host-supplied verdict. The [prepared launch review above](#prepared-launch-evidence-task-445)
found no supported way for the host to make that assertion. The verification
must come from the provider on the launched query, correlated with the
lease. The qualified pair provides no such producer. The classifier takes
no identity or credential bytes.

Definite SDK API-key, cloud and gateway evidence still disqualifies first.
Legacy key sources and unverified token-source values remain uncertain.
The optional init observation can disqualify a known source but cannot supply
advance authority for streamed prompts. Verified evidence for direct Console
API auth, conflicting source or account drift gives a bounded refusal.
Absent, malformed, wrong-phase or inconclusive provider-backed evidence also
refuses. Open-string subscription labels and credit state are outside the
decision. `billing_mode_unverifiable` is retired for this policy.

Offline fixtures cover both phases, including identical admission through
changes in credits or allowance, synthetic verified evidence that cannot override
disallowed SDK sources, legacy/no-key uncertainty and non-custody. Sidecar
stream fixtures exercise provider continuation and stop after mid-turn
exhaustion. The source classifier remains private pending prepared integration.

## 1 Original Problem and Integration Boundary

The original opt-in criterion required a pre-prompt refusal for metered
API-key and external-cloud billing at both `open` and `resume`. Admission
required affirmative included-only proof from the frozen SDK. The classifier
was separate from restricted `claude-agent.sdk` readiness.

To stay separate from concurrent work on the shared sidecar entry asset
(`claude-agent-sdk-sidecar.mjs`), this slice ships a standalone, zero-dependency,
pure ES module (`sidecar/subscription-preflight-classifier.mjs`) with its own
synthetic regression tests wired into the existing `integration` test target.
The module uses no imports, no `process` / `console` / network / filesystem
access, and no executable or credential-bearing forbidden specifier. Its two
known non-secret SDK provenance labels (`ANTHROPIC_API_KEY` and
`apiKeyHelper`) are explicit data-only comparison strings: the classifier
source guard admits only their exact label definitions and rejects any other
use or executable access. The module remains standalone and compatible with
current packaging and
`the_sidecar_asset_can_never_reach_a_credential_bearing_surface` while it is
not inlined. That shipped-sidecar guard scans `claude-agent-sdk-sidecar.mjs`
for raw forbidden-specifier substrings with no inert-definition exemption, so
inlining this transparent module verbatim later would fail it unless the
guard or contract is explicitly updated.

## 2 Frozen SDK Evidence Surface

Across qualified `@anthropic-ai/claude-agent-sdk` `0.3.284`, `0.3.295`, and
`0.3.337`, `sdk.mjs` returns the initialize response's `account` record as-is:

| Surface | Frozen type / semantics | Timing |
| --- | --- | --- |
| `AccountInfo.apiProvider` | Closed 8-member union: `'firstParty' \| 'bedrock' \| 'vertex' \| 'foundry' \| 'anthropicAws' \| 'anthropicGoogleCloud' \| 'mantle' \| 'gateway'`. Declared: Anthropic OAuth login only applies when `'firstParty'`. | Available before first prompt via `query.accountInfo()` at `open` and `resume`. |
| `AccountInfo.subscriptionType` | Open `string?`. No closed union or billing guarantee in frozen `sdk.d.ts`. | Before first prompt. |
| `AccountInfo.tokenSource` | Open `string?`. No closed union or billing guarantee in frozen `sdk.d.ts`. `ANTHROPIC_AUTH_TOKEN` identifies a bearer-token source, which by itself does not establish billing. | Before first prompt. |
| `AccountInfo.apiKeySource` | Open `string?` on `AccountInfo`. | Before first prompt. |
| `AccountInfo.email`, `AccountInfo.organization` | Contract 057 restricted identifiers. Never read, stored, logged, or returned. | Before first prompt. |
| `SDKSystemMessage.apiKeySource` | Closed 9-member `ApiKeySource` union ([Research 278 §5](./278-claude-agent-sdk-route-evidence.md#5-credential-non-custody)). Frozen comments identify **three current metered API-key sources** (`ANTHROPIC_API_KEY`, `apiKeyHelper`, `/login managed key`), describe `none` as absence of an API key even for bearer-token or third-party auth, and mark `user`, `project`, `org`, `temporary`, and `oauth` as **legacy** values current CLIs never emit on that surface. | Arrives only on the first turn stream **after** `pushInput()` queues the first prompt. |
| `SDKRateLimitInfo.overageEnabled` | Declared on `SDKRateLimitInfo` (`0.3.295` `sdk.d.ts:5691`, `0.3.337` `sdk.d.ts:6506`), **not** on pre-prompt `AccountInfo`. | Rate-limit event surface, not pre-prompt `AccountInfo`. |

Existing `accountProjection()` in `claude-agent-sdk-sidecar.mjs` gates only on
`apiProvider === "firstParty"` and collapses `subscriptionType`, `tokenSource`,
and `apiKeySource` to presence booleans (`*Present`). Existing resume
`system/init` checks run after the first prompt is queued. Neither proves
subscription-only non-metered billing before the first prompt.

## 3 Historical Classifier Contract (`swallowtail-claude-subscription-preflight-v1`)

Entry point: `classifySubscriptionPreflight(account, options = {})`, where
`options` accepts `{ phase?: "open" | "resume", systemInit?: unknown }`.

### Provenance classification and precedence

1. **Established metered evidence first** (always takes precedence over missing,
   unrecognized, or malformed unrelated fields, including missing/unknown
   `apiProvider` or a malformed optional `systemInit`):
   - `apiProvider` in `bedrock`, `vertex`, `foundry`, `anthropicAws`,
     `anthropicGoogleCloud`, `mantle`, `gateway` → refuse
     `metered_non_first_party_provider` (`category: "metered"`).
   - `account.apiKeySource` or `systemInit.apiKeySource` in the three current
     metered `ApiKeySource` values (`ANTHROPIC_API_KEY`, `apiKeyHelper`,
     `/login managed key`) → refuse `metered_api_key_source`
     (`category: "metered"`).
2. **Missing or malformed containers / options**:
   - invalid `phase` or non-object `options` / `systemInit` →
     `account_evidence_malformed` (`category: "uncertain"`).
   - missing or non-object `account` → `account_evidence_missing`
     (`category: "missing"`).
3. **Backend provenance**:
   - absent own-property `apiProvider` (inherited prototype properties are
     ignored via `Object.hasOwn`) → `api_provider_missing` (`category: "missing"`).
   - non-string `apiProvider` → `account_evidence_malformed` (`category: "uncertain"`).
   - unrecognized string `apiProvider` → `api_provider_unrecognized`
     (`category: "uncertain"`).
4. **Field-level validation, legacy, and open-string handling**:
   - non-string `apiKeySource`, `tokenSource`, or `subscriptionType` →
     `account_evidence_malformed` (`category: "uncertain"`).
   - unrecognized `account.apiKeySource` or missing/unrecognized
     `systemInit.apiKeySource` → `api_key_source_unrecognized` /
     `system_init_api_key_source_unrecognized` (`category: "uncertain"`).
   - legacy `ApiKeySource` values (`user`, `project`, `org`, `temporary`,
     `oauth`) on `account.apiKeySource` or `systemInit.apiKeySource` →
     `legacy_api_key_source` (`category: "uncertain"`), including when paired
     with `apiKeySource: "none"` or open-string `tokenSource: "none"` (frozen
     `ApiKeySource` comments allow `none` for OAuth without an API key and
     identify `oauth` as legacy, so these combinations do not establish a
     provenance conflict).
   - open-string `tokenSource` values outside `{"none", "oauth"}` (including
     bearer-token sources such as `ANTHROPIC_AUTH_TOKEN`, which do not by
     themselves establish billing) → `token_source_unverified`
     (`category: "uncertain"`).
5. **Missing vs unverifiable pre-prompt billing evidence**:
   - absent `subscriptionType` (including `firstParty` alone, `apiKeySource: "none"`
     alone, or `tokenSource: "oauth"` alone) → `subscription_evidence_missing`
     (`category: "missing"`).
   - empty or whitespace `subscriptionType` → `account_evidence_malformed`
     (`category: "uncertain"`).
   - all remaining `firstParty` records (e.g. `firstParty` + `subscriptionType: "max"`
     + `tokenSource: "oauth"` + `apiKeySource: "none"`) → **refuse closed** with
     `billing_mode_unverifiable` (`category: "uncertain"`). No synthetic `allow`
     case is invented.

### Bounded non-secret refusal table

Every output object and nested `evidence` record is `Object.freeze`'d and
contains only closed-set enum tags. Raw input values, secrets, paths, `email`,
and `organization` never appear in any result.

| Refusal code | Category | Meaning |
| --- | --- | --- |
| `metered_non_first_party_provider` | `metered` | `apiProvider` is a known 3P cloud or gateway backend. |
| `metered_api_key_source` | `metered` | `account.apiKeySource` or `systemInit.apiKeySource` is one of the three current metered `ApiKeySource` values. |
| `account_evidence_missing` | `missing` | `account` is null, undefined, array, or non-object (and no metered `systemInit` fired first). |
| `account_evidence_malformed` | `uncertain` | Invalid `phase`, non-object `options`/`systemInit`, non-string field type, or empty `subscriptionType`. |
| `api_provider_missing` | `missing` | Own `apiProvider` absent. |
| `api_provider_unrecognized` | `uncertain` | `apiProvider` is outside the closed 8-member SDK union. |
| `api_key_source_unrecognized` | `uncertain` | `account.apiKeySource` is outside the frozen 9-member `ApiKeySource` set. |
| `system_init_api_key_source_unrecognized` | `uncertain` | Supplied `systemInit` has missing or unrecognized `apiKeySource`. |
| `auth_source_conflict` | `conflicting` | Reserved for contradictory provenance established by frozen SDK evidence (not emitted for legacy `oauth`/`none` or open-string `tokenSource` combinations). |
| `legacy_api_key_source` | `uncertain` | `account.apiKeySource` or `systemInit.apiKeySource` is one of the five legacy `ApiKeySource` values (`user`, `project`, `org`, `temporary`, `oauth`). |
| `token_source_unverified` | `uncertain` | Open-string `account.tokenSource` is outside `{"none", "oauth"}` (including `ANTHROPIC_AUTH_TOKEN`); billing is not established by frozen evidence. |
| `subscription_evidence_missing` | `missing` | `account.subscriptionType` is absent (`firstParty`, `none`, or `oauth` alone never proves subscription). |
| `billing_mode_unverifiable` | `uncertain` | No proven metering or conflict fired, but frozen SDK `0.3.284..=0.3.337` `AccountInfo` cannot affirmatively prove subscription-only non-metered billing before first prompt. |

## 4 Proven Gap: Why Pre-Prompt Subscription-Only Admission Is Impossible Today

On frozen `@anthropic-ai/claude-agent-sdk` `0.3.284..=0.3.337`, affirmative
pre-prompt proof of subscription-only non-metered billing is **not possible**
from `AccountInfo` (or `system/init`):

1. **Open-string `AccountInfo` fields**: `sdk.mjs` passes the initialize
   `account` object through verbatim, and `sdk.d.ts` declares `subscriptionType`,
   `tokenSource`, and `apiKeySource` as optional open strings with no closed
   billing-mode enum. Synthetic fixture strings (`"max"`, `"oauth"`) and public
   marketing plan names do not prove native wire semantics or billing state.
2. **Pay-as-you-go usage-credit fallthrough**: Anthropic's
   [usage-credit documentation](https://support.claude.com/en/articles/12429409-manage-usage-credits-for-paid-claude-plans)
   shows that paid Claude plan sign-in can still fall through to pay-as-you-go
   usage credits. `overageEnabled` is declared on `SDKRateLimitInfo` (`0.3.295`
   `sdk.d.ts:5691`, `0.3.337` `sdk.d.ts:6506`), not on pre-prompt `AccountInfo`.
3. **`none` is not non-metered proof**: frozen `ApiKeySource` comments define
   `none` as absence of an API key even for bearer-token or third-party auth.
4. **Post-prompt `system/init` timing**: in streaming-input sessions,
   `SDKSystemMessage` (`system/init`) arrives only after the first user turn is
   queued, so it cannot supply pre-prompt proof at `open` or `resume`.

Under the original included-only criterion, the classifier returned
`billing_mode_unverifiable` (`category: "uncertain"`) for otherwise eligible
`firstParty` records because this pre-prompt guarantee was unavailable.

## 5 Billing vs Distribution Distinction (Official Sources)

Official Anthropic documentation separates **how usage is billed** from **who
may distribute or embed consumer OAuth logins**. This record documents that
distinction factually and draws **no distribution conclusion**.

1. **Official Claude Agent SDK overview**
   ([code.claude.com/docs/en/agent-sdk/overview](https://code.claude.com/docs/en/agent-sdk/overview)):
   points to API-key setup for SDK applications and addresses third-party login
   / distribution boundaries.
2. **Anthropic API-key environment-variable precedence**
   ([support.claude.com/en/articles/12304248-manage-api-key-environment-variables-in-claude-code](https://support.claude.com/en/articles/12304248-manage-api-key-environment-variables-in-claude-code)):
   documents API-key environment-variable precedence in Claude Code.
3. **Claude Code legal and compliance**
   ([code.claude.com/docs/en/legal-and-compliance](https://code.claude.com/docs/en/legal-and-compliance)):
   addresses terms of service and distribution/product boundaries for consumer
   OAuth credentials versus commercial/third-party products and API billing.
   That is a legal and product-distribution boundary, separate from whether a
   local session's runtime auth provenance is metered API-key billing or
   subscription OAuth.
4. **Anthropic Help Center articles 15036540 and 12429409**
   ([Use the Claude Agent SDK with your Claude plan](https://support.claude.com/en/articles/15036540-use-the-claude-agent-sdk-with-your-claude-plan),
   rechecked in [Research 278 §1](./278-claude-agent-sdk-route-evidence.md#1-subscription-authority)
   and [Research 505](./505-claude-agent-sdk-0-3-337-identity.md#subscription-authority);
   [Manage usage credits for paid Claude plans](https://support.claude.com/en/articles/12429409-manage-usage-credits-for-paid-claude-plans)):
   address **billing** for Claude plans — stating that the paused
   subscription-draw behavior still draws from subscription usage limits while
   also describing linked Console API credits and pay-as-you-go usage credits
   on paid plans. Both are provisional policy prose, not a permanent entitlement
   or a distribution ruling.

**Boundary**: this classifier addresses only the **technical pre-prompt billing
provenance check** (refusing proven metered API keys and 3P/gateway backends as
`metered`, and refusing missing, conflicting, legacy, unverified, malformed,
and unverifiable billing-mode records closed before the first prompt). It makes
no legal or distribution claim and authorizes no third-party product
distribution posture.

## 6 Original Synthetic Verification

Covered by `tests/claude_agent_sdk_subscription_preflight.rs` inside the
existing `integration` test target:

- static source audit verifying zero imports, zero runtime I/O/logging hooks,
  exact inert data-only definitions for the two non-secret provenance labels,
  negative controls for forbidden environment or helper access, and
  compatibility with `protocol.json` `forbidden_specifiers`;
- runtime trap confirming classification never reads `process.env` or resolves
  a credential helper while preserving the metered-source classifications;
- fail-closed unverifiable-billing matrix across `open` and `resume` proving
  `firstParty` + plan label + `oauth` / `none` refuses with
  `billing_mode_unverifiable` (`uncertain`) and never invents an `allow` case;
- metered refusal and mixed-record precedence matrix across all 7
  non-first-party providers and all 3 current metered `ApiKeySource` values,
  including missing/unknown `apiProvider`, `account: null` with metered
  `systemInit`, and malformed optional `systemInit` / `options`;
- legacy `ApiKeySource` (`user`, `project`, `org`, `temporary`, `oauth`) and
  open-string `tokenSource` (`ANTHROPIC_AUTH_TOKEN`, `claudeAi`, etc.) matrix
  proving bounded `uncertain` refusal without claiming proven metering;
- missing, malformed and prototype-inherited inputs, including bounded
  uncertainty for legacy OAuth/no-key combinations;
- identifier-trap (`email`/`organization` throwing getters) and non-secret
  sentinel non-leakage verification with empty stderr check.

## Addendum (2026-12-22): Included-only turn enforcement

This addendum reuses Research 505, Research 420 erratum and the Research 514
classifier; it repeats no account-label work and adds no numbered research.
The reviewed pair is the exact qualified SDK `0.3.337` / native `2.1.337`.
The reacquired wrapper tarball matched SHA-256
`1f83c81579465d1a641ae76cc6d34b1a0cc3c1a87f73eeb61e5265d4f2e704b2`; the
reacquired Darwin arm64 and Linux x64 native archives matched their fixture
integrities and binary SHA-256s (`75b51a9f...57f` and `e102f575...282`).
Both native binaries were inspected statically; neither was executed. Official
Anthropic documentation was read on 2026-12-22. No live turn, account,
credential, runtime, default, release or repin change occurred.

### Decision

This decision records the original included-only criterion. The
[Claude plan source policy above](#claude-plan-source-admission-task-443-2026-12-22)
supersedes its admission conclusion.

No supported control on this pair lets an application require included-only
server-side enforcement before any billable action throughout a turn. The
standalone preflight classifier refused API-key and external-cloud sources.
The preflight could not prove that a Claude plan login cannot draw pay-as-you-go
usage credits, and no SDK, native or request control can make Anthropic refuse
that fallthrough before a model request. Anthropic's [Use the Claude Agent SDK
with your Claude plan](https://support.claude.com/en/articles/15036540-use-the-claude-agent-sdk-with-your-claude-plan)
(rechecked 2026-12-22) still says Agent SDK usage draws from subscription
limits; it does not exclude the usage-credit fallthrough under the same login.

### Controls and transition gaps

| Surface | Exact evidence | Gap |
| --- | --- | --- |
| `Options.maxBudgetUsd` | `0.3.337` `sdk.d.ts:2110-2115` (local USD cap and `error_max_budget_usd`); `sdk.d.ts:6524-6533` (cumulative estimate, not a billing statement; cap counts spend since this `query()` call started or last `/clear`); official [agent loop](https://code.claude.com/docs/en/agent-sdk/agent-loop) says the check runs after responses arrive, can overshoot by one response plus subagent spend, and `/clear` resets it. | Meters catalog/list or managed `modelPricing` estimates (`sdk.d.ts:8031`), not subscription allowance or usage credits. It is post-response, per `query()` lifecycle, and does not stop the provider switching the next request to credits. Resume, retry, settings change and mid-turn automatic steps can cross the reset boundary. |
| `DISABLE_EXTRA_USAGE_COMMAND` | Present in both `2.1.337` binaries. Its only consumer returns false before the `/usage-credits` command is offered; it is not an account or request switch. Official [costs](https://code.claude.com/docs/en/costs) says `/usage-credits` opens Settings > Usage to enable or disable credits, view balance and spend, or request an organization admin action. | Hides a UI command. It does not disable usage credits or overage on the account, and it does not refuse a credit-billed request. |
| Account controls | Official [usage credits](https://support.claude.com/en/articles/12429409-manage-usage-credits-for-paid-claude-plans) puts enable/disable, monthly spend limit and balance in Claude Settings > Usage; org admins own org spend limits. SDK `Settings` pins `forceLoginMethod` (`sdk.d.ts:9802-9804`) and `allowedProviders` (`sdk.d.ts:9830-9832`) for sign-in/provider, not billing mode. `AccountInfo` remains open-string (section 2 above). | The same Claude login can have credits enabled, disabled, or changed by the user or admin during a turn. No SDK option, settings key, control request or app API atomically forces credits off or asks the server to reject credit draw. |
| Rate-limit events | `rate_limit_event` carries `status`, `rateLimitType` including `seven_day_overage_included` and `overage`, `overageStatus`, `overageDisabledReason`, `isUsingOverage`, `overageInUse`, `overageEnabled`, and `errorCode: credits_required` (`sdk.d.ts:6481-6517`). Research 420 erratum places `overageEnabled` on this event surface, not `AccountInfo`; the sidecar forwards only active-turn `status`. | Notification after the provider decision. `overageStatus: allowed/allowed_warning` means paid extra usage covers overflow, not that no charge occurs. It cannot veto the first credit-billed request, can arrive mid-turn or between turns, and does not prove pre-prompt or per-request included-only state. |
| `taskBudget`, `maxTurns` | `taskBudget` is an alpha API-side token pacing budget sent as `output_config.task_budget` (`sdk.d.ts:2117-2126`); `maxTurns` caps turns (`sdk.d.ts:2108-2111`). | Neither is a billing-mode gate or included-allowance cutoff. |
| Hooks and callbacks | `canUseTool` gates tools. The frozen hook list has `PreToolUse`, `UserPromptSubmit` and `PostToolBatch` but no pre-model-request billing hook (`sdk.d.ts:1046,1080`); `PostToolBatchHookSpecificOutput` only adds context (`sdk.d.ts:2869-2878`). | Tool or prompt approval cannot veto every model request inside the automatic multi-step loop, subagents or retries, or attest whether a request is included-plan or credit-billed. |
| Automatic continuation | `Settings.autoContinueAtUsageLimit` waits for a claude.ai usage-limit reset and continues automatically (`sdk.d.ts:10485-10487`); both `2.1.337` binaries contain the `quota-auto-resume` state and re-prompt path. Official [costs](https://code.claude.com/docs/en/costs) says v2.1.234 or later can wait and continue after reset and managed settings control auto start. | It runs only after a usage limit stops the session. With usage credits enabled, official [usage credits](https://support.claude.com/en/articles/12429409-manage-usage-credits-for-paid-claude-plans) says the next request switches to pay-as-you-go and keeps working, so there is no stop/reset gate before the billable action. |
| Usage report | Experimental read-only `usage_EXPERIMENTAL_MAY_CHANGE_DO_NOT_RELY_ON_THIS_API_YET` (`sdk.d.ts:3470-3479`) reports session totals and plan limits, including `extra_usage.is_enabled`, `monthly_limit` and `used_credits` (`sdk.d.ts:7216-7285`); values can be null without profile scope. | Observation only, explicitly experimental, and not a precondition or server-enforced lock. State can change mid-turn and the call cannot block a request. |
| Retries, resume and open | `SDKAPIRetryMessage` reports attempts (`sdk.d.ts:4017-4038`); `CLAUDE_CODE_MAX_RETRIES` and retry-watchdog environment controls change retry waits on `2.1.337`. `resume` starts a new `query()` lifecycle (`sdk.d.ts:2296-2301`); open and resume preflight still depend on `AccountInfo`. | Each retry is another billable-capable provider request. Resume is a new query budget lifecycle and may use a changed account credit setting. Preflight cannot prove included-only billing, and no retry control selects included-only mode. |

**Exhaustion within a multi-step turn.** Official [agent loop](https://code.claude.com/docs/en/agent-sdk/agent-loop) states that tool results feed back to Claude and steps repeat until a response has no tool calls, without yielding control. When included usage is exhausted mid-turn with credits enabled, the next model request can draw credits under the same login. Rate-limit events, `maxBudgetUsd` and hooks arrive after or outside that request boundary, so none prevents the first billable action. With credits disabled, the documented pay-as-you-go switch does not apply, but the app cannot pin that account state or prove it before every request.

**Settings change.** Account usage-credit enablement, spend limits and admin policy live outside the SDK session; `applyFlagSettings`/`updateSettings` cannot write them (`sdk.d.ts:3370-3385`). An external change during a turn, retry, pause or resume is therefore not invalidated by any session-bound token, and no pre-request recheck can close the race.

### Missing guarantee and unblock

The missing guarantee is a server-enforced, session-bound included-only billing mode that refuses every model request at or beyond the included plan allowance without falling through to usage credits or overage, atomically across automatic tool steps, subagents, classifier calls, retries, settings changes, resume and open, plus a frozen pre-request or account signal that proves the mode is active. Anthropic would need to expose and document that mode (or an app-settable account prohibition on usage credits) with a dedicated server refusal, and a future qualified SDK/native pair would need frozen declarations and proof across those transitions. Neither `DISABLE_EXTRA_USAGE_COMMAND` nor `autoContinueAtUsageLimit` qualifies as an included-only control.
