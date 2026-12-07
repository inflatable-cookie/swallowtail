# Claude Agent SDK 0.3.337 identity fixture

`identity.json` binds every official npm wrapper above 0.3.322 through
0.3.337 to its shipped native manifest and to the Darwin arm64 and Linux x64
native archives. `dist-inventory.json` records every wrapper file and each
adjacent path delta. The digest for 0.3.322 and overlapping wrapper trees from
the ACP dependency ledger reproduce the retained identities.

[Research 503](../../../../../docs/research/503-claude-agent-sdk-0-3-337-identity.md)
explains the selected entry and route proof. Wrapper and native identities
establish the inputs for disposable-runner proof.
