use super::{
    Attachment, Data, Location, Page, Read, ReadControl, binding_mismatch, get, malformed,
    validate_cursor,
};
use crate::failure::failure;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use swallowtail_core::{
    ProviderSessionActivityState, ProviderSessionDisplayContent, ProviderSessionImportAvailability,
    ProviderSessionImportUnavailableReason, ResourceAccess, SessionAccessPolicy, SessionRef,
};
use swallowtail_runtime::{
    HostServices, ProviderSessionCandidate, ProviderSessionCandidateId,
    ProviderSessionCatalogueOutcome, ProviderSessionCataloguePlan, ProviderSessionCatalogueRequest,
    ProviderSessionImportOutcome, ProviderSessionImportPlan, ProviderSessionImportRequest,
    ProviderSessionImportRevalidation, ProviderSessionOperationFailure,
    ProviderSessionOperationFailureStage, RequestId, RuntimeFailure, ScopeId,
    validate_provider_session_catalogue_execution, validate_provider_session_import_execution,
};

impl Attachment {
    pub(crate) async fn list_sessions(
        &self,
        plan: &ProviderSessionCataloguePlan,
        request: &ProviderSessionCatalogueRequest,
        services: &HostServices,
    ) -> Result<ProviderSessionCatalogueOutcome, ProviderSessionOperationFailure> {
        use ProviderSessionOperationFailureStage::{BeforeDispatch, CatalogueDispatch};

        validate_provider_session_catalogue_execution(plan, request, services)?;
        let scope = scope("catalogue", request.request_id())
            .map_err(|error| operation_failure(BeforeDispatch, error))?;
        let ((candidates, next), cleanup) = self
            .read(
                plan.preflight(),
                plan.agreement().scope().working_resource_ref(),
                scope,
                services,
                ReadControl {
                    cancellation: Some(request.cancellation()),
                    deadline: plan.agreement().deadline(),
                },
                async |read| {
                    let directory = read.directory()?;
                    let scope_key = scope_key(read.endpoint, directory);
                    let limit = plan.agreement().bounds().maximum_page_size().get();
                    let cursor = request.cursor();
                    let native_cursor = cursor
                        .map(|cursor| {
                            cursor
                                .as_provider_value()
                                .strip_prefix(&scope_key)
                                .ok_or_else(binding_mismatch)
                        })
                        .transpose()?;
                    let mut query = get("/api/session").with_query("limit", limit.to_string());
                    query = match native_cursor {
                        Some(cursor) => query.with_query("cursor", cursor),
                        None => query
                            .with_query("order", "desc")
                            .with_query("directory", directory),
                    };
                    let (page, _) = read.get::<Page<Session>>(query).await?;
                    if page.data.len() > limit as usize {
                        return Err(malformed());
                    }
                    if let Some(next) = &page.cursor.next {
                        validate_cursor(
                            next,
                            plan.agreement().bounds().maximum_cursor_bytes().get() as usize,
                        )?;
                        if native_cursor.is_some_and(|cursor| cursor == next) {
                            return Err(malformed());
                        }
                    }
                    for row in &page.data {
                        row.location.check(directory)?;
                    }
                    let active = if page.data.is_empty() {
                        BTreeMap::new()
                    } else {
                        read.active().await?
                    };
                    let seen = cursor.map_or(0, |cursor| cursor.observed_candidates());
                    let candidates = page
                        .data
                        .into_iter()
                        .enumerate()
                        .map(|(index, row)| {
                            let ordinal = u64::from(seen) + index as u64;
                            let id =
                                ProviderSessionCandidateId::new(format!("{scope_key}{ordinal}"))
                                    .map_err(|_| malformed())?;
                            let activity = row.activity(&active);
                            let availability = row.availability(activity);
                            let display = ProviderSessionDisplayContent::new(row.title, None)
                                .map_err(|_| malformed())?;
                            ProviderSessionCandidate::new(
                                plan,
                                id,
                                session_ref(row.id)?,
                                display,
                                Some(row.time.updated),
                                activity,
                                availability,
                            )
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    let next = page
                        .cursor
                        .next
                        .map(|cursor| format!("{scope_key}{cursor}"));
                    Ok((candidates, next))
                },
            )
            .await
            .map_err(|error| operation_failure(CatalogueDispatch, error))?;
        ProviderSessionCatalogueOutcome::new(plan, request, candidates, next, cleanup)
    }

    pub(crate) async fn import_session(
        &self,
        plan: &ProviderSessionImportPlan,
        request: &ProviderSessionImportRequest,
        services: &HostServices,
    ) -> Result<ProviderSessionImportOutcome, ProviderSessionOperationFailure> {
        use ProviderSessionOperationFailureStage::{BeforeDispatch, ImportRevalidation};

        validate_provider_session_import_execution(plan, request, services)?;
        let candidate = plan.agreement().candidate();
        if plan.agreement().session().access_policy()
            != &SessionAccessPolicy::ambient_harness(ResourceAccess::Read)
        {
            return Err(operation_failure(BeforeDispatch, binding_mismatch()));
        }
        let resource = plan.agreement().working_resource();
        let scope = scope("import", request.request_id())
            .map_err(|error| operation_failure(BeforeDispatch, error))?;
        let (revalidation, cleanup) = self
            .read(
                plan.preflight(),
                resource,
                scope,
                services,
                ReadControl {
                    cancellation: Some(request.cancellation()),
                    deadline: plan.agreement().deadline(),
                },
                async |read| {
                    let scope_key = scope_key(read.endpoint, read.directory()?);
                    if !candidate.candidate_id().as_str().starts_with(&scope_key) {
                        return Err(binding_mismatch());
                    }
                    let row = read.session(request.provider_session_ref()).await?;
                    let active = read.active().await?;
                    let activity = row.activity(&active);
                    let availability = row.availability(activity);
                    if row.title.as_deref() != candidate.display().title()
                        || Some(row.time.updated) != candidate.updated_at_unix_milliseconds()
                        || availability != ProviderSessionImportAvailability::Available
                    {
                        return Err(failure(
                            "swallowtail.opencode.v2.candidate_changed",
                            "OpenCode session changed after catalogue observation",
                        ));
                    }
                    Ok(ProviderSessionImportRevalidation::new(
                        candidate.candidate_id().clone(),
                        request.provider_session_ref().clone(),
                        resource.clone(),
                        activity,
                        availability,
                    ))
                },
            )
            .await
            .map_err(|error| operation_failure(ImportRevalidation, error))?;
        ProviderSessionImportOutcome::new(plan, request, revalidation, cleanup)
    }
}

// The runtime binds tokens to the logical plan. Include the resolved target and
// location because a provider cursor can override the resource filter.
fn scope_key(endpoint: &str, directory: &str) -> String {
    let mut digest = Sha256::new();
    digest.update(endpoint);
    digest.update([0]);
    digest.update(directory);
    format!("{}:", URL_SAFE_NO_PAD.encode(digest.finalize()))
}

#[derive(Deserialize)]
pub(super) struct Session {
    pub(super) id: String,
    pub(super) model: Option<super::models::ModelRef>,
    pub(super) permissions: Option<serde_json::Value>,
    title: Option<String>,
    #[serde(rename = "parentID")]
    parent_id: Option<String>,
    pub(super) outcome: Option<SessionOutcome>,
    pub(super) time: SessionTime,
    pub(super) location: Location,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(super) enum SessionOutcome {
    Succeeded,
    Failed,
    Interrupted,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
pub(super) struct SessionTime {
    pub(super) updated: u64,
    pub(super) busy: Option<u64>,
    pub(super) idle: Option<u64>,
    archived: Option<u64>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub(super) enum Active {
    Running,
}

impl Session {
    fn activity(&self, active: &BTreeMap<String, Active>) -> ProviderSessionActivityState {
        if active.contains_key(&self.id) {
            ProviderSessionActivityState::Active
        } else {
            ProviderSessionActivityState::Inactive
        }
    }

    fn availability(
        &self,
        activity: ProviderSessionActivityState,
    ) -> ProviderSessionImportAvailability {
        use ProviderSessionImportUnavailableReason as Reason;
        let reason = if self.time.archived.is_some() {
            Reason::Archived
        } else if self.parent_id.is_some() {
            Reason::ProviderReportedUnavailable
        } else if activity == ProviderSessionActivityState::Active {
            Reason::Active
        } else {
            return ProviderSessionImportAvailability::Available;
        };
        ProviderSessionImportAvailability::Unavailable(reason)
    }
}

impl Read<'_> {
    pub(super) async fn session(&self, session: &SessionRef) -> Result<Session, RuntimeFailure> {
        let path = session_path(session)?;
        let (Data { data }, _) = self.get::<Data<Session>>(get(path)).await?;
        data.location.check(self.directory()?)?;
        if data.id != session.as_provider_value() {
            return Err(binding_mismatch());
        }
        Ok(data)
    }

    pub(super) async fn active(&self) -> Result<BTreeMap<String, Active>, RuntimeFailure> {
        let (Data { data }, _) = self
            .get::<Data<BTreeMap<String, Active>>>(get("/api/session/active"))
            .await?;
        Ok(data)
    }
}

pub(super) fn session_path(session: &SessionRef) -> Result<String, RuntimeFailure> {
    let id = session.as_provider_value();
    check_id(id)?;
    Ok(format!("/api/session/{id}"))
}

fn session_ref(id: String) -> Result<SessionRef, RuntimeFailure> {
    check_id(&id)?;
    SessionRef::new(id).map_err(|_| malformed())
}

fn check_id(id: &str) -> Result<(), RuntimeFailure> {
    if !id.starts_with("ses")
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~'))
    {
        return Err(malformed());
    }
    Ok(())
}

fn scope(operation: &str, request_id: &RequestId) -> Result<ScopeId, RuntimeFailure> {
    ScopeId::new(format!("opencode-v2.{operation}.{}", request_id.as_str()))
        .map_err(|_| binding_mismatch())
}

fn operation_failure(
    stage: ProviderSessionOperationFailureStage,
    error: RuntimeFailure,
) -> ProviderSessionOperationFailure {
    ProviderSessionOperationFailure::new(stage, error.diagnostic().clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_session(parent_id: Option<&str>, archived: Option<u64>) -> Session {
        Session {
            id: "ses_abc-1.2~3".to_owned(),
            model: None,
            permissions: None,
            title: Some("Title".to_owned()),
            parent_id: parent_id.map(str::to_owned),
            outcome: Some(SessionOutcome::Succeeded),
            time: SessionTime {
                updated: 1_700_000_000_000,
                busy: None,
                idle: Some(1_700_000_000_000),
                archived,
            },
            location: Location {
                directory: "/work".to_owned(),
            },
        }
    }

    #[test]
    fn validates_session_ids_and_builds_paths() {
        let ok = SessionRef::new("ses_abc-1.2~3").unwrap();
        assert_eq!(session_path(&ok).unwrap(), "/api/session/ses_abc-1.2~3");
        assert!(session_ref("ses_123".to_owned()).is_ok());

        for bad in ["other_1", "ses/traversal", "ses?query=1", "ses with space"] {
            assert_eq!(
                check_id(bad)
                    .expect_err("invalid session id")
                    .diagnostic()
                    .code(),
                "swallowtail.opencode.v2.malformed",
                "id {bad:?}"
            );
        }
    }

    #[test]
    fn scope_key_separates_endpoint_and_directory_boundaries() {
        let a = scope_key("http://127.0.0.1:4096", "/work/a");
        let b = scope_key("http://127.0.0.1:4096/", "work/a");
        assert!(a.ends_with(':'));
        assert_ne!(a, b);
        assert_eq!(a, scope_key("http://127.0.0.1:4096", "/work/a"));
    }

    #[test]
    fn session_activity_and_availability_follow_precedence() {
        let mut active_map = BTreeMap::new();
        active_map.insert("ses_abc-1.2~3".to_owned(), Active::Running);

        // Archived beats parent_id and active
        let archived_child = sample_session(Some("ses_parent"), Some(100));
        let act = archived_child.activity(&active_map);
        assert_eq!(act, ProviderSessionActivityState::Active);
        assert_eq!(
            archived_child.availability(act),
            ProviderSessionImportAvailability::Unavailable(
                ProviderSessionImportUnavailableReason::Archived
            )
        );

        // Child session (parent_id) beats active
        let child = sample_session(Some("ses_parent"), None);
        assert_eq!(
            child.availability(ProviderSessionActivityState::Active),
            ProviderSessionImportAvailability::Unavailable(
                ProviderSessionImportUnavailableReason::ProviderReportedUnavailable
            )
        );

        // Active root session is unavailable(Active)
        let root = sample_session(None, None);
        assert_eq!(
            root.availability(ProviderSessionActivityState::Active),
            ProviderSessionImportAvailability::Unavailable(
                ProviderSessionImportUnavailableReason::Active
            )
        );

        // Inactive non-archived root session is available
        assert_eq!(
            root.activity(&BTreeMap::new()),
            ProviderSessionActivityState::Inactive
        );
        assert_eq!(
            root.availability(ProviderSessionActivityState::Inactive),
            ProviderSessionImportAvailability::Available
        );
    }
}
