use super::{Attachment, Location, ReadControl, get, malformed};
use crate::failure::failure;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use swallowtail_core::{
    IntegrationFamilyId, ModelCatalogEntry, ModelCatalogObservations, ModelId, ModelMetadata,
    ModelTokenLimits, PreflightPlan, ProviderId,
};
use swallowtail_runtime::{HostServices, RuntimeFailure, ScopeId, WorkingResourceRef};

pub(crate) struct ModelCatalogue {
    models: BTreeMap<(String, String), Model>,
}

struct Model {
    entry: ModelCatalogEntry,
    variants: BTreeSet<String>,
}

#[derive(Deserialize, Serialize)]
pub(crate) struct ModelRef {
    id: String,
    #[serde(rename = "providerID")]
    provider_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    variant: Option<String>,
}

impl ModelCatalogue {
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
                let directory = read.directory()?;
                let (catalogue, _) = read
                    .get::<Located<Vec<WireModel>>>(
                        get("/api/model")
                            .with_query("location[directory]", directory)
                            .with_query("types", "chat"),
                    )
                    .await?;
                catalogue.location.check(directory)?;
                let (default, _) = read
                    .get::<Located<Option<WireModel>>>(
                        get("/api/model/default").with_query("location[directory]", directory),
                    )
                    .await?;
                default.location.check(directory)?;
                ModelCatalogue::project(catalogue.data, default.data)
            })
            .await?;
        Ok(catalogue)
    }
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
    fn project(rows: Vec<WireModel>, default: Option<WireModel>) -> Result<Self, RuntimeFailure> {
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
        Ok(Self { models })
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
