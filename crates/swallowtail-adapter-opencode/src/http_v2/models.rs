use super::{Attachment, Location, Read, ReadControl, binding_mismatch, finish, get, malformed};
use crate::access::AccessLeases;
use crate::failure::failure;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;
use swallowtail_core::{
    IntegrationFamilyId, ModelCatalogEntry, ModelCatalogObservations, ModelId, ModelMetadata,
    ModelTokenLimits, PreflightPlan, ProviderId,
};
use swallowtail_runtime::{Deadline, HostServices, RuntimeFailure, ScopeId, WorkingResourceRef};

pub(crate) struct ModelCatalogue {
    directory: String,
    models: BTreeMap<(String, String), Model>,
}

struct Model {
    entry: ModelCatalogEntry,
    variants: BTreeSet<String>,
}

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct ModelRef {
    id: String,
    #[serde(rename = "providerID")]
    provider_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    variant: Option<String>,
}

impl ModelRef {
    pub(crate) fn configured(provider_id: String, id: String) -> Self {
        Self {
            id,
            provider_id,
            variant: None,
        }
    }

    pub(super) fn matches_current(&self, current: &Self) -> bool {
        // The shipped server canonicalizes an omitted variant to "default".
        self.id == current.id
            && self.provider_id == current.provider_id
            && self.variant.as_deref().unwrap_or("default")
                == current.variant.as_deref().unwrap_or("default")
    }
}

impl ModelCatalogue {
    pub(crate) fn directory(&self) -> &str {
        &self.directory
    }

    pub(crate) fn entries(&self) -> impl ExactSizeIterator<Item = &ModelCatalogEntry> {
        self.models.values().map(|model| &model.entry)
    }

    /// Resolves a selection against this snapshot, preserving the native
    /// variant verbatim. The wire does not classify variants as reasoning modes.
    pub(crate) fn select(
        &self,
        provider: &ProviderId,
        model: &ModelId,
        variant: Option<&str>,
    ) -> Result<ModelRef, RuntimeFailure> {
        let key = (provider.as_str().to_owned(), model.as_str().to_owned());
        if !self
            .models
            .get(&key)
            .is_some_and(|model| variant.is_none_or(|variant| model.variants.contains(variant)))
        {
            return Err(failure(
                "swallowtail.opencode.v2.model_unavailable",
                "OpenCode model or exact variant is absent from the enabled catalogue snapshot",
            ));
        }
        Ok(ModelRef {
            provider_id: key.0,
            id: key.1,
            variant: variant.map(str::to_owned),
        })
    }
}

impl Attachment {
    pub(crate) async fn models(
        &self,
        plan: &PreflightPlan,
        resource: &WorkingResourceRef,
        scope: ScopeId,
        services: &HostServices,
        control: ReadControl<'_>,
    ) -> Result<ModelCatalogue, RuntimeFailure> {
        let (catalogue, _) = self
            .read(plan, resource, scope, services, control, async |read| {
                read.model_catalogue(Some(read.directory()?)).await
            })
            .await?;
        Ok(catalogue)
    }

    pub(crate) async fn server_models(
        &self,
        scope: ScopeId,
        services: &HostServices,
        control: ReadControl<'_>,
    ) -> Result<ModelCatalogue, RuntimeFailure> {
        let version = self.check_binding(&self.plan, services)?;
        control.check(services)?;
        let mut access = AccessLeases::acquire(&self.plan, scope.clone(), services, None).await?;
        let read = Read {
            endpoint: &access.endpoint,
            auth: None,
            directory: None,
            scope,
            services,
            control,
        };
        let result = async {
            if !self.matches_endpoint(read.endpoint) {
                return Err(binding_mismatch());
            }
            read.verify_version(version).await?;
            read.model_catalogue(None).await
        }
        .await;
        finish(result, access.release(services).await)
    }
}

