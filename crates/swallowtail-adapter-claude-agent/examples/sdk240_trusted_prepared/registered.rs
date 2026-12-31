//! Owned Contract 063 read and one-shot edit for the trusted-project experiment.
use serde_json::{Value, json};
use std::{
    fs::{self, OpenOptions},
    future::ready,
    io::Write as _,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};
use swallowtail_adapter_claude_agent::sdk::ClaudeAgentSdkSessionPreparation;
use swallowtail_core::{ExecutionHostId, ResourceAccess, SafeDiagnostic};
use swallowtail_host_local::LocalHostServices;
use swallowtail_runtime::{
    BoxFuture, EnvironmentRef, ExecutableRef, REGISTERED_TOOL_PROXY_WIRE_TAG,
    RegisteredToolAttachment, RegisteredToolBounds, RegisteredToolCall, RegisteredToolDeclaration,
    RegisteredToolDispatchContext, RegisteredToolDispatcher, RegisteredToolEffectPosture,
    RegisteredToolExecutionKind, RegisteredToolId, RegisteredToolLimits, RegisteredToolLocalName,
    RegisteredToolNamespace, RegisteredToolOutcome, RegisteredToolPayload,
    RegisteredToolPreparation, RegisteredToolProxyRecipe, RegisteredToolResult,
    RegisteredToolRetryPosture, RegisteredToolSchemaDigest, RegisteredToolSelection,
    RegisteredToolSnapshot, RegisteredToolTransport, RegisteredToolTransportSupport,
    RuntimeFailure,
};
use swallowtail_testkit::{
    ScriptedAdmissionPort, fixture_admission, fixture_media_type, fixture_protocol_version,
    fixture_schema, fixture_snapshot_input,
};

const READ: &str = "read";
const EDIT: &str = "edit";
const REFERENCE: &str = "system/fixture.json";
pub(super) const APPROVED: &str = "registered: approved\n";

pub(super) fn route_tool(name: &str) -> String {
    format!("mcp__swallowtail-registered-tools__fixture_{name}")
}

fn fixture_tool_id(name: &str) -> RegisteredToolId {
    RegisteredToolId::new(
        RegisteredToolNamespace::new("fixture").expect("namespace"),
        RegisteredToolLocalName::new(name).expect("tool name"),
    )
}

pub(super) fn executable() -> ExecutableRef {
    ExecutableRef::new("sdk240.trusted.registered.courier").expect("courier")
}

pub(super) fn environment() -> EnvironmentRef {
    EnvironmentRef::new("sdk240.trusted.registered.environment").expect("courier environment")
}

pub(super) fn bind(
    preparation: ClaudeAgentSdkSessionPreparation,
    host: &ExecutionHostId,
    local: LocalHostServices,
) -> ClaudeAgentSdkSessionPreparation {
    let mut input = fixture_snapshot_input(host);
    input.declarations = [(READ, RegisteredToolEffectPosture::ReadOnly), (EDIT, RegisteredToolEffectPosture::Mutating)]
        .into_iter()
        .map(|(name, effect)| {
            let schema = |digest, body| fixture_schema("1", digest, body);
            let fields = if name == READ {
                r#"{"type":"object","properties":{"path":{"type":"string"}},"required":["path"],"additionalProperties":false}"#
            } else {
                r#"{"type":"object","properties":{"content":{"type":"string"}},"required":["content"],"additionalProperties":false}"#
            };
            RegisteredToolDeclaration::new(
                fixture_tool_id(name), RegisteredToolExecutionKind::Mcp,
                schema("sha256:input", fields), schema("sha256:output", r#"{"type":"object"}"#),
                effect, RegisteredToolRetryPosture::NeverRetry,
                RegisteredToolBounds::ceiling(),
            ).expect("owned tool declaration")
        }).collect();
    let transport = RegisteredToolTransport::PrivateLoopbackHttp;
    input.transports = vec![
        RegisteredToolTransportSupport::new(transport, [fixture_protocol_version()])
            .expect("loopback transport"),
    ];
    input.executable_recipes = vec![executable()];
    input.environment_recipes = vec![environment()];
    let snapshot = Arc::new(RegisteredToolSnapshot::new(input).expect("snapshot"));
    let selection = RegisteredToolSelection::new(
        Arc::clone(&snapshot),
        [fixture_tool_id(READ), fixture_tool_id(EDIT)],
        transport,
        fixture_protocol_version(),
    )
    .expect("selection")
    .with_attachment(RegisteredToolAttachment::MediatedStdioProxy)
    .with_proxy_recipe(
        RegisteredToolProxyRecipe::new(executable(), environment(), REGISTERED_TOOL_PROXY_WIRE_TAG)
            .expect("courier recipe"),
    );
    let registered = RegisteredToolPreparation::new(
        snapshot,
        selection,
        fixture_admission(Arc::new(ScriptedAdmissionPort::current())),
        RegisteredToolLimits::ceiling(),
    );
    preparation
        .with_registered_only(registered, local, ResourceAccess::ReadWrite)
        .expect("registered-only binding")
}

pub(super) struct Dispatcher {
    pub(super) workspace: PathBuf,
    pub(super) edit_approval: AtomicBool,
    pub(super) dispatches: AtomicUsize,
}

impl Dispatcher {
    fn execute(&self, name: &str, input: &Value) -> Option<Value> {
        match name {
            READ if *input == json!({"path": REFERENCE}) => {
                let bytes = fs::read_to_string(self.workspace.join(REFERENCE)).ok()?;
                Some(json!({"reference": bytes}))
            }
            EDIT if *input == json!({"content": APPROVED})
                && self.edit_approval.swap(false, Ordering::SeqCst) =>
            {
                let mut file = OpenOptions::new()
                    .append(true)
                    .create(true)
                    .open(self.workspace.join("draft.txt"))
                    .ok()?;
                file.write_all(APPROVED.as_bytes()).ok()?;
                Some(json!({"edited": true}))
            }
            _ => None,
        }
    }
}

impl RegisteredToolDispatcher for Dispatcher {
    fn dispatch(
        &self,
        call: RegisteredToolCall,
        _context: RegisteredToolDispatchContext,
    ) -> BoxFuture<'_, Result<RegisteredToolOutcome, RuntimeFailure>> {
        self.dispatches.fetch_add(1, Ordering::SeqCst);
        let failure = || {
            RuntimeFailure::new(SafeDiagnostic::new(
                "fixture.registered_edit.refused",
                "Unapproved or unexpected fixture dispatch",
            ))
        };
        let output = (|| {
            let input = serde_json::from_slice(call.arguments().expose_for_execution())
                .map_err(|_| failure())?;
            let body = self
                .execute(call.tool().local_name().as_str(), &input)
                .ok_or_else(failure)?;
            let payload = RegisteredToolPayload::new(
                fixture_media_type(),
                serde_json::to_vec(&body).expect("result JSON"),
                call.binding().effective_bounds().max_result_bytes(),
            )
            .map_err(|_| failure())?;
            Ok(RegisteredToolOutcome::completed(
                &call,
                RegisteredToolResult::new(
                    payload,
                    RegisteredToolSchemaDigest::new("sha256:output").expect("digest"),
                ),
            ))
        })();
        Box::pin(ready(output))
    }
}
