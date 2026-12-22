use crate::registered_tools::{CodexRegisteredToolBinding, CodexRegisteredToolRuntime};
use crate::rpc::failure;
use crate::turn_state::TurnObservationMode;
use serde_json::Value;
use std::collections::BTreeSet;
use std::sync::Arc;
use swallowtail_core::{
    Capability, CapabilityConstraint, CapabilityRequirement, HarnessMode, PreflightPlan,
    ProviderRequestPolicy,
};
use swallowtail_runtime::{
    HostServices, IdiomSessionOption, RegisteredToolPayload, ResolvedSkillBundle, RuntimeFailure,
    SchemaDocument, SessionOptions, ToolDeclaration, resolve_idiom_instructions,
};

const JSON_SCHEMA_MEDIA_TYPE: &str = "application/schema+json";

pub(crate) struct CodexSessionInput {
    developer_instructions: Option<String>,
    reasoning_effort: Option<String>,
    collaboration_mode: Option<Value>,
    dynamic_tools: Vec<Value>,
    declared_tools: BTreeSet<String>,
    registered: Option<Arc<CodexRegisteredToolRuntime>>,
    selected_skill: Option<Value>,
}

pub(crate) struct CodexSessionRuntime {
    pub(crate) reasoning_effort: Option<String>,
    pub(crate) collaboration_mode: Option<Value>,
    pub(crate) declared_tools: BTreeSet<String>,
    pub(crate) registered: Option<Arc<CodexRegisteredToolRuntime>>,
    pub(crate) deadline_planned: bool,
    pub(crate) turn_sandbox_policy: Option<Value>,
    pub(crate) provider_requests: ProviderRequestPolicy,
    pub(crate) turn_observation: TurnObservationMode,
}

impl CodexSessionRuntime {
    pub(crate) fn with_turn_observation(mut self, turn_observation: TurnObservationMode) -> Self {
        self.turn_observation = turn_observation;
        self
    }
}

impl CodexSessionInput {
    pub(crate) fn for_open(
        plan: &PreflightPlan,
        options: &SessionOptions,
        services: &HostServices,
    ) -> Result<Self, RuntimeFailure> {
        Self::prepare(plan, options, services, true)
    }

    pub(crate) fn for_resume(
        plan: &PreflightPlan,
        options: &SessionOptions,
        services: &HostServices,
    ) -> Result<Self, RuntimeFailure> {
        Self::prepare(plan, options, services, false)
    }

    fn prepare(
        plan: &PreflightPlan,
        options: &SessionOptions,
        services: &HostServices,
        allows_tools: bool,
    ) -> Result<Self, RuntimeFailure> {
        let tools = options.tools().collect::<Vec<_>>();
        validate_feature_binding(
            plan,
            options.reasoning_mode().is_some(),
            Capability::ReasoningSelection,
            "reasoning selection",
        )?;
        validate_feature_binding(
            plan,
            options.harness_mode().is_some(),
            Capability::HarnessModeSelection,
            "harness mode selection",
        )?;
        validate_idioms(plan, options)?;
        validate_feature_binding(
            plan,
            !tools.is_empty(),
            Capability::ToolCalls,
            "dynamic tools",
        )?;
        validate_reasoning(plan, options)?;
        validate_harness_mode(plan, options)?;
        validate_tools(plan, &tools)?;
        if !allows_tools && !tools.is_empty() {
            return Err(unsupported(
                "dynamic tools on resumed threads in the current Codex protocol",
            ));
        }

        let mut declared_tools = BTreeSet::new();
        let dynamic_tools = tools
            .into_iter()
            .map(|tool| {
                if !declared_tools.insert(tool.name().to_owned()) {
                    return Err(plan_mismatch("duplicate dynamic tool names"));
                }
                translate_tool(tool)
            })
            .collect::<Result<Vec<_>, _>>()?;

        let developer_instructions = resolve_idiom_instructions(services, options)
            .map_err(|unavailable| {
                failure(
                    "swallowtail.codex.app_server.idiom_source_missing",
                    unavailable.to_string(),
                )
            })?
            .map(|content| content.as_str().to_owned());
        let reasoning_effort = options
            .reasoning_mode()
            .map(|mode| mode.as_str().to_owned());
        let collaboration_mode = match options.harness_mode() {
            Some(mode) => {
                debug_assert_eq!(mode, HarnessMode::Plan);
                // Plan mode needs the preflight-bound model; a plan without one
                // is a refusal, never a panic in the request path.
                let model = plan.model_id().ok_or_else(|| {
                    failure(
                        "swallowtail.codex.app_server.model_missing",
                        "Codex plan mode requires a preflight-bound model",
                    )
                })?;
                Some(serde_json::json!({
                    "mode": "plan",
                    "settings": {
                        "model": model.as_str(),
                        "reasoning_effort": reasoning_effort,
                        "developer_instructions": developer_instructions,
                    }
                }))
            }
            None => None,
        };
        Ok(Self {
            developer_instructions,
            reasoning_effort,
            collaboration_mode,
            dynamic_tools,
            declared_tools,
            registered: None,
            selected_skill: None,
        })
    }

