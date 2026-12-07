use super::{respond_empty, respond_json};
use serde_json::{Value, json};
use std::net::TcpStream;
use std::sync::OnceLock;

const SCHEMA: &str = include_str!("../fixtures/opencode-http-2.4.5/selected-openapi.json");

pub(super) fn respond(stream: &mut TcpStream, target: &str, body: &str) {
    static OPENAPI: OnceLock<Value> = OnceLock::new();
    let schema =
        OPENAPI.get_or_init(|| serde_json::from_str(SCHEMA).expect("frozen schema parses"));
    let paths = &schema["paths"];
    let (route, _) = target
        .rsplit_once(' ')
        .expect("request has an HTTP version");
    let (operation, status, response) = match route {
        "GET /api/info" => (
            &paths["/api/info"]["get"],
            200,
            json!({"version":"2.4.5","pid":1,"urls":[],"paths":{"tmp":"/fixture/tmp"}}),
        ),
        "POST /api/session" => {
            let operation = &paths["/api/session"]["post"];
            let body: Value = serde_json::from_str(body).expect("create request is JSON");
            let request = &operation["requestBody"]["content"]["application/json"]["schema"];
            assert!(accepts_object_keys(request, &body));
            assert_eq!(body["location"], json!({"directory":"/fixture/workspace"}));
            (
                operation,
                200,
                json!({"data":{
                    "id":"ses_private","projectID":"fixture","cost":0,
                    "tokens":{"input":0,"output":0,"reasoning":0,"cache":{"read":0,"write":0}},
                    "time":{"created":1,"updated":1},"location":body["location"]
                }}),
            )
        }
        "POST /api/session/ses_private/prompt" | "POST /api/session/ses_private/generate" => {
            let (operation, text_key) = if route.ends_with("/generate") {
                (
                    &paths["/api/session/{sessionID}/generate"]["post"],
                    "prompt",
                )
            } else {
                (&paths["/api/session/{sessionID}/prompt"]["post"], "text")
            };
            let body: Value =
                serde_json::from_str(body).expect("candidate structured request is JSON");
            let request = &operation["requestBody"]["content"]["application/json"]["schema"];
            assert!(accepts_object_keys(
                request,
                &json!({(text_key):body[text_key]})
            ));
            assert_eq!(body["format"]["type"], "json_schema");
            assert_eq!(body["format"]["retryCount"], 0);
            assert!(!accepts_object_keys(request, &body));
            (
                operation,
                400,
                json!({"_tag":"InvalidRequestError","message":"Unknown request field","field":"format"}),
            )
        }
        "DELETE /api/session/ses_private" => (
            &paths["/api/session/{sessionID}"]["delete"],
            204,
            Value::Null,
        ),
        _ => panic!("unexpected v2 fixture request: {target}"),
    };
    assert!(operation["responses"].get(status.to_string()).is_some());
    if status == 204 {
        respond_empty(stream, status);
    } else {
        respond_json(stream, status, &response.to_string());
    }
}

// The proof exercises the top-level request shape. Nested test data is synthetic.
fn accepts_object_keys(schema: &Value, body: &Value) -> bool {
    let object = body.as_object().expect("fixture request is an object");
    let properties = schema["properties"]
        .as_object()
        .expect("object has properties");
    let required = schema["required"].as_array();
    required
        .into_iter()
        .flatten()
        .all(|key| object.contains_key(key.as_str().expect("required field name is a string")))
        && (schema["additionalProperties"] != false
            || object.keys().all(|key| properties.contains_key(key)))
}
