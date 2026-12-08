expected_no_counts = Counter(
    {
        "unverified_newer_allowed": 10,
        "structured_run": 15,
        "interactive_session": 1,
        "streaming_events": 1,
        "cancellation_or_interruption": 1,
        "usage_evidence": 12,
        "billed_cost_evidence": 7,
        "output_token_limit": 16,
        "reasoning_selection": 15,
        "structured_output": 16,
        "attachments": 14,
        "consumer_tool_exchange": 16,
        "permission_exchange": 14,
        "question_exchange": 14,
        "load_session": 14,
        "resume_session": 14,
        "provider_session_catalogue": 2,
        "provider_session_import": 2,
        "working_resource": 1,
        "bounded_workspace_text_write": 15,
        "external_search": 16,
        "stream_reattachment": 1,
        "provider_managed_recovery": 15,
        "provider_session_archive": 13,
        "provider_session_restore": 13,
        "provider_session_delete": 12,
        "native_session_close": 15,
        "owned_remote_resource_cleanup": 11,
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
        "Yes": 107,
        "Caller-supplied": 12,
        "Not applicable": 144,
        "No": 296,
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
if len(no_cells) != 296 or len(no_cells) != len(set(no_cells)):
    raise SystemExit("provider solution No inventory must contain 296 unique cells")
