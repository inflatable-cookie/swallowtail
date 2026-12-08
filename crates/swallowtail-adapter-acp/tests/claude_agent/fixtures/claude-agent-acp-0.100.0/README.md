# Claude Agent ACP 0.100.0 Frozen Generic-ACP Fixture

Derived from the frozen `@agentclientprotocol/claude-agent-acp@0.100.0` artifact
(`crates/swallowtail-adapter-claude-agent/tests/fixtures/claude-agent-acp-0.100.0/identity.json`
and `protocol.json`, Research 471).

- Preserved unguarded release window: `0.53.0..=0.100.0` (excluding `0.58.0`),
  bare semver `--version`, `agentInfo.name = "@agentclientprotocol/claude-agent-acp"`.
- `initialize.json`, `session-new.json`, `session-prompt.json`, and `session-cancel.json`
  are derived from the frozen `0.100.0` dist artifact (`protocol.json`,
  `live_acp_initialize: false`) and the frozen `claude-agent-acp-v0.53.0-v0.61.0/activity.jsonl`
  corpus: `configOptions` for `model`, `effort` (`thought_level`), and `mode`
  (`default`/`acceptEdits`/`plan`), permission options `allow_once`/`allow_always`/`reject_once`,
  `agent_thought_chunk` + `agent_message_chunk` + `usage_update` + `end_turn` settlement,
  and `cancelled` settlement on `session/cancel`.
- Guarded releases `0.101.0..=0.113.0` (Research 493 binding rulings: fail-closed
  silent MCP drop refusal, `RemoteControlAtStartup` veto, `plugin-command.js`
  `execFile` denial) and `0.114.0+` fail closed under `QualifiedOnly` because the
  checked-process guard was retired with the specialised route.
- Generic ACP claims only one bounded interactive session over ACP v1 stdio and
  HTTP MCP emission (`is_honoured() == false`).
