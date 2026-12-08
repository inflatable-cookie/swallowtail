structured = Counter(row["structured_run"] for row in rows)
if structured != Counter({"Yes": 11, "No": 10}):
    raise SystemExit(
        f"provider solution structured_run dispositions changed: {dict(structured)}"
    )
for row in rows:
    if row["structured_run"] == "Yes" and row["prepared_facade"] != "Yes":
        raise SystemExit(
            f"structured solution lacks a prepared facade: {row['solution']}"
        )

structured_by_route = {
    row["route_id"]: row["structured_run"]
    for row in rows
}
if structured_by_route.get("gemini.live") != "No":
    raise SystemExit("Gemini Live must remain structured No")
for route in [
    "kimi-code.acp + kimi-code.headless",
    "kimi-code.local-server",
]:
    if structured_by_route.get(route) != "Yes":
        raise SystemExit(f"Kimi structured solution is not realized: {route}")

permission_by_route = {
    row["route_id"]: row["permission_exchange"]
    for row in rows
}
if permission_by_route.get("claude-agent.acp") != "Yes":
    raise SystemExit("Claude Agent consumer-mediated permission exchange is not realized")

question_by_route = {
    row["route_id"]: row["question_exchange"]
    for row in rows
}
for route in ["pi.rpc", "kimi-code.local-server", "codex.app-server; codex.exec", "opencode.http"]:
    if question_by_route.get(route) != "Yes":
        raise SystemExit(f"typed question exchange is not realized: {route}")

attachments_by_route = {
    row["route_id"]: row["attachments"]
    for row in rows
}
if attachments_by_route.get("pi.rpc") != "Yes":
    raise SystemExit("Pi RPC attachment input is not realized")

chat = next(row for row in rows if row["route_id"] == "openai-compatible.chat")
for feature, expected in {
    "structured_run": "Yes",
    "streaming_events": "Yes",
    "output_token_limit": "Yes",
    "cancellation_or_interruption": "Yes",
    "model_catalog": "Partial",
    "interactive_session": "Not applicable",
    "owned_runtime_lifecycle": "Not applicable",
    "prepared_facade": "Yes",
}.items():
    if chat[feature] != expected:
        raise SystemExit(f"compatible chat {feature} must be {expected}")
