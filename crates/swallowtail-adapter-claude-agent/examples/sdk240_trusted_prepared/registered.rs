//! Owned Contract 063 read and one-shot edit for the trusted-project experiment.
use serde_json::{Value, json};
use std::{
    fs::{self, File, OpenOptions},
    future::ready,
    io::{Read as _, Write as _},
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
    RegisteredToolRetryPosture, RegisteredToolSchemaDigest, RegisteredToolSchemaMediaType,
    RegisteredToolSelection, RegisteredToolSnapshot, RegisteredToolTransport,
    RegisteredToolTransportSupport, RequiredReferenceDescriptor, RequiredReferenceId,
    ResolvedSkillBundle, RuntimeFailure, SelectedContentDescriptor, SelectedContentDigest,
    SelectedContentRef, SelectedContentResolution, SelectedSkillBundle, SelectedSkillBundleBounds,
    SelectedSkillHostResources, SelectedSkillId, SelectedSkillIdentity, SelectedSkillProvenance,
    SelectedSkillRevision,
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

pub(super) fn selected_bundle(body: &[u8], reference: &[u8]) -> ResolvedSkillBundle {
    let media = || RegisteredToolSchemaMediaType::new("text/plain").expect("owned media");
    let descriptor = |name, bytes| {
        SelectedContentDescriptor::new(
            SelectedContentRef::new(name).expect("owned content ref"),
            media(),
            bytes,
        )
        .expect("owned descriptor")
    };
    let text = |bytes: &[u8]| {
        SelectedContentResolution::Resolved(
            RegisteredToolPayload::new(media(), bytes.to_vec(), 1024).expect("owned selected text"),
        )
    };
    let id = RequiredReferenceId::new("reference").expect("owned reference id");
    SelectedSkillBundle::new(
        SelectedSkillIdentity::new(
            SelectedSkillId::new("fixture.owned-skill").expect("owned skill id"),
            SelectedSkillProvenance::ProjectBound,
            descriptor("host://skill", body.len()),
        ),
        SelectedSkillRevision::new("1").expect("owned revision"),
        SelectedContentDigest::of_bytes(body),
        [RequiredReferenceDescriptor::new(
            id.clone(),
            SelectedContentDigest::of_bytes(reference),
            descriptor("host://reference", reference.len()),
        )],
        SelectedSkillBundleBounds::ceiling(),
    )
    .expect("owned bundle")
    .resolve(
        &SelectedSkillHostResources::new()
            .with_skill_body(text(body))
            .with_reference(id, text(reference)),
    )
    .expect("owned bundle resources")
}

pub(super) struct Dispatcher {
    pub(super) workspace: PathBuf,
    pub(super) edit_approval: AtomicBool,
    pub(super) dispatches: AtomicUsize,
    pub(super) projected: bool,
}

impl Dispatcher {
    fn execute(&self, name: &str, input: &Value) -> Option<Value> {
        match name {
            READ if *input == json!({"path": REFERENCE}) => {
                let path = self.workspace.join(REFERENCE);
                let bytes = if self.projected {
                    // The owned fixture uses an exact canonical path and a
                    // fixed snapshot. It has no arbitrary read capability.
                    if fs::canonicalize(&path).ok()?
                        != self.workspace.canonicalize().ok()?.join(REFERENCE)
                        || !fs::symlink_metadata(&path).ok()?.is_file()
                    {
                        return None;
                    }
                    let expected = "{\"fixture\":\"OWNED_CANONICAL_REFERENCE_486\"}\n";
                    let mut bytes = String::new();
                    File::open(path)
                        .ok()?
                        .take(expected.len() as u64 + 1)
                        .read_to_string(&mut bytes)
                        .ok()?;
                    if bytes != expected {
                        return None;
                    }
                    bytes
                } else {
                    fs::read_to_string(path).ok()?
                };
                Some(json!({"reference": bytes}))
            }
            EDIT if *input == json!({"content": APPROVED})
                && self.edit_approval.swap(false, Ordering::SeqCst) =>
            {
                let mut options = OpenOptions::new();
                if self.projected {
                    options.write(true).create_new(true);
                } else {
                    options.append(true).create(true);
                }
                let mut file = options.open(self.workspace.join("draft.txt")).ok()?;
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
