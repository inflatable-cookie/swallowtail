# Oh My Pi (`omp acp`) 18.3.4 Frozen Fixture

Observed 2026-12-08 against the exact `omp` 18.3.4 executable
(SHA-256 `10a79c56fc459245eac41d5b4318cd7fce88a1dea294d00593859346ada7aa8a`) in an
isolated empty home with zero credentials and zero provider turns.

- `omp --version` reports `omp/18.3.4`.
- `omp acp` answers ACP v1 `initialize` with `agentInfo: {"name": "oh-my-pi", "title": "omp", "version": "18.3.4"}`,
  `authMethods: [{"id": "agent", ...}]`, `mcpCapabilities: {"http": true, "sse": true}`,
  `loadSession: true`, and `sessionCapabilities: {list, fork, resume, close}`.
- `session-new.json` records the observed `session/new` response (UUIDv7 session id,
  `configOptions` for `mode` (`default`/`plan`) and `thinking` (`off`/`auto`,
  `category: "thought_level"`), and `modes` (`default`/`plan`)), plus the observed
  `session/list` response shape.
- `session-prompt.json` and `session-cancel.json` record exact wire frames observed against
  a local `127.0.0.1` loopback fake OpenAI-compatible SSE server (zero live provider turns):
  `available_commands_update`, `session_info_update` (`updatedAt`), chunked `agent_message_chunk`
  with UUID `messageId`, `usage_update`, `end_turn` settlement with `usage`, and cancellation
  with partial `agent_message_chunk` and `stopReason: "cancelled"`.
- `protocol.json` records the observed surface (`session/set_mode`, `session/set_config_option`,
  `session/list`, `session/fork`, `session/resume`, `session/load`, `session/close`, and
  `-32603` on unsupported `session/delete`).
- Generic ACP exposes one bounded interactive session and HTTP MCP emission
  (`is_honoured() == false`); unexposed capabilities are recorded as
  `producer_gap` in the feature matrix.
