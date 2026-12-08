use crate::{AcpHarness, failure::RouteFailure};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use swallowtail_acp_client::{AcpConnection, AcpConnectionHooks, SessionUpdateDisposition};
use swallowtail_core::SafeDiagnostic;
use swallowtail_protocol_acp::RpcError;
use swallowtail_runtime::{
    NegotiatedSessionModelOption, NegotiatedSessionModelOptions, RuntimeFailure,
};

const MODE_OPTION_ID: &str = "mode";
const MODE_OPTION_CATEGORY: &str = "mode";
const PLAN_MODE_VALUE: &str = "plan";
const MODEL_OPTION_ID: &str = "model";

#[derive(Clone, Copy)]
enum OptionPhase {
    Snapshot,
    Confirmation,
}

pub(super) fn parse_negotiated_model_options(
    response: &Value,
) -> Result<Option<NegotiatedSessionModelOptions>, RuntimeFailure> {
    if let Some(config_options) = response.get("configOptions") {
        let options = config_options
            .as_array()
            .ok_or_else(model_options_invalid)?;
        let matches = options
            .iter()
            .filter(|option| option.get("id").and_then(Value::as_str) == Some(MODEL_OPTION_ID))
            .collect::<Vec<_>>();
        match matches.as_slice() {
            [] => {}
            [option] => return parse_config_model_option(option).map(Some),
            _ => return Err(model_options_invalid()),
        }
    }
    let Some(models) = response.get("models") else {
        return Ok(None);
    };
    let models = models.as_object().ok_or_else(model_options_invalid)?;
    let Some(available) = models.get("availableModels") else {
        return Ok(None);
    };
    let available = available.as_array().ok_or_else(model_options_invalid)?;
    let current = models
        .get("currentModelId")
        .and_then(Value::as_str)
        .ok_or_else(model_options_invalid)?;
    let parsed = available
        .iter()
        .map(|model| {
            let model = model.as_object().ok_or_else(model_options_invalid)?;
            let value = model
                .get("modelId")
                .and_then(Value::as_str)
                .ok_or_else(model_options_invalid)?;
            let display_name = match model.get("name") {
                Some(name) => Some(name.as_str().ok_or_else(model_options_invalid)?.to_owned()),
                None => None,
            };
            NegotiatedSessionModelOption::new(value, display_name)
                .map_err(|_| model_options_invalid())
        })
        .collect::<Result<Vec<_>, _>>()?;
    NegotiatedSessionModelOptions::new(current, parsed)
        .map(Some)
        .map_err(|_| model_options_invalid())
}

fn parse_config_model_option(
    option: &Value,
) -> Result<NegotiatedSessionModelOptions, RuntimeFailure> {
    if option.get("type").and_then(Value::as_str) != Some("select")
        || option.get("category").and_then(Value::as_str) != Some(MODEL_OPTION_ID)
    {
        return Err(model_options_invalid());
    }
    let current = option
        .get("currentValue")
        .and_then(Value::as_str)
        .ok_or_else(model_options_invalid)?;
    let rows = option
        .get("options")
        .and_then(Value::as_array)
        .ok_or_else(model_options_invalid)?;
    let parsed = rows
        .iter()
        .map(|row| {
            let value = row
                .get("value")
                .and_then(Value::as_str)
                .ok_or_else(model_options_invalid)?;
            let display_name = match row.get("name") {
                Some(name) => Some(name.as_str().ok_or_else(model_options_invalid)?.to_owned()),
                None => None,
            };
            NegotiatedSessionModelOption::new(value, display_name)
                .map_err(|_| model_options_invalid())
        })
        .collect::<Result<Vec<_>, _>>()?;
    NegotiatedSessionModelOptions::new(current, parsed).map_err(|_| model_options_invalid())
}

fn model_options_invalid() -> RuntimeFailure {
    RuntimeFailure::new(SafeDiagnostic::new(
        "swallowtail.negotiated_model_options.invalid",
        "Harness returned invalid bounded negotiated model options",
    ))
}

