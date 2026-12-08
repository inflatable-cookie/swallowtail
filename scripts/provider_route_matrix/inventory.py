expected_no_counts = Counter(
    {
        "unverified_newer_allowed": 8,
        "structured_run": 13,
        "interactive_session": 3,
        "streaming_events": 1,
        "cancellation_or_interruption": 1,
        "usage_evidence": 11,
        "billed_cost_evidence": 9,
        "output_token_limit": 17,
        "reasoning_selection": 14,
        "structured_output": 18,
        "attachments": 17,
        "consumer_tool_exchange": 18,
        "permission_exchange": 16,
        "question_exchange": 16,
        "load_session": 15,
        "resume_session": 15,
        "provider_session_catalogue": 4,
        "provider_session_import": 4,
        "bounded_workspace_text_write": 15,
        "external_search": 18,
        "stream_reattachment": 2,
        "provider_managed_recovery": 18,
        "provider_session_archive": 12,
        "provider_session_restore": 12,
        "provider_session_delete": 10,
        "native_session_close": 16,
        "owned_remote_resource_cleanup": 8,
    }
)
actual_no_counts = Counter()
no_cells = []
matrix_columns = list(rows[0])
audited_columns = matrix_columns[
    matrix_columns.index("unverified_newer_allowed") : matrix_columns.index(
        "planned_connection_rollover"
    )
    + 1
]
for row in rows:
    for feature in audited_columns:
        if row[feature] == "No":
            actual_no_counts[feature] += 1
            no_cells.append((row["provider"], row["solution"], feature))
audited_value_counts = Counter(
    row[feature] for row in rows for feature in audited_columns
)
if audited_value_counts != Counter(
    {
        "Yes": 133,
        "Caller-supplied": 13,
        "Not applicable": 168,
        "No": 311,
        "Session-negotiated": 1,
        "Partial": 1,
    }
):
    raise SystemExit(
        f"provider solution disposition counts changed: {dict(audited_value_counts)}"
    )
if actual_no_counts != expected_no_counts:
    raise SystemExit(
        f"provider solution No inventory changed: {dict(actual_no_counts)}"
    )
if len(no_cells) != 311 or len(no_cells) != len(set(no_cells)):
    raise SystemExit("provider solution No inventory must contain 311 unique cells")
