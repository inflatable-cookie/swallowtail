use swallowtail_adapter_acp::{AcpDriver, AcpMcpPlacement, GOOSE};

#[test]
fn sse_mcp_is_refused_before_session_new() {
    const CANARY_URL: &str = "http://127.0.0.1:9/mcp/g06-036-redaction-canary";
    let remote = AcpMcpPlacement::sse(
        GOOSE.http_mcp_server_name().expect("reserved name"),
        CANARY_URL,
        vec![(
            "Authorization".to_owned(),
            "Bearer g06-036-redaction-canary".to_owned(),
        )],
    );
    let error = match AcpDriver::new(
        &GOOSE,
        swallowtail_runtime::EnvironmentRef::new("goose.fixture.isolated")
            .expect("valid environment"),
    )
    .with_http_mcp_placement(remote)
    {
        Err(error) => error,
        Ok(_) => panic!("sse must refuse"),
    };
    assert_eq!(
        error.diagnostic().code(),
        "swallowtail.goose.acp.mcp_sse_unsupported"
    );
    assert!(!error.diagnostic().message().contains(CANARY_URL));
    assert!(!format!("{error:?}").contains("g06-036-redaction-canary"));
}