    /// Binds one qualified registered selection to this session's tool set.
    ///
    /// The session must have declared exactly the registered dynamic tools;
    /// anything else fails before the provider thread starts.
    pub(crate) fn with_registered_tools(
        mut self,
        binding: CodexRegisteredToolBinding,
        services: &HostServices,
    ) -> Result<Self, RuntimeFailure> {
        self.registered = Some(Arc::new(CodexRegisteredToolRuntime::bind(
            binding,
            &self.dynamic_tools,
            services,
        )?));
        Ok(self)
    }

    /// Renders the resolved bundle as one distinct labelled thread/start input.
    ///
    /// The labelled input carries the bundle's identity, provenance, revision,
    /// digest, and every bounded resolved content item byte-identical to what
    /// Swallowtail validated. Rendering happens here, before any provider
    /// connection: a non-text payload fails typed instead of reaching the
    /// wire. The input never merges into developer instructions or user text.
    pub(crate) fn with_selected_skill_bundle(
        mut self,
        bundle: ResolvedSkillBundle,
    ) -> Result<Self, RuntimeFailure> {
        let content = |payload: &RegisteredToolPayload| -> Result<Value, RuntimeFailure> {
            let body = std::str::from_utf8(payload.expose_for_execution()).map_err(|_| {
                failure(
                    "swallowtail.codex.app_server.selected_skill_payload_not_text",
                    "Selected skill payload is not valid UTF-8 text",
                )
            })?;
            Ok(serde_json::json!({
                "mediaType": payload.media_type().as_str(),
                "content": body,
            }))
        };
        let mut references = Vec::with_capacity(bundle.references().len());
        for reference in bundle.references() {
            references.push(serde_json::json!({
                "id": reference.id().as_str(),
                "digest": reference.digest().as_str(),
                "content": content(reference.payload())?,
            }));
        }
        self.selected_skill = Some(serde_json::json!({
            "identity": bundle.identity().id().as_str(),
            "provenance": bundle.identity().provenance().as_str(),
            "revision": bundle.revision().as_str(),
            "digest": bundle.digest().as_str(),
            "body": content(bundle.body())?,
            "requiredReferences": references,
        }));
        Ok(self)
    }

    #[expect(
        clippy::expect_used,
        reason = "constructor input is a static literal that always satisfies its checks"
    )]
    pub(crate) fn apply_open(&self, params: &mut Value) {
        let object = params
            .as_object_mut()
            .expect("static thread/start parameters are an object");
        if let Some(instructions) = &self.developer_instructions {
            object.insert(
                "developerInstructions".to_owned(),
                Value::String(instructions.clone()),
            );
        }
        if !self.dynamic_tools.is_empty() {
            object.insert(
                "dynamicTools".to_owned(),
                Value::Array(self.dynamic_tools.clone()),
            );
        }
        if let Some(selected_skill) = &self.selected_skill {
            object.insert("selectedSkillBundle".to_owned(), selected_skill.clone());
        }
    }

    #[expect(
        clippy::expect_used,
        reason = "constructor input is a static literal that always satisfies its checks"
    )]
    pub(crate) fn apply_resume(&self, params: &mut Value) {
        let object = params
            .as_object_mut()
            .expect("static thread/resume parameters are an object");
        if let Some(instructions) = &self.developer_instructions {
            object.insert(
                "developerInstructions".to_owned(),
                Value::String(instructions.clone()),
            );
        }
    }

    pub(crate) fn requires_experimental_api(&self) -> bool {
        !self.dynamic_tools.is_empty() || self.collaboration_mode.is_some()
    }

    pub(crate) fn reasoning_effort(&self) -> Option<&str> {
        self.reasoning_effort.as_deref()
    }

    pub(crate) fn into_runtime(
        self,
        deadline_planned: bool,
        turn_sandbox_policy: Option<Value>,
        provider_requests: ProviderRequestPolicy,
    ) -> CodexSessionRuntime {
        CodexSessionRuntime {
            reasoning_effort: self.reasoning_effort,
            collaboration_mode: self.collaboration_mode,
            declared_tools: self.declared_tools,
            registered: self.registered,
            deadline_planned,
            turn_sandbox_policy,
            provider_requests,
            turn_observation: TurnObservationMode::Standard,
        }
    }
}

/// The plan fixes the idiom source and maximum, so both must match exactly.
fn validate_idioms(plan: &PreflightPlan, options: &SessionOptions) -> Result<(), RuntimeFailure> {
    let requested = options
        .idioms()
        .map(IdiomSessionOption::capability_requirement);
    if requested.as_ref() == capability_requirement(plan, Capability::IdiomsSessionOption) {
        Ok(())
    } else {
        Err(plan_mismatch("idioms session option"))
    }
}

