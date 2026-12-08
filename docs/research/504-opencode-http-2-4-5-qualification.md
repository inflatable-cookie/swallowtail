# 504 OpenCode 2.4.5 HTTP shipped qualification

The `opencode.http` driver uses one exact `opencode.server` segment,
`2.4.5`, with behavior revision `opencode.http-sse.v2`. This is the
private wire milestone that replaces the 1.x HTTP segment.

npm [`@opencode/cli` latest](https://registry.npmjs.org/@opencode%2fcli/latest)
and the [official release](https://github.com/anomalyco/opencode/releases/tag/v2.4.5)
agree on 2.4.5 as of 2026-12-08. The Darwin arm64 release ZIP matches
SHA-256 `97077ee772f5ec5f6a5ab9c8365b1022c3fe83368f4aec83d38eb544dfb3400e`.
The extracted executable matches the npm payload and the executable digest
in [Research 501](501-opencode-http-2-4-5-feasibility.md).
The qualification selector also verifies the shipped OpenAPI digest.

## Selected behavior

The selector starts that executable in a fresh home with a synthetic Basic
password. A host-side loopback gateway supplies the password after the
driver authorizes an endpoint and acquires a delegated credential lease.
The macOS sandbox allows ingress on the selected server socket and egress
only to a synthetic OpenAI-compatible model on loopback. The fixture uses no
external model account, credential, or paid call.

| Research 501 guarantee | Outcome |
| --- | --- |
| Attached server and local close | Qualified. Preparation uses the host-approved gateway. Closing the handle preserves the server and retained session. |
| Exact preparation and endpoint | Qualified. Unauthenticated identity is rejected. The driver checks `/api/info` and reuses the approved endpoint. The fixture checks the executable and schema digests. |
| Model catalogue and reasoning | Enabled chat and default catalogue qualified. A cold location returned an empty inventory before activation. The client waits for the first plugin inventory before reading models. Switching the retained session to the configured `deep` variant emitted `reasoning_effort: high` on the selected loopback model transport. The server normalizes an omitted variant to `default`. Native variants can set headers, body, or other settings, so they supply no universal portable reasoning mode. |
| Provider-session catalogue | Qualified. Exact directory and body cursor traversal use the prepared scope and resolved endpoint. |
| Import and resume | Qualified. Read-only import retains the existing identity and rules. Resume checks the ordered rules returned by session lookup and skips replay. The shipped fixture rejects a callback-enabled import under a callback-free profile and resumes sessions with matching rules. |
| Paged history and load | Qualified. Descending body-cursor traversal supplies newest-first history and bounded chronological load. Load rejects incompatible rules before returning an interactive handle. |
| Interactive turn and cancellation | Qualified. The prompt supplies an exact inbox ID, SSE observes delivery and settlement, and interruption leaves the session available for the next turn. |
| Usage | Qualified on interactive steps. The three callback-turn steps yield 39 input and 15 output tokens. The adapter sums disjoint step usage without importing the native cumulative session total. |
| PNG and callbacks | Qualified. One bounded PNG reaches the model. An edit waits for one-shot permission and the two-field form preserves question and answer order. |
| Interrupt reconciliation | Qualified for a stable session snapshot with the exact delivered inbox ID. A session can be active while attribution is unknown when the latest delivered turn is missing, different, or already idle. |
| Callback-free detachment | Qualified on a resumed session with matching callback-free rules. The local subscription closes while the provider continues. Read-only reconciliation observes active work and then the exact settled turn. |
| Deletion and private cleanup | Qualified inactive deletion reports provider-defined descendant scope. The native fixture confirms caller-assigned same-ID creation, HTTP 204 deletion of the private session and child, and server preservation. Auto-cleanup belongs to a future operation-private profile if its structured-run input becomes available. |
| Structured run | Provider limitation. Research 501 freezes the missing inline JSON Schema input and retry control. |
| Managed recovery and stream reattachment | Provider limitation. The shipped session mechanisms provide partial recovery observations and volatile SSE. The selected route has no recovery admission or reattachment claim. |

[Reproduction and fixture notes](../../crates/swallowtail-adapter-opencode/tests/fixtures/opencode-http-2.4.5/README.md).
