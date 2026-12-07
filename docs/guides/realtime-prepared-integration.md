# Realtime Prepared Integration

Gemini Live supports a prepared WebSocket media session with asymmetric PCM,
local interruption, one provider-planned rollover, and qualified thinking-level
selection. See [Key Concepts](key-concepts.md) for the shared vocabulary.

## Model Catalogue

`prepare_gemini_models` binds the paginated Gemini Developer API
`models.list` endpoint. It requires a configured-instance revision, approved
endpoint, API-key access profile and evidence, execution host, request
identity, and optional deadline. Call `prepare_catalogue` and then
`list_models` for bounded authenticated discovery. A catalogue entry alone
cannot establish model admission for Live.

## Gemini Live

`prepare_gemini_live` binds the project authorization API-key profile,
Generative Language `v1beta` WebSocket, exact
`gemini-3.1-flash-live-preview` model, and preview support authority.

`GeminiLiveSessionProfileInput::manual_pcm_with_one_rollover` fixes:

- mono PCM16 input at 16 kHz
- mono PCM16 output at 24 kHz
- maximum 32,768-byte chunks
- maximum two serial responses
- exactly one provider-planned connection rollover
- optional operation deadline

`GeminiLiveSessionProfileInput::with_reasoning_mode` adds one optional
thinking level. The route admits exactly `minimal`, `low`, `medium`, and
`high`, and maps them to the qualified setup values `MINIMAL`, `LOW`,
`MEDIUM`, and `HIGH`. Every other value, including `off`, `default`, `xhigh`,
`max`, and any numeric budget, is rejected before endpoint, credential, or
socket work. Nothing is clamped, aliased, or substituted.

`GeminiLiveSessionProfileInput::with_maximum_output_tokens` adds one optional
positive output-token maximum. The route admits exactly `1..=65_536` and maps
the value to setup `generationConfig.maxOutputTokens`. Values above 65,536 are
rejected before endpoint, credential, or socket work. The adapter never
clamps, aliases, invents a default, truncates client-side, or reports an
effective generated length.

`GeminiLiveSessionProfileInput::with_context_window_compression` adds the one
admitted adapter-local compression selection:
`GeminiLiveContextWindowCompression::sliding_window()`. It serializes the
exact top-level setup member
`contextWindowCompression: { slidingWindow: {} }`. This is a provider-default
selection; the adapter does not choose, expose, clamp, or infer token values.
Explicit `triggerTokens` and `targetTokens` forms remain withheld because the
exact accepted numeric domain and model-specific rejection behavior are not
closed.

All three selections are fixed at preparation and immutable for the session:
the same values are sent on the initial setup, on the one planned rollover
setup, and on a fresh working-state restoration. Omission preserves the prior
setup bytes: reasoning keeps the route's fixed `MINIMAL` value and claims no
reasoning capability, output maximum leaves `maxOutputTokens` absent and
claims no `OutputTokenLimit` capability, and compression sends no
`contextWindowCompression` member. An explicit `minimal` selection serializes
identically but is a planned `ReasoningSelection` in the capability profile,
plan, and prepared evidence.

Swallowtail claims qualified dispatch only. The Live surface's setup
acknowledgement carries no fields, so provider acceptance, effective reasoning
depth, thought-summary disclosure, and effective generated length are not
claimed or observable here. The same boundary applies to compression: no
effective trigger, retained-history, duration, token-saving, or semantic
continuity guarantee is claimed. Thought summaries, `includeThoughts`, and
`thinkingBudget` remain out of scope.

The thinking-plus-output-maximum-plus-compression behavior is qualified at its
own exact opaque facade point,
`google.generativelanguage.v1beta.GenerativeService.BidiGenerateContent.thinking-output-max-context-compression-2026-08-23`,
through `GEMINI_LIVE_FACADE_REVISION`. Its private behavior revision is
`gemini.live-preview-manual-pcm-rollover-thinking-output-max-context-compression-v4`,
claim is `gemini.live-preview-window-4`, and prepared model-route revision is
`prepared-4`. Three earlier points remain named and non-executable:
`GEMINI_LIVE_SUPERSEDED_FACADE_REVISION` for the pre-thinking proof,
`GEMINI_LIVE_THINKING_SUPERSEDED_FACADE_REVISION` for the thinking-capable
proof, and `GEMINI_LIVE_OUTPUT_MAXIMUM_SUPERSEDED_FACADE_REVISION` for the
output-maximum proof. None is a supported claim; a plan carrying any of them
is rejected before endpoint, credential, or socket work. Publish a new
configured-instance revision when moving to the current point.

Rollover uses only the latest in-memory resumable handle after provider
`GoAway`, at an idle turn boundary, under the unchanged plan. It is not retry,
unexpected reconnect, stream reattachment, consumer resume, or durable
provider storage. Cancellation and deadline close locally with unconfirmed
provider cancellation truth.

Consumers drain audio, transcript, usage, lifecycle, rollover, and terminal
events continuously. They retain capture, playback, sample conversion,
backpressure, privacy, and played-position truth. Rollover failure invalidates
the connection rather than silently starting a fresh session.

`GeminiPreparedLiveSession::prepare_working_state_restoration` also returns a
fresh realtime handle with connection-state loss. The configured one-rollover
policy remains an in-session idle-boundary mechanism; it does not recover a
session after process loss.

See the compile-tested
[`prepared_live_session` example](../../crates/swallowtail-adapter-gemini/examples/prepared_live_session.rs).

## Preparation Boundary

Each preparation input requires:

- one configured-instance identity and revision
- one exact execution host and host-approved endpoint target
- the adapter-owned access profile with a consumer-selected credential
  reference
- observed or caller-asserted access evidence

The host binds approved endpoint, opaque credential, WebSocket/HTTP, task, and
time services. Swallowtail performs no login, endpoint discovery, model
selection, billing selection, microphone/speaker access, or route fallback.
Gemini uses its project-authorization profile and binds the exact opaque
`gemini.live-facade` revision.

Preparation acquires no endpoint grant or credential and opens no socket.
Each prepared operation exposes its immutable plan, request, access evidence,
low-level driver, and `into_parts` escape hatch.

Live authentication, microphone capture, speakers, browser transports,
ephemeral client tokens, WebRTC, SIP, tools, automatic provider fallback, and
route selection remain downstream or separately gated.

The prepared session covers only the in-memory realtime media operation.
Its resume handle is confined to the planned rollover. Attachments,
structured output, callbacks, and working resources are outside this profile.

## Failures, Promotion, And Validation

Handle failures through portable classification and retain the exact route
diagnostic (`swallowtail.gemini.*`) for support. Do not parse WebSocket payloads, provider
prose, private continuation handles, credentials, or endpoint values.

Promotion requires exact provider facade/model evidence, immutable media,
access, and rollover binding, bounded WebSocket fixtures, cancellation and
connection-lifecycle tests, and route-matrix coverage.

Validate the prepared example without opening sockets:

```sh
effigy validate:focused swallowtail-adapter-gemini
effigy check:examples
```

Live API calls, microphone capture, audio playback, and allowance spend remain
separately operator-gated.
