expected_no_counts = Counter(
    {
        "unverified_newer_allowed": 7,
        "structured_run": 13,
        "interactive_session": 2,
        "streaming_events": 1,
        "cancellation_or_interruption": 1,
        "usage_evidence": 11,
        "billed_cost_evidence": 8,
        "output_token_limit": 16,
        "reasoning_selection": 13,
        "structured_output": 16,
        "attachments": 15,
        "consumer_tool_exchange": 16,
        "permission_exchange": 14,
        "question_exchange": 14,
        "load_session": 13,
        "resume_session": 13,
        "provider_session_catalogue": 3,
        "provider_session_import": 3,
        "bounded_workspace_text_write": 15,
        "external_search": 16,
        "stream_reattachment": 1,
        "provider_managed_recovery": 16,
        "provider_session_archive": 12,
        "provider_session_restore": 12,
        "provider_session_delete": 10,
        "native_session_close": 14,
        "owned_remote_resource_cleanup": 9,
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
        "Yes": 117,
        "Caller-supplied": 12,
        "Not applicable": 146,
        "No": 284,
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
if len(no_cells) != 284 or len(no_cells) != len(set(no_cells)):
    raise SystemExit("provider solution No inventory must contain 284 unique cells")
