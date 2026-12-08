# OpenCode 2.4.5 Native ACP Frozen Fixture

Observed 2026-12-08 against the exact frozen Darwin arm64 `opencode` 2.4.5
executable (SHA-256 `946d56e33f6887931a8b4a77169084ac9efe8da5865d3f4f5b71cfb9f38d726d`,
matching Research 501) in an isolated empty home with zero credentials and zero
provider turns.

- `opencode --version` reports `opencode v2.4.5`.
- `opencode acp` answers ACP v1 `initialize` with `agentInfo: {"name": "OpenCode", "version": "2.4.5"}`,
  `authMethods: [{"id": "opencode-login", ...}]`, `mcpCapabilities: {"http": true, "sse": false}`,
  `loadSession: true`, and `sessionCapabilities: {additionalDirectories, close, delete, fork, list, resume}`.
- `session-new.json` records the observed `session/new` response (`ses_...` session id,
  `configOptions` for `model` and `mode` (`build`/`plan`), no top-level `modes` field, and
  post-open `available_commands_update` notification).
- `session-prompt.json` and `session-cancel.json` record exact wire frames observed against
  a local `127.0.0.1` loopback fake OpenAI-compatible SSE server (zero live provider turns):
  `session_info_update`, `agent_message_chunk` with `messageId`, `usage_update` with `cost`,
  `end_turn` settlement with `usage`/`_meta`, and cancellation with partial `agent_message_chunk`,
  `opencode/retry` metadata on `session_info_update`, and `stopReason: "cancelled"`.
- `protocol.json` records the observed v2 surface (`session/set_mode`, `session/set_config_option`,
  `session/list`, `session/fork`, `session/resume`, `session/load`, `session/close`, `session/delete`)
  and Research 500 native recovery constraints (`opencode/retry` metadata, `QualifiedOnly`).
- Generic ACP exposes one bounded interactive session and HTTP MCP emission
  (`is_honoured() == false`); unexposed v2 session lifecycle and selection
  capabilities are recorded as `producer_gap` in the feature matrix.
- Research 500 & Contract 042 native recovery constraints: loopback HTTP 500 probing
  against exact `2.4.5` proves `opencode acp` dispatches 2 HTTP requests internally
  before emitting `_meta["opencode/retry"]`, with no CLI flag or `OPENCODE_*` env var
  to suppress retries before launch. Under Contract 042, `OPENCODE` therefore fails
  closed on `2.4.5` (and rejects any `opencode/retry` observation with
  `swallowtail.opencode.acp.recovery_prohibited`); `lane:reframe-0-8` is the adaptation
  owner for qualifying bounded recovery or upstream suppression.
