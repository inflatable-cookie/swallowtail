# 506 OpenCode 2.4.5 HTTP retry queue

Observed 2026-12-08 for `opencode.http` on `opencode.server`.

The exact Darwin arm64 server has separate schedules for HTTP failures and
some network errors. The observed eleven attempts on HTTP 500 do not establish
an eleven-attempt limit for the route. The retry event provides an attempt and
a next-retry timestamp. It supplies neither the agreed maximum nor the exact
duration chosen by the scheduler.

## Artifact and method

The executable and served OpenAPI document matched the SHA-256 digests in the
[frozen identity](../../crates/swallowtail-adapter-opencode/tests/fixtures/opencode-http-2.4.5/identity.json).
Each server used the confinement from the [shipped proof](504-opencode-http-2-4-5-qualification.md):
a fresh home and workspace, fixture authentication, and network egress
permitted only to the loopback model. A client subscribed to `/api/event`
before sending one correlated prompt. The fake model kept a separate request
count and compared the primary request bodies within each case.

## What 500 proves

| Fake response | Primary requests | Title requests | Final outcome |
| --- | ---: | ---: | --- |
| One HTTP 500, then a successful stream | 2 | 1 | `succeeded` |
| Always HTTP 500, title agent disabled | 11 | 0 | `failed` |

The primary requests had identical decoded bodies within each case. The
always-failing case reached its last request after 85.156 seconds, with the
same assistant message across attempt records. Its last scheduling record
was followed by the eleventh step start, then step and execution failure.

This is the full first retry envelope of the fail-then-succeed case, with
the generated IDs and location replaced by fixture labels. The error text and
body are synthetic. Production observations must discard both fields and
keep the identifiers private.

```json
{
  "id": "evt_fixture_retry",
  "created": 1796724256583,
  "type": "session.retry.scheduled",
  "location": {"directory": "/fixture/workspace"},
  "data": {
    "sessionID": "ses_retry_fixture",
    "assistantMessageID": "msg_fixture_assistant",
    "attempt": 2,
    "at": 1796724258924,
    "error": {
      "type": "provider.internal",
      "message": "synthetic private retry marker",
      "status": 500,
      "response": {"body": "{\"error\":{\"message\":\"synthetic private retry marker\"}}"}
    }
  },
  "durable": {"aggregateID": "ses_retry_fixture", "seq": 8, "version": 1}
}
```

The event follows the delivered inbox record and the assistant step start on
the same aggregate. It carries the assistant ID, not the inbox ID. The
durable sequence orders the records within that aggregate. The HTTP 500
exhaustion trace records every retry with the same payload shape.

| Next attempt | Durable sequence | `at - created` (ms) |
| ---: | ---: | ---: |
| 2 | 6 | 1915 |
| 3 | 8 | 3880 |
| 4 | 10 | 7220 |
| 5 | 12 | 11946 |
| 6 | 14 | 11716 |
| 7 | 16 | 10523 |
| 8 | 18 | 8681 |
| 9 | 20 | 8090 |
| 10 | 22 | 11368 |
| 11 | 24 | 9298 |

The bundled event writer at offset 159115617 reads its clock separately from
the scheduler at offset 161757276.
The scheduler computes `at` from its own clock sample and selected delay,
publishes the event, then sleeps for the time remaining. Subtracting
`created` from `at` measures the remaining interval at event creation. It
cannot recover the exact selected delay.

## Bounds and configuration

The bundled server code at byte offsets 160215500–160216650 creates two
schedule drivers and a shared attempt ordinal before the model step. The
ordinary schedule has ten recurrences. Retryable transport errors tagged
`ENOTFOUND`, `EAI_AGAIN`, `ENETUNREACH`, `EHOSTUNREACH` or `ENETDOWN`
use the other schedule, which stops scheduling when its elapsed time exceeds
one hour and caps individual delays at 30 seconds. The time and count
combinators are in the same executable at offsets 148319700 and
148412800–148416500. The
persistent-queue `maxAttempts ?? 10` and the session restart default belong
to other code paths.

With the same network confinement and a reserved `.invalid` model hostname,
the server reported `provider.transport` and an `ENOTFOUND` diagnostic.
It scheduled attempts 2 through **12** for one assistant message. The
attempt 12 record had durable sequence 26 and arrived 198.788 seconds after
the first retry record, with 26.421 seconds until its advertised retry time.
The session had yet to settle. This case sent no requests to the fake model.
The retry count comes from the native records. Their error object contains
only the class and private message in this case.

