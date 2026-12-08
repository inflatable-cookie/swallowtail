# 508 OpenCode 2.4.6 HTTP qualification

Contract 029 checkpoint on 2026-12-08 for the tier-1 `opencode.http` route.
The 2.4.6 patch is a compatible extension of the v2 HTTP/SSE behavior.
Qualification covers the attached roles and the Darwin arm64 owned entry.
The host gateway stays the authority for the request budget. Native retry
records supply the next-retry timestamp.

| Surface | Local observation | Official stable | Boundary at observation | Result |
| --- | --- | --- | --- | --- |
| `opencode.server` | OpenCode 2.4.5, matching the frozen Darwin arm64 executable | 2.4.6 on GitHub and npm | Exact 2.4.5, qualified only | Material candidate with one published hop |

## Frozen artifact

The [GitHub release](https://github.com/anomalyco/opencode/releases/tag/v2.4.6)
published at 06:21:40 UTC. Its Darwin arm64 ZIP matches the release digest.
The ZIP and [npm native payload](https://registry.npmjs.org/@opencode%2fcli-darwin-arm64/2.4.6)
contain the same 236,864,512-byte executable. SHA-256 is
`d70e06a81dd8649f8b7fec89a3064d1f4690b05f356b10df7f0beec3ce6a250f`.
The executable passes strict code-signature verification and identifies
Anomaly Innovations, Inc., team `5NZ4Q7NXJ4`.

The [fixture ledger](../../crates/swallowtail-adapter-opencode/tests/fixtures/opencode-http-2.4.6/README.md)
retains the full inventories for the same four npm packages and release ZIP
as [Research 501](501-opencode-http-2-4-5-feasibility.md). The npm tarballs
match registry integrity and attestation subject digests. The npm statements
name build checkout `9e5fe5ae905e6fe392283fe0f3193be86cc57ce0`, distinct
from release tag commit `9f37636147b5426080bb14cac524cca7ca71f116`.
This check covers the statement digests. The archive bytes and the server's
own OpenAPI response are the authority for shipped behavior.

The launcher script is byte-identical. Its package metadata selects the new
architecture package. That package changes the executable and its metadata.
The client and SDK distributions change their declarations and runtime files.
Swallowtail calls the executable and its HTTP server directly. Neither the
npm launcher nor either JavaScript library participates in the selected paths.

## Selected wire and behavior

Authenticated `GET /api/info` reports 2.4.6 from the isolated executable.
`GET /openapi.json` returned 557,128 bytes. The operation definitions and
transitive schema delta distinguish changes to mapped behavior from changes
to model and configuration metadata.

| Shipped delta | Effect on the route |
| --- | --- |
| OpenAPI operations in the selected set | Unchanged, including config, activation, catalogue, session, replay, callback, retry and interruption surfaces. |
| `Model.Info` drops `experimental.speed` and its `Model.Speed` schema | The catalogue maps enabled models, default model and native variants. Speed metadata was never consumed. |
| `Config.InfoEncoded` changes experimental options and adds a pairing policy action | The owned entry supplies its own config and verifies source custody and title suppression. It sets none of the changed options. Host provisioning still confines egress to the gateway. |
| Pairing, login connector, artifacts, and experimental context APIs | Outside the selected HTTP paths. The owned launch uses local Basic authentication and never pairs or connects an upstream account. |
| Bundled media, provider and session execution changes | The named route uses Chat Completions through the gateway. PNG and callbacks, step usage, retries and settlement are exercised on the shipped binary. Additional media and provider-native recovery carry no route claim. |

The retry scheduler in the 2.4.6 executable around byte 158493947 still
separates regular HTTP recurrence and the time-limited transport schedule,
with the same transport codes, recurrence count, one-hour window and
30-second transport delay cap as [Research 506](506-opencode-http-2-4-5-retry-queue.md).
The publisher around byte 159764532 still computes `at` from the scheduler
clock plus the chosen delay, publishes it with the assistant step and attempt,
then sleeps for the remaining interval. The adapter consumes the exact
timestamp and the ordered record. It derives the request count and the
maximum from the gateway.

## Structured-run provider limitation

| Route | Feature | Kind | Shipped finding |
| --- | --- | --- | --- |
| `opencode.http` | `structured_run` | `provider_limitation` | Inline JSON Schema input and schema retry control are absent from the selected generation operations. |
| `opencode.http` | `structured_output` | `provider_limitation` | Prompt and generation accept text and return no schema-validated output record. |
| `opencode.http` | `reasoning_selection` | `provider_limitation` | Variants remain arbitrary native settings, headers and body. The model catalogue supplies no portable reasoning mode. |

On both exact binaries, the native session prompt and generate handlers
returned HTTP 200 when sent undeclared `format` and `retryCount` keys.
They processed an ordinary text request to the loopback model and forwarded
no `response_format`. The fake HTTP 400 in Research 501 modeled the declared
schema boundary. Both shipped schemas still omit these fields and the
experimental decision schema retains its closed vocabulary.

## Shipped proof

`effigy validate:opencode-http-v2-shipped` checks the executable and OpenAPI
digests, then runs the prepared routes against a loopback model using synthetic
credentials. The owned entry binds the selected version and verifies the
effective configuration after plugin activation. A conflicting project config
tries to enable title generation. The owned agent inventory omits the title
agent and the model sees only the expected prompt requests. A socket at the
gateway port is reachable under the production profile. A second loopback
listener is refused.

| Owned case on 2.4.6 | Requests forwarded | Outcome |
| --- | ---: | --- |
| HTTP 500, then success | 2 | Completed after one correlated retry record |
| Repeated HTTP 500 | 3 | Fourth dispatch refused before forwarding. Three correlated retry records preceded exhaustion. |
| Cancel during retry wait | 1 | Cancelled |
| Deadline during retry wait | 1 | Timed out after the first correlated retry record |
| PNG, permission and form callbacks | 3 | Completed with exact disjoint step usage |

The owned session closed cleanly and its launch directory was removed after
the gateway and server joined. The attached entry verified version and
delegated access, read the model catalogue and its default, found and imported
a retained session, paged its history, reconciled the exact completed turn and
deleted the inactive session with separate authority. The adapter sent no
attached POSTs, and the external server remained available. Native variant
forwarding and deletion of a private session and its child also passed.

Both exact points retain the existing behavior revisions and
`QualifiedOnly` posture. The previous 1.x line, prerelease and build-metadata
variants, and the synthetic later point 2.4.7 remain outside the claim.
