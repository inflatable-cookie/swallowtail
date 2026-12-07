# 503 Compatible Chat Facade Evidence

Status: complete
Observed: 2026-12-07

The shared qualification scenario runs the prepared route and the production
HTTP and SSE path against independent loopback facades.

| Corpus | Model listing | Stream evidence |
| --- | --- | --- |
| Ollama-style | List entry with the exact tagged model ID | Inline assistant role, separate whitespace delta, fingerprint, terminal usage details and `[DONE]` |
| llama.cpp-style | Build-9910 model envelope with private metadata | Text deltas, explicit length finish, separate usage and `[DONE]` |

Both runs verify the selected model on the wire, the returned model, ordered
text, local cancellation after a delta, connection teardown, and joined task
cleanup. Companion cases cover model substitution, disconnect, deadline,
grant drift, and rejected hosted credential audiences with awaited release.

The Ollama mock shape comes from the [compatibility guide](https://docs.ollama.com/api/openai-compatibility)
and [wire structs](https://github.com/ollama/ollama/blob/main/openai/openai.go).
The llama.cpp fixture comes from the retired adapter's build-9910 corpus.
The hosted presets follow [Contract 024's original Kimi evidence](../knowledge/contracts/024-compatible-chat-codec-and-provider-semantics.md#historical-kimi-platform-subset)
and the [Model Studio dedicated workspace API](https://docs.modelstudio.console.alibabacloud.com/en/model-studio/compatibility-of-openai-with-dashscope).

The [qualification test](../../crates/swallowtail-adapter-openai-compatible/tests/qualification.rs)
owns the executable scenario. The [shared codec fixtures](../../crates/swallowtail-protocol-openai-chat/tests/cross_corpus.rs)
retain structural decode evidence. The fake runs confer no official endpoint
release qualification. The retired adapters' earlier qualification records
remain historical.