impl Read<'_> {
    async fn model_catalogue(
        &self,
        directory: Option<&str>,
    ) -> Result<ModelCatalogue, RuntimeFailure> {
        let located = |route: &str| match directory {
            Some(directory) => get(route).with_query("location[directory]", directory),
            None => get(route),
        };
        self.await_plugins(located("/api/plugin"), directory)
            .await?;
        let (catalogue, _) = self
            .get::<Located<Vec<WireModel>>>(located("/api/model").with_query("types", "chat"))
            .await?;
        let (default, _) = self
            .get::<Located<Option<WireModel>>>(located("/api/model/default"))
            .await?;
        let directory = directory.unwrap_or(&catalogue.location.directory);
        if !directory.starts_with('/') {
            return Err(binding_mismatch());
        }
        catalogue.location.check(directory)?;
        default.location.check(directory)?;
        ModelCatalogue::project(directory.to_owned(), catalogue.data, default.data)
    }

    async fn await_plugins(
        &self,
        request: swallowtail_transport_http::HttpRequest,
        directory: Option<&str>,
    ) -> Result<(), RuntimeFailure> {
        let time = self.services.time().ok_or_else(|| {
            failure(
                "swallowtail.opencode.v2.time_service_missing",
                "Plugin settlement requires host time",
            )
        })?;
        let limit = time.now().saturating_add_duration(Duration::from_secs(5));
        let limit = self
            .control
            .deadline
            .map_or(limit, |deadline| limit.min(deadline.instant()));
        let read = Read {
            control: ReadControl {
                deadline: Some(Deadline::at(limit)),
                ..self.control
            },
            endpoint: self.endpoint,
            auth: self.auth,
            directory: self.directory,
            scope: self.scope.clone(),
            services: self.services,
        };
        loop {
            let (plugins, _) = read
                .get::<Located<Vec<PluginInfo>>>(request.clone())
                .await?;
            if let Some(directory) = directory {
                plugins.location.check(directory)?;
            }
            if !plugins.data.is_empty() {
                return Ok(());
            }
            let next = time
                .now()
                .saturating_add_duration(Duration::from_millis(25))
                .min(limit);
            time.wait_until(Deadline::at(next)).await;
        }
    }
}

#[derive(Deserialize)]
struct PluginInfo {
    #[serde(rename = "state")]
    _state: PluginState,
}

#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "lowercase")]
enum PluginState {
    Active,
    Failed,
}

#[derive(Deserialize)]
struct Located<T> {
    location: Location,
    data: T,
}

#[derive(Deserialize)]
struct WireModel {
    id: String,
    #[serde(rename = "providerID")]
    provider_id: String,
    name: String,
    #[serde(rename = "type")]
    kind: Option<String>,
    enabled: bool,
    capabilities: Capabilities,
    limit: Limits,
    variants: Vec<Variant>,
}

#[derive(Deserialize)]
struct Capabilities {
    tools: bool,
}

#[derive(Deserialize)]
struct Limits {
    input: Option<u64>,
    output: u64,
}

#[derive(Deserialize)]
struct Variant {
    id: String,
}

impl ModelCatalogue {
    #[expect(
        clippy::expect_used,
        reason = "constructor input is a static literal that always satisfies its checks"
    )]
    fn project(
        directory: String,
        rows: Vec<WireModel>,
        default: Option<WireModel>,
    ) -> Result<Self, RuntimeFailure> {
        let default_key = default.as_ref().map(|row| (&row.provider_id, &row.id));
        let mut models = BTreeMap::new();
        for row in rows {
            if !row.enabled || row.kind.as_deref().is_some_and(|kind| kind != "chat") {
                continue;
            }
            let is_default = Some((&row.provider_id, &row.id)) == default_key;
            let model_id = ModelId::new(row.id.clone()).map_err(|_| malformed())?;
            let provider_id = ProviderId::new(row.provider_id.clone()).map_err(|_| malformed())?;
            let variants = variants(row.variants)?;
            let observations = ModelCatalogObservations::new(
                IntegrationFamilyId::new("opencode").expect("static family is valid"),
            )
            .with_tool_calling_supported(row.capabilities.tools);
            let metadata = ModelMetadata::with_display_name(row.name)
                .map_err(|_| malformed())?
                .with_default(is_default)
                .with_token_limits(ModelTokenLimits::new(
                    row.limit.input,
                    Some(row.limit.output),
                ))
                .with_catalog_observations(observations);
            let entry = ModelCatalogEntry::new(model_id, metadata).with_provider_id(provider_id);
            if models
                .insert((row.provider_id, row.id), Model { entry, variants })
                .is_some()
            {
                return Err(malformed());
            }
        }
        if let Some(default) = default {
            // Each endpoint observes the current location snapshot independently.
            // A default absent from the list cannot be used as selection evidence.
            let default_variants = variants(default.variants)?;
            if !default.enabled
                || default.kind.as_deref().is_some_and(|kind| kind != "chat")
                || models
                    .get(&(default.provider_id, default.id))
                    .is_none_or(|model| model.variants != default_variants)
            {
                return Err(failure(
                    "swallowtail.opencode.v2.model_snapshot_changed",
                    "OpenCode model list and default returned different enabled model snapshots",
                ));
            }
        }
        Ok(Self { directory, models })
    }
}

