expected_no_counts = Counter(
    {
        "unverified_newer_allowed": 8,
        "structured_run": 9,
        "interactive_session": 4,
        "realtime_media_session": 1,
        "usage_evidence": 10,
        "billed_cost_evidence": 11,
        "output_token_limit": 20,
        "reasoning_selection": 13,
        "structured_output": 21,
        "attachments": 20,
        "consumer_tool_exchange": 22,
        "permission_exchange": 20,
        "question_exchange": 19,
        "load_session": 18,
        "resume_session": 18,
        "provider_session_catalogue": 7,
        "provider_session_import": 7,
        "bounded_workspace_text_write": 15,
        "external_search": 23,
        "retained_background_execution": 2,
        "stream_reattachment": 2,
        "provider_managed_recovery": 20,
        "provider_session_archive": 13,
        "provider_session_restore": 13,
        "provider_session_delete": 11,
        "native_session_close": 22,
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
        "Yes": 217,
        "No": 358,
        "Not applicable": 237,
        "Partial": 1,
        "Caller-supplied": 10,
        "Session-negotiated": 2,
    }
):
    raise SystemExit(
        f"provider solution disposition counts changed: {dict(audited_value_counts)}"
    )
if actual_no_counts != expected_no_counts:
    raise SystemExit(
        f"provider solution No inventory changed: {dict(actual_no_counts)}"
    )
if len(no_cells) != 358 or len(no_cells) != len(set(no_cells)):
    raise SystemExit("provider solution No inventory must contain 358 unique cells")