A fresh fixture interrupted the same session during its first transport
retry wait. The server acknowledged the interrupt and emitted
`session.execution.interrupted` with reason `user`. No further retry record
arrived before the stream and fixture were closed.

The native retry decision invokes the selected provider's `session.retry`
hook after choosing a schedule result. A hook can change continuation or
delay before the server publishes its decision. The harness gives each model
step its own retry state. One step's observations cannot authorize native
compaction, signature or full-request recovery, or title calls.

The shipped HTTP schema supplies no step retry ceiling in configuration,
the session prompt or the retry event. `GET /api/config` returns
configuration sources from low to high precedence. The bundled config
loader orders managed policy documents, integration and well-known
documents, global configuration, the explicit `OPENCODE_CONFIG` file,
direct project documents and project directories, the project overlay,
`OPENCODE_CONFIG_CONTENT`, then the other system and managed-preference
documents. The explicit-file and inline switches therefore do not pin the
final server state by themselves. The configured instance's version response
does not attest its effective configuration or which retry hooks can run.

## Title call

The auxiliary request's user message wrapped the first prompt and asked for
a title. The bundled `SessionTitle` code chooses a title model and can fall
back to the primary model if that call fails. The native title path has its
own effects and supplies no `session.retry.scheduled` evidence for them.

Setting `agents.title.disabled` to `true` before activation removed `title`
from `GET /api/agent` and eliminated the title model call on the exhaustion
fixture. In a separate fixture, a later project `opencode.json` re-enabled
the agent over an explicit file that disabled it. An ambient configuration
promise or a read of `/api/agent` supplies no custody over the state at send.

## Qualification gate

[Contract 042](../knowledge/contracts/042-harness-managed-recovery-and-active-turn-reattachment.md#opencode-http)
requires an agreed attempt bound before effects. The stock route currently
has no way to verify one for all selected errors or configurations. A native
producer can close the gate by enforcing one selected step bound before
resends and exposing the effective bound and exact safe timing on a
correlated wire surface. A host-enforced alternative needs its own approval
for pre-send custody, the alternate bound and available timing evidence.

## Host-gateway ruling and feasibility

Tom chose the host-enforced alternative on 2026-12-08. The owned prompting
entry must bind `ManagedAllowed`, prove launch and configuration custody,
and enforce a caller-visible ceiling at its only provider egress point.
The default is three total provider requests per prompt. The gateway
supplies the attempt count and the native event supplies the next-retry
timestamp. The attached entry stays read-only. The release hold continues
until the owned entry qualifies.

The exact artifact ignored a conflicting project config when started with
`OPENCODE_CONFIG_PROJECT_DISABLE=1` and an owned inline configuration. Its
configuration inventory showed only the owned document. The registered
agent inventory omitted the disabled title agent. Against the loopback
provider, the gateway received four requests, forwarded the first three, and
rejected the fourth with HTTP 400. The server then reported failure. This
establishes feasibility for the confined fixture.

## Owned route proof

The shipped selector checks the exact executable and OpenAPI digests. It
exercises the Rust prepared entry with a conflicting project document and
the owned launch in a fresh directory. The production IPv4 loopback rule
admits a socket at the gateway port and refuses a second loopback listener.
A separate exact-binary redirect probe also reached only the configured
gateway port.

The selector also seeds a completed turn through the native API of an
isolated attached server. The adapter browses and imports it, pages its
history, reconciles the exact completed turn and deletes the inactive
session with separate management authority. Attached open, load and resume
refuse, and the attached proxy observes no POSTs from the adapter.

The Rust gateway counts each authorized dispatch before forwarding. It uses
a fresh HTTP/1.1 connection per dispatch with redirects and automatic
expectation resends disabled. A transport failure can consume a slot even
when no model response arrives. The adapter compares each native scheduling
record with the active inbox, assistant step, durable sequence and HTTP
failure previously recorded by the gateway. The provider error text,
response body and identifiers stay private.

| Owned case | Upstream requests | Result |
| --- | ---: | --- |
| HTTP 500 once, then success | 2 | Retry after request 1, then complete |
| HTTP 500 throughout | 3 | Three native schedules observed. The fourth dispatch was refused before upstream. |
| Interrupt during the first retry wait | 1 | Cancelled |
| Deadline during the first retry wait | 1 | Timed out |
| PNG, permission and form callbacks | 3 | Completed with exact disjoint step usage |

The attached entry refused prompting. The owned fixture confirmed turn
settlement and closed the gateway and child before removing the launch
directory. The proof used synthetic credentials and a loopback model.
