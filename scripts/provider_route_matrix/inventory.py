expected_no_counts = Counter(
    {
        "unverified_newer_allowed": 7,
        "structured_run": 10,
        "interactive_session": 2,
        "usage_evidence": 10,
        "billed_cost_evidence": 10,
        "output_token_limit": 19,
        "reasoning_selection": 13,
        "structured_output": 20,
        "attachments": 17,
        "consumer_tool_exchange": 19,
        "permission_exchange": 16,
        "question_exchange": 15,
        "load_session": 15,
        "resume_session": 14,
        "provider_session_catalogue": 7,
        "provider_session_import": 7,
        "bounded_workspace_text_write": 15,
        "external_search": 20,
        "stream_reattachment": 2,
        "provider_managed_recovery": 18,
        "provider_session_archive": 12,
        "provider_session_restore": 12,
        "provider_session_delete": 11,
        "native_session_close": 18,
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
        "Yes": 184,
        "Caller-supplied": 10,
        "Not applicable": 177,
        "No": 318,
        "Session-negotiated": 2,
        "Partial": 2,
    }
):
    raise SystemExit(
        f"provider solution disposition counts changed: {dict(audited_value_counts)}"
    )
if actual_no_counts != expected_no_counts:
    raise SystemExit(
        f"provider solution No inventory changed: {dict(actual_no_counts)}"
    )
if len(no_cells) != 318 or len(no_cells) != len(set(no_cells)):
    raise SystemExit("provider solution No inventory must contain 318 unique cells")
