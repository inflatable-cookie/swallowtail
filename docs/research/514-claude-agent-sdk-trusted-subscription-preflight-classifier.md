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

## 1 Problem and Integration Boundary

An opt-in trusted Claude workspace session must refuse metered API-key or
external-cloud billing before sending the first prompt at both `open` and
`resume`, and must never invent a subscription-only success case when frozen
SDK evidence cannot prove non-metered billing, while leaving the existing
restricted `claude-agent.sdk` observation behaviour and native authentication
options intact.

To stay separate from concurrent work on the shared sidecar entry asset
(`claude-agent-sdk-sidecar.mjs`), this slice ships a standalone, zero-dependency,
pure ES module (`sidecar/subscription-preflight-classifier.mjs`) with its own
synthetic regression tests wired into the existing `integration` test target.
The module uses no imports, no `process` / `console` / network / filesystem
access, and no literal `forbidden_specifiers` tokens, so it can be inlined into
the single embedded sidecar asset later without changing package assembly or
violating `the_sidecar_asset_can_never_reach_a_credential_bearing_surface`.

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

## 3 Classifier Contract (`swallowtail-claude-subscription-preflight-v1`)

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

Until a future qualified SDK/native release exposes an explicit, frozen,
pre-prompt billing-mode guarantee that excludes pay-as-you-go usage credits and
overage, this classifier refuses `firstParty` non-metered-looking records with
`billing_mode_unverifiable` (`category: "uncertain"`).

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

## 6 Synthetic Verification

Covered by `tests/claude_agent_sdk_subscription_preflight.rs` inside the
existing `integration` test target:

- static source audit verifying zero imports, zero runtime I/O/logging hooks,
  and compatibility with `protocol.json` `forbidden_specifiers`;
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
- missing, conflicting, malformed, and prototype-inherited fail-closed matrix;
- identifier-trap (`email`/`organization` throwing getters) and non-secret
  sentinel non-leakage verification with empty stderr check.
