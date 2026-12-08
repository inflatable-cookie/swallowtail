use crate::http_support::{FixtureServer, StreamFixture};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;
use swallowtail_transport_http::{HttpRequest, HttpResponse, HttpTransport, Method};

const IDENTITY: &str = include_str!("fixtures/opencode-http-2.4.5/identity.json");
const INVENTORY: &[u8] = include_bytes!("fixtures/opencode-http-2.4.5/shipped-tree.tsv");
const SCHEMA: &[u8] = include_bytes!("fixtures/opencode-http-2.4.5/selected-openapi.json");
const READ_SCHEMA: &[u8] = include_bytes!("fixtures/opencode-http-2.4.5/read-openapi.json");
const INTERACTIVE_SCHEMA: &[u8] =
    include_bytes!("fixtures/opencode-http-2.4.5/interactive-openapi.json");

#[test]
fn opencode_v2_frozen_inputs_match_artifact_identity() {
    let identity: Value = serde_json::from_str(IDENTITY).expect("identity parses");
    assert_eq!(identity["version"], "2.4.5");
    assert_eq!(
        hex::encode(Sha256::digest(INVENTORY)),
        identity["archive_tree_sha256"].as_str().unwrap()
    );
    assert_eq!(
        hex::encode(Sha256::digest(SCHEMA)),
        identity["openapi"]["selected_sha256"].as_str().unwrap()
    );
    assert_eq!(
        hex::encode(Sha256::digest(READ_SCHEMA)),
        identity["openapi"]["read_sha256"].as_str().unwrap()
    );
    assert_eq!(
        hex::encode(Sha256::digest(INTERACTIVE_SCHEMA)),
        identity["openapi"]["interactive_sha256"].as_str().unwrap()
    );
}

#[test]
fn opencode_v2_246_delta_preserves_the_selected_operations() {
    let identity: Value =
        serde_json::from_str(include_str!("fixtures/opencode-http-2.4.6/identity.json"))
            .expect("identity parses");
    let inventory = include_bytes!("fixtures/opencode-http-2.4.6/shipped-tree.tsv");
    let delta = include_bytes!("fixtures/opencode-http-2.4.6/artifact-delta.json");
    assert_eq!(identity["version"], "2.4.6");
    assert_eq!(
        hex::encode(Sha256::digest(inventory)),
        identity["archive_tree_sha256"].as_str().unwrap()
    );
    assert_eq!(
        hex::encode(Sha256::digest(delta)),
        identity["artifact_delta_sha256"].as_str().unwrap()
    );
    let delta: Value = serde_json::from_slice(delta).expect("artifact delta parses");
    let openapi = &delta["openapi"];
    assert_eq!(
        openapi["selected_paths"],
        json!({"added": [], "changed": [], "removed": []})
    );
    assert_eq!(
        openapi["selected_schemas"],
        json!({
            "added": [],
            "changed": ["Config.InfoEncoded", "Model.Info"],
            "removed": ["Model.Speed"]
        })
    );
    assert_eq!(
        openapi["selected_request_keys"],
        json!({
            "generate": ["prompt"],
            "prompt": ["agents", "delivery", "files", "id", "metadata", "resume", "skills", "text"]
        })
    );
}

#[test]
fn opencode_v2_private_session_closes_after_structured_request_is_refused() {
    for (operation, text_key) in [("prompt", "text"), ("generate", "prompt")] {
        let mut server = FixtureServer::start(StreamFixture::OpenCodeV2);
        let info = exchange(&server, Method::Get, "/api/info", None);
        assert_eq!(info.status, 200);
        assert_eq!(json_body(&info)["version"], "2.4.5");

        let created = exchange(
            &server,
            Method::Post,
            "/api/session",
            Some(json!({"location":{"directory":"/fixture/workspace"}})),
        );
        assert_eq!(created.status, 200);
        let session = json_body(&created);
        let session_id = session["data"]["id"]
            .as_str()
            .expect("created session identity");
        assert_eq!(session_id, "ses_private");
        assert_eq!(
            session["data"]["location"]["directory"],
            "/fixture/workspace"
        );

        let session_path = format!("/api/session/{session_id}");
        let candidate = exchange(
            &server,
            Method::Post,
            &format!("{session_path}/{operation}"),
            Some(json!({
                (text_key):"Return one fixture answer.",
                "format":{"type":"json_schema","schema":{"type":"object"},"retryCount":0}
            })),
        );
        let closed = exchange(&server, Method::Delete, &session_path, None);
        server.shutdown();

        assert_eq!(candidate.status, 400);
        assert_eq!(json_body(&candidate)["_tag"], "InvalidRequestError");
        assert_eq!(json_body(&candidate)["field"], "format");
        assert_eq!(closed.status, 204);
        assert!(closed.body.is_empty());
        let requests = server.requests();
        let request_lines: Vec<_> = requests
            .iter()
            .map(|request| {
                let line = request.lines().next().expect("fixture logs a request line");
                line.rsplit_once(' ')
                    .expect("request has an HTTP version")
                    .0
            })
            .collect();
        assert_eq!(
            request_lines,
            [
                "GET /api/info",
                "POST /api/session",
                &format!("POST {session_path}/{operation}"),
                &format!("DELETE {session_path}"),
            ],
            "the proof neither retries the prompt nor closes the attached server"
        );
    }
}

fn exchange(
    server: &FixtureServer,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> HttpResponse {
    let mut request = HttpRequest::new(method, path).with_transfer_timeout(Duration::from_secs(5));
    if let Some(body) = body {
        request = request
            .with_header("content-type", "application/json")
            .with_body(body.to_string().into_bytes());
    }
    HttpTransport::new()
        .execute_blocking(
            server.endpoint(),
            request,
            &Arc::new(AtomicBool::new(false)),
        )
        .expect("loopback v2 exchange completes")
}

fn json_body(response: &HttpResponse) -> Value {
    serde_json::from_slice(&response.body).expect("fixture response is JSON")
}