pub(super) async fn negotiate_plan_mode(
    harness: &AcpHarness,
    connection: &AcpConnection,
    guard: &PlanModeGuardHooks,
    session_id: &str,
    snapshot: &Value,
) -> Result<(), RuntimeFailure> {
    if has_config_mode_option(harness, snapshot)? {
        let option_current = parse_config_mode_option(harness, snapshot, OptionPhase::Snapshot)?;
        if snapshot.get("modes").is_some() {
            let modes_current = parse_modes_snapshot(harness, snapshot)?;
            if modes_current != option_current {
                return Err(harness.failure(
                    RouteFailure::HarnessModeOptionAmbiguous,
                    format!(
                        "{} ACP advertised contradictory current harness-mode truth",
                        harness.label
                    ),
                ));
            }
        }
        if option_current == PLAN_MODE_VALUE {
            guard.arm();
            return Ok(());
        }
        let id = connection.allocate_request_id();
        guard.arm_on_mode_set_response(id);
        let confirmation = connection
            .request_with_id(
                id,
                "session/set_config_option",
                json!({
                    "sessionId": session_id,
                    "configId": MODE_OPTION_ID,
                    "value": PLAN_MODE_VALUE,
                }),
            )
            .await?;
        let confirmed =
            parse_config_mode_option(harness, &confirmation, OptionPhase::Confirmation)?;
        if confirmed != PLAN_MODE_VALUE {
            return Err(harness.failure(
                RouteFailure::HarnessModeMismatch,
                format!(
                    "{} ACP harness-mode confirmation does not match the requested mode",
                    harness.label
                ),
            ));
        }
        return Ok(());
    }

    if snapshot.get("modes").is_some() {
        let modes_current = parse_modes_snapshot(harness, snapshot)?;
        if modes_current == PLAN_MODE_VALUE {
            guard.arm();
            return Ok(());
        }
        let id = connection.allocate_request_id();
        guard.arm_on_mode_set_response(id);
        let confirmation = connection
            .request_with_id(
                id,
                "session/set_mode",
                json!({
                    "sessionId": session_id,
                    "modeId": PLAN_MODE_VALUE,
                }),
            )
            .await?;
        confirm_set_mode_response(harness, &confirmation)?;
        return Ok(());
    }

    Err(missing_mode_option(harness, OptionPhase::Snapshot))
}

fn has_config_mode_option(harness: &AcpHarness, snapshot: &Value) -> Result<bool, RuntimeFailure> {
    let Some(config_options) = snapshot.get("configOptions") else {
        return Ok(false);
    };
    let options = config_options
        .as_array()
        .ok_or_else(|| malformed_mode_option(harness))?;
    Ok(options
        .iter()
        .any(|option| option.get("id").and_then(Value::as_str) == Some(MODE_OPTION_ID)))
}

fn parse_modes_snapshot<'a>(
    harness: &AcpHarness,
    root: &'a Value,
) -> Result<&'a str, RuntimeFailure> {
    let modes = root
        .get("modes")
        .ok_or_else(|| missing_mode_option(harness, OptionPhase::Snapshot))?;
    let available = modes
        .get("availableModes")
        .and_then(Value::as_array)
        .filter(|rows| !rows.is_empty())
        .ok_or_else(|| malformed_mode_option(harness))?;
    let mut values = Vec::new();
    for row in available {
        let value = row
            .get("id")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| malformed_mode_option(harness))?;
        if values.contains(&value) {
            return Err(harness.failure(
                RouteFailure::HarnessModeOptionAmbiguous,
                format!(
                    "{} ACP advertised more than one matching harness mode",
                    harness.label
                ),
            ));
        }
        values.push(value);
    }
    if !values.contains(&PLAN_MODE_VALUE) {
        return Err(missing_mode_option(harness, OptionPhase::Snapshot));
    }
    let current = modes
        .get("currentModeId")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| malformed_mode_option(harness))?;
    if !values.contains(&current) {
        return Err(malformed_mode_option(harness));
    }
    Ok(current)
}

