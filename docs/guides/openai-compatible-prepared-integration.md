# OpenAI-Compatible Chat

Use `openai-compatible.chat` for one streamed text turn on a server the host
has approved. Select an endpoint and an exact model on every configured
instance. The [route register](../knowledge/architecture/route-dispositions.md#register)
lists the guarantees retired with the former adapters.

## Select the endpoint

Pass the full API base, including its path, to `EndpointDescriptor::new`.
Choose a descriptor explicitly.

| Descriptor | API base | Credential audience | Model listing |
| --- | --- | --- | --- |
| Ollama | `http://127.0.0.1:11434/v1` or the selected loopback IP and port | `ollama.loopback`, unauthenticated | `GET models` |
| llama.cpp | `http://127.0.0.1:8080/v1` or the selected loopback IP and port | `llama-cpp.loopback`, unauthenticated | `GET models` |
| Kimi Platform | `https://api.moonshot.ai/v1` | `api.moonshot.ai`, Platform bearer API key | `GET models` |
| Alibaba Model Studio | `https://{WorkspaceId}.ap-southeast-1.maas.aliyuncs.com/compatible-mode/v1` | The exact workspace hostname, workspace bearer API key | Caller supplies the model |

The custom descriptor takes an exact approved base, audience, authentication
mode, and listing posture. Bearer credentials require HTTPS. The attached
local presets use a literal loopback address. Scoped host authorization must
resolve the configured target to exactly the selected base. The driver sends
requests to the verified grant URL and requires any bearer lease to match the
grant's audience.

The request uses one `user` message, `stream: true`, and an explicit output
token maximum. Kimi uses `max_completion_tokens`. The other descriptors use
`max_tokens`. Kimi and Alibaba reasoning metadata stays private. The route
reports ordered text deltas and optional input and output token counts.
Model lists report IDs observed on the selected endpoint. Select a model
explicitly even when the list contains only one ID.

## Prepare and run

1. Build a `PreparationInput` with the instance identity, revision, opaque
   target, access profile, and matching readiness evidence. The host owns
   authority for the target and any bearer key.
2. Call `prepare` on the selected execution host. Use `prepare_catalogue` and
   `list_models` when the descriptor offers a listing.
3. Bind a `ModelRoute` to the prepared instance with its exact model ID.
   Prepare a `StructuredRunRequest` with `OperationPolicy::offline()`, a
   positive output limit, and an optional absolute deadline.
4. Call `prepare_run` and `start_run`. Consume the events as they arrive and
   await the terminal outcome. A successful turn requires a finish reason
   and the SSE completion marker. The stream must report the selected model, and every supplied model must agree.
5. Call `RunHandle::close` to join the operation task. Cancellation closes
   the local stream and awaits credential release. Provider-side settlement
   remains unconfirmed.

Endpoint authorization and credential acquisition share a ten-second limit
that a caller deadline can shorten. A run can cancel during either stage.
After dispatch, the transport bounds connect time and transfer time. The
caller owns any conversation context included in the text and the server's
lifecycle.
See the [prepared example](../../crates/swallowtail-adapter-openai-compatible/examples/prepared_chat.rs).

## Qualify an exact endpoint release

Run `effigy validate:chat-qualification` to exercise the scenario against
fakes for all four presets ([Research 503](../research/503-compatible-chat-facade-evidence.md)).
The hosted cases check the preset authority and exercise its wire behavior with
test-only loopback descriptors. Each loopback request uses a grant for that
listener and a fixture bearer lease for the grant's audience. The live scenario needs
the exact official artifact or the dated hosted facade and the exact
approved endpoint before it can qualify a live release under
[Contract 029](../knowledge/contracts/029-interface-version-qualification-and-compatibility.md#currentness-by-tier--2026-12-07).
Live execution requires operator authority.

Record the endpoint identity, artifact or facade revision, and selected model
in the qualification evidence. Verify that a wrong audience or target
fails before dispatch. On the approved target, observe the listing where
supported, select the exact model, and complete a streamed turn with an
observed matching model. Start a separate turn and cancel after the first
delta. Verify local transport exit, task join, and credential release within
the scenario's deadline. Keep each endpoint's result with its exact release
and assign any failure an adaptation owner.
