"""Feature-matrix column ownership and allowed cell vocabulary."""

from __future__ import annotations

from collections.abc import Mapping, Sequence

FEATURE_METADATA_HEADERS = (
    "provider",
    "solution",
    "route_id",
    "adapter_crate",
    "driver_id",
    "execution_layer",
    "runtime_posture",
    "runtime_ownership",
    "transport",
    "access_posture",
    "version_axis",
    "guaranteed_version_posture",
    "unverified_newer_allowed",
)
CLASSIFICATION_COLUMNS = ("cross_kind", "cross_ref")
METADATA_VALUE_OPTIONS: Mapping[str, frozenset[str]] = {
    "unverified_newer_allowed": frozenset({"Yes", "No", "Not applicable"}),
}

BASE_FEATURE_VALUES = frozenset({"Yes", "No", "Not applicable", "Withheld"})
FEATURE_VALUE_ADDITIONS: Mapping[str, frozenset[str]] = {
    "model_catalog": frozenset({"Caller-supplied", "Session-negotiated", "Partial"}),
    "cancellation_or_interruption": frozenset({"Partial"}),
    "provider_managed_recovery": frozenset({"Partial"}),
    "pre_session_model_catalogue": frozenset({"Partial"}),
}
EXACT_FEATURE_VALUES: Mapping[str, frozenset[str]] = {
    "persistent_session_posture": frozenset(
        {
            "App-server supported; exec not applicable",
            "In-process session map; not durable across restart; no public load resume or lifecycle management",
            "Not applicable",
            "Opt-in provider-retained; default disabled",
            "Provider-owned durable local session preserved; load-with-replay and replay-free resume under exact host-leased cwd",
            "Provider-owned durable local session preserved; no public load resume or lifecycle management",
            "Supported",
            "Withheld",
        }
    ),
}
UNAVAILABLE_FEATURE_VALUES = frozenset({"No", "Withheld"})


class FeatureMatrixSchemaError(ValueError):
    """The feature matrix does not match its declared column/value schema."""


def feature_columns(headers: Sequence[str]) -> list[str]:
    if len(headers) != len(set(headers)):
        raise FeatureMatrixSchemaError(
            "provider solution feature matrix has duplicate headers"
        )
    if tuple(headers[: len(FEATURE_METADATA_HEADERS)]) != FEATURE_METADATA_HEADERS:
        raise FeatureMatrixSchemaError(
            "provider solution feature metadata headers changed"
        )
    try:
        first_cross = headers.index(CLASSIFICATION_COLUMNS[0])
        second_cross = headers.index(CLASSIFICATION_COLUMNS[1])
        notes = headers.index("notes")
    except ValueError as error:
        raise FeatureMatrixSchemaError(
            f"missing classification or notes column: {error}"
        ) from error
    if second_cross != first_cross + 1 or notes != second_cross + 1:
        raise FeatureMatrixSchemaError(
            "cross_kind and cross_ref must be adjacent immediately before notes"
        )
    if notes != len(headers) - 1:
        raise FeatureMatrixSchemaError(
            "provider solution feature matrix must end with notes"
        )
    features = list(headers[len(FEATURE_METADATA_HEADERS) : first_cross])
    if not features:
        raise FeatureMatrixSchemaError(
            "provider solution feature matrix has no feature columns"
        )
    if len(features) != len(set(features)):
        raise FeatureMatrixSchemaError(
            "provider solution feature matrix has duplicate features"
        )
    return features


def allowed_values(feature: str) -> frozenset[str]:
    exact_values = EXACT_FEATURE_VALUES.get(feature)
    if exact_values is not None:
        return exact_values
    return BASE_FEATURE_VALUES | FEATURE_VALUE_ADDITIONS.get(feature, frozenset())


def validate_feature_values(
    rows: Sequence[Mapping[str, str]], features: Sequence[str]
) -> None:
    for row in rows:
        route = row.get("route_id") or "<unknown route>"
        for column, allowed in METADATA_VALUE_OPTIONS.items():
            value = row.get(column)
            if value not in allowed:
                raise FeatureMatrixSchemaError(
                    f"{route} {column} has invalid metadata value {value!r}"
                )
        for feature in features:
            value = row.get(feature)
            if value is None:
                raise FeatureMatrixSchemaError(
                    f"{route} is missing feature column {feature}"
                )
            if value not in allowed_values(feature):
                raise FeatureMatrixSchemaError(
                    f"{route} {feature} has invalid feature value {value!r}"
                )