fn parse_config_mode_option<'a>(
    harness: &AcpHarness,
    root: &'a Value,
    phase: OptionPhase,
) -> Result<&'a str, RuntimeFailure> {
    let options = root
        .get("configOptions")
        .and_then(Value::as_array)
        .ok_or_else(|| missing_mode_option(harness, phase))?;
    let mut matches = options
        .iter()
        .filter(|option| option.get("id").and_then(Value::as_str) == Some(MODE_OPTION_ID));
    let option = matches
        .next()
        .ok_or_else(|| missing_mode_option(harness, phase))?;
    if matches.next().is_some() {
        return Err(harness.failure(
            RouteFailure::HarnessModeOptionAmbiguous,
            format!(
                "{} ACP advertised more than one harness-mode option",
                harness.label
            ),
        ));
    }
    if option.get("type").and_then(Value::as_str) != Some("select")
        || option.get("category").and_then(Value::as_str) != Some(MODE_OPTION_CATEGORY)
    {
        return Err(malformed_mode_option(harness));
    }
    let current = option
        .get("currentValue")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| malformed_mode_option(harness))?;
    let rows = option
        .get("options")
        .and_then(Value::as_array)
        .filter(|rows| !rows.is_empty())
        .ok_or_else(|| malformed_mode_option(harness))?;
    let mut values = Vec::new();
    for row in rows {
        let value = row
            .get("value")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| malformed_mode_option(harness))?;
        if values.contains(&value) {
            return Err(malformed_mode_option(harness));
        }
        values.push(value);
    }
    if !values.contains(&PLAN_MODE_VALUE) {
        return Err(missing_mode_option(harness, phase));
    }
    if !values.contains(&current) {
        return Err(malformed_mode_option(harness));
    }
    Ok(current)
}

fn confirm_set_mode_response(harness: &AcpHarness, response: &Value) -> Result<(), RuntimeFailure> {
    let Some(object) = response.as_object() else {
        return Err(missing_mode_option(harness, OptionPhase::Confirmation));
    };
    if object.contains_key("modes") {
        let confirmed = parse_modes_snapshot(harness, response)?;
        if confirmed != PLAN_MODE_VALUE {
            return Err(harness.failure(
                RouteFailure::HarnessModeMismatch,
                format!(
                    "{} ACP harness-mode confirmation does not match the requested mode",
                    harness.label
                ),
            ));
        }
        return Ok(());
    }
    if let Some(current) = object.get("currentModeId") {
        let current = current
            .as_str()
            .filter(|value| !value.is_empty())
            .ok_or_else(|| malformed_mode_option(harness))?;
        if current != PLAN_MODE_VALUE {
            return Err(harness.failure(
                RouteFailure::HarnessModeMismatch,
                format!(
                    "{} ACP harness-mode confirmation does not match the requested mode",
                    harness.label
                ),
            ));
        }
    }
    Ok(())
}

fn missing_mode_option(harness: &AcpHarness, phase: OptionPhase) -> RuntimeFailure {
    match phase {
        OptionPhase::Snapshot => harness.failure(
            RouteFailure::HarnessModeOptionMissing,
            format!(
                "{} ACP did not advertise the requested harness-mode option",
                harness.label
            ),
        ),
        OptionPhase::Confirmation => harness.failure(
            RouteFailure::HarnessModeConfirmationMissing,
            format!(
                "{} ACP did not confirm the selected harness mode",
                harness.label
            ),
        ),
    }
}

fn malformed_mode_option(harness: &AcpHarness) -> RuntimeFailure {
    harness.failure(
        RouteFailure::HarnessModeOptionMalformed,
        format!(
            "{} ACP advertised an invalid harness-mode option",
            harness.label
        ),
    )
}