#[expect(
    clippy::expect_used,
    reason = "invariant established by validation earlier on this path"
)]
fn validate_harness_mode(
    plan: &PreflightPlan,
    options: &SessionOptions,
) -> Result<(), RuntimeFailure> {
    let Some(mode) = options.harness_mode() else {
        return Ok(());
    };
    let requirement = capability_requirement(plan, Capability::HarnessModeSelection)
        .expect("feature binding was validated");
    if mode == HarnessMode::Plan
        && requirement.constraints().any(|constraint| {
            matches!(constraint, CapabilityConstraint::HarnessMode(value) if *value == mode)
        })
    {
        Ok(())
    } else {
        Err(plan_mismatch("harness mode"))
    }
}

#[expect(
    clippy::expect_used,
    reason = "invariant established by validation earlier on this path"
)]
fn validate_reasoning(
    plan: &PreflightPlan,
    options: &SessionOptions,
) -> Result<(), RuntimeFailure> {
    let Some(mode) = options.reasoning_mode() else {
        return Ok(());
    };
    let requirement = capability_requirement(plan, Capability::ReasoningSelection)
        .expect("feature binding was validated");
    let constraints = requirement.constraints().collect::<Vec<_>>();
    match constraints.as_slice() {
        [CapabilityConstraint::ReasoningMode(value)] if value == mode => Ok(()),
        _ => Err(plan_mismatch("reasoning mode")),
    }
}

#[expect(
    clippy::expect_used,
    reason = "invariant established by validation earlier on this path"
)]
fn validate_tools(plan: &PreflightPlan, tools: &[&ToolDeclaration]) -> Result<(), RuntimeFailure> {
    if tools.is_empty() {
        return Ok(());
    }
    let requirement =
        capability_requirement(plan, Capability::ToolCalls).expect("feature binding was validated");
    let count = u32::try_from(tools.len()).unwrap_or(u32::MAX);
    if !requirement.constraints().any(
        |constraint| matches!(constraint, CapabilityConstraint::ToolMaximumCount(maximum) if count <= *maximum),
    ) {
        return Err(plan_mismatch("dynamic tool count"));
    }
    for tool in tools {
        if tool.schema_media_type() != JSON_SCHEMA_MEDIA_TYPE {
            return Err(unsupported("non-JSON Schema dynamic tools"));
        }
        if !requirement.constraints().any(|constraint| {
            matches!(constraint, CapabilityConstraint::ToolSchemaDialect(value) if value == tool.schema_dialect())
        }) {
            return Err(plan_mismatch("dynamic tool schema dialect"));
        }
        let bytes = match tool.input_schema() {
            SchemaDocument::Inline(bytes) => bytes,
            SchemaDocument::Reference(_) => {
                return Err(unsupported("referenced dynamic tool schemas"));
            }
        };
        let byte_len = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        if !requirement.constraints().any(
            |constraint| matches!(constraint, CapabilityConstraint::ToolMaximumSchemaBytes(maximum) if byte_len <= *maximum),
        ) {
            return Err(plan_mismatch("dynamic tool schema size"));
        }
    }
    Ok(())
}

pub(crate) fn translate_tool(tool: &ToolDeclaration) -> Result<Value, RuntimeFailure> {
    let SchemaDocument::Inline(bytes) = tool.input_schema() else {
        return Err(unsupported("referenced dynamic tool schemas"));
    };
    let schema: Value = serde_json::from_slice(bytes).map_err(|_| {
        failure(
            "swallowtail.codex.app_server.tool_schema_invalid",
            "Codex dynamic tool schema is not valid JSON",
        )
    })?;
    Ok(serde_json::json!({
        "type": "function",
        "name": tool.name(),
        "description": tool.description().map_or("", |value| value.as_str()),
        "inputSchema": schema
    }))
}

fn validate_feature_binding(
    plan: &PreflightPlan,
    requested: bool,
    capability: Capability,
    feature: &str,
) -> Result<(), RuntimeFailure> {
    if requested == capability_requirement(plan, capability).is_some() {
        Ok(())
    } else {
        Err(plan_mismatch(feature))
    }
}

fn capability_requirement(
    plan: &PreflightPlan,
    capability: Capability,
) -> Option<&CapabilityRequirement> {
    plan.requirements()
        .capabilities()
        .find(|requirement| requirement.capability() == capability)
}

fn plan_mismatch(feature: &str) -> RuntimeFailure {
    failure(
        "swallowtail.codex.app_server.preflight_mismatch",
        format!("Codex app-server request does not match preflight for {feature}"),
    )
}

fn unsupported(feature: &str) -> RuntimeFailure {
    failure(
        "swallowtail.codex.app_server.unsupported_input",
        format!("Codex app-server does not support {feature}"),
    )
}