fn variants(rows: Vec<Variant>) -> Result<BTreeSet<String>, RuntimeFailure> {
    let mut variants = BTreeSet::new();
    for variant in rows {
        if variant.id.trim().is_empty()
            || variant.id.chars().any(char::is_control)
            || !variants.insert(variant.id)
        {
            return Err(malformed());
        }
    }
    Ok(variants)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wire_model(provider_id: &str, id: &str, enabled: bool, kind: Option<&str>) -> WireModel {
        WireModel {
            id: id.to_owned(),
            provider_id: provider_id.to_owned(),
            name: format!("{provider_id}/{id}"),
            kind: kind.map(str::to_owned),
            enabled,
            capabilities: Capabilities { tools: true },
            limit: Limits {
                input: Some(128_000),
                output: 8_192,
            },
            variants: vec![Variant {
                id: "high".to_owned(),
            }],
        }
    }

    #[test]
    fn model_ref_canonicalizes_omitted_variant_as_default() {
        let omitted = ModelRef::configured("openai".to_owned(), "gpt-5".to_owned());
        let explicit_default = ModelRef {
            id: "gpt-5".to_owned(),
            provider_id: "openai".to_owned(),
            variant: Some("default".to_owned()),
        };
        let explicit_high = ModelRef {
            id: "gpt-5".to_owned(),
            provider_id: "openai".to_owned(),
            variant: Some("high".to_owned()),
        };
        let other_model = ModelRef::configured("openai".to_owned(), "gpt-4".to_owned());

        assert!(omitted.matches_current(&explicit_default));
        assert!(explicit_default.matches_current(&omitted));
        assert!(!omitted.matches_current(&explicit_high));
        assert!(!omitted.matches_current(&other_model));
    }

    #[test]
    fn project_filters_disabled_and_non_chat_models_and_resolves_variants() {
        let chat = wire_model("openai", "gpt-5", true, Some("chat"));
        let disabled = wire_model("openai", "gpt-disabled", false, Some("chat"));
        let embedding = wire_model("openai", "embed-1", true, Some("embedding"));
        let default = wire_model("openai", "gpt-5", true, Some("chat"));

        let catalogue = ModelCatalogue::project(
            "/work".to_owned(),
            vec![chat, disabled, embedding],
            Some(default),
        )
        .unwrap();

        assert_eq!(catalogue.directory(), "/work");
        assert_eq!(catalogue.entries().len(), 1);
        let entry = catalogue.entries().next().unwrap();
        assert!(entry.metadata().is_default());

        let provider = ProviderId::new("openai").unwrap();
        let model = ModelId::new("gpt-5").unwrap();
        assert_eq!(
            catalogue.select(&provider, &model, Some("high")).unwrap(),
            ModelRef {
                id: "gpt-5".to_owned(),
                provider_id: "openai".to_owned(),
                variant: Some("high".to_owned()),
            }
        );
        assert_eq!(
            catalogue
                .select(&provider, &model, Some("missing"))
                .expect_err("missing variant")
                .diagnostic()
                .code(),
            "swallowtail.opencode.v2.model_unavailable"
        );
    }

    #[test]
    fn project_rejects_duplicate_models_invalid_variants_and_snapshot_drift() {
        // Duplicate (provider_id, id)
        let dup_a = wire_model("openai", "gpt-5", true, Some("chat"));
        let dup_b = wire_model("openai", "gpt-5", true, Some("chat"));
        assert_eq!(
            ModelCatalogue::project("/work".to_owned(), vec![dup_a, dup_b], None)
                .err()
                .expect("duplicate model")
                .diagnostic()
                .code(),
            "swallowtail.opencode.v2.malformed"
        );

        // Invalid variants: blank, control char, duplicate
        for bad in [
            vec![Variant {
                id: "   ".to_owned(),
            }],
            vec![Variant {
                id: "bad\nvariant".to_owned(),
            }],
            vec![
                Variant {
                    id: "dup".to_owned(),
                },
                Variant {
                    id: "dup".to_owned(),
                },
            ],
        ] {
            assert_eq!(
                variants(bad)
                    .expect_err("invalid variant")
                    .diagnostic()
                    .code(),
                "swallowtail.opencode.v2.malformed"
            );
        }

        // Default absent from list or with drifted variants -> model_snapshot_changed
        let listed = wire_model("openai", "gpt-5", true, Some("chat"));
        let mut drifted_default = wire_model("openai", "gpt-5", true, Some("chat"));
        drifted_default.variants.push(Variant {
            id: "extra".to_owned(),
        });
        assert_eq!(
            ModelCatalogue::project("/work".to_owned(), vec![listed], Some(drifted_default))
                .err()
                .expect("drifted default")
                .diagnostic()
                .code(),
            "swallowtail.opencode.v2.model_snapshot_changed"
        );
    }
}