/// Connection hook that fails closed if an ACP harness widens or contradicts a
/// negotiated `plan` mode either during a turn or between turns.
///
/// Arming happens synchronously inside [`AcpConnectionHooks::on_response`] for
/// both `session/new` (when already in `plan`) and `session/set_mode` /
/// `session/set_config_option` so a drift notification coalesced into the same
/// read batch as the confirmation response can never bypass the guard.
pub(super) struct PlanModeGuardHooks {
    harness: &'static AcpHarness,
    armed: AtomicBool,
    new_session_request_id: AtomicU64,
    mode_set_request_id: AtomicU64,
}

impl PlanModeGuardHooks {
    pub(super) const fn new(harness: &'static AcpHarness) -> Self {
        Self {
            harness,
            armed: AtomicBool::new(false),
            new_session_request_id: AtomicU64::new(0),
            mode_set_request_id: AtomicU64::new(0),
        }
    }

    pub(super) fn arm(&self) {
        self.armed.store(true, Ordering::SeqCst);
    }

    pub(super) fn watch_new_session_response(&self, id: u64) {
        self.new_session_request_id.store(id, Ordering::SeqCst);
    }

    pub(super) fn arm_on_mode_set_response(&self, id: u64) {
        self.mode_set_request_id.store(id, Ordering::SeqCst);
    }

    fn mode_widened(&self) -> RuntimeFailure {
        self.harness.failure(
            RouteFailure::ModeWidened,
            format!(
                "{} ACP changed the preflight-bound session mode",
                self.harness.label
            ),
        )
    }
}

fn snapshot_already_in_plan(value: &Value) -> bool {
    if let Some(options) = value.get("configOptions").and_then(Value::as_array) {
        let mut matches = options
            .iter()
            .filter(|option| option.get("id").and_then(Value::as_str) == Some(MODE_OPTION_ID));
        if let Some(option) = matches.next() {
            return matches.next().is_none()
                && option.get("currentValue").and_then(Value::as_str) == Some(PLAN_MODE_VALUE);
        }
    }
    value
        .get("modes")
        .and_then(|modes| modes.get("currentModeId"))
        .and_then(Value::as_str)
        == Some(PLAN_MODE_VALUE)
}

impl AcpConnectionHooks for PlanModeGuardHooks {
    fn on_response(&self, id: u64, result: &Result<Value, RpcError>) {
        if id == 0 {
            return;
        }
        let Ok(value) = result else {
            return;
        };
        if id == self.mode_set_request_id.load(Ordering::SeqCst)
            || (id == self.new_session_request_id.load(Ordering::SeqCst)
                && snapshot_already_in_plan(value))
        {
            self.arm();
        }
    }

    fn on_session_update(
        &self,
        params: &Value,
    ) -> Result<SessionUpdateDisposition, RuntimeFailure> {
        if !self.armed.load(Ordering::SeqCst) {
            return Ok(SessionUpdateDisposition::RouteToActiveTurn);
        }
        let Some(update) = params.get("update").and_then(Value::as_object) else {
            return Ok(SessionUpdateDisposition::RouteToActiveTurn);
        };
        match update.get("sessionUpdate").and_then(Value::as_str) {
            Some("current_mode_update") => {
                if update.get("currentModeId").and_then(Value::as_str) != Some(PLAN_MODE_VALUE) {
                    return Err(self.mode_widened());
                }
            }
            Some("config_option_update") => {
                if let Some(config_options) = update.get("configOptions") {
                    let options = config_options
                        .as_array()
                        .ok_or_else(|| self.mode_widened())?;
                    let mut mode_options = options.iter().filter(|option| {
                        option.get("id").and_then(Value::as_str) == Some(MODE_OPTION_ID)
                    });
                    if let Some(option) = mode_options.next()
                        && (mode_options.next().is_some()
                            || option.get("currentValue").and_then(Value::as_str)
                                != Some(PLAN_MODE_VALUE))
                    {
                        return Err(self.mode_widened());
                    }
                }
            }
            _ => {}
        }
        Ok(SessionUpdateDisposition::RouteToActiveTurn)
    }
}
