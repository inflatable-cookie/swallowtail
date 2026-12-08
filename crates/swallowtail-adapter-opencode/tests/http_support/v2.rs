use super::{respond_empty, respond_json};
use serde_json::{Value, json};
use std::net::TcpStream;
use std::sync::OnceLock;

const SCHEMA: &str = include_str!("../fixtures/opencode-http-2.4.5/selected-openapi.json");

fn selected_schema() -> &'static Value {
    static OPENAPI: OnceLock<Value> = OnceLock::new();
    OPENAPI.get_or_init(|| serde_json::from_str(SCHEMA).expect("frozen schema parses"))
}

pub(super) fn respond(stream: &mut TcpStream, target: &str, body: &str) {
    let paths = &selected_schema()["paths"];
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

const READ_SCHEMA: &str = include_str!("../fixtures/opencode-http-2.4.5/read-openapi.json");

#[derive(Clone, Copy, Eq, PartialEq)]
#[allow(
    dead_code,
    reason = "the private client test target drives these scenarios"
)]
pub(crate) enum ReadFixture {
    Normal,
    VersionDrift(&'static str),
    WrongLocation,
    ChangedTitle,
    ChangedUpdateTime,
    ChangedSessionId,
    SessionMovedAfterReplay,
    ForeignReplayLocation,
    ForeignPreviousReplayLocation,
    ActiveImport,
    RepeatMessageCursor,
    EmptyMessagePageWithCursor,
    ReplayItemLimit,
    ModelSnapshotDrift,
    RequireBasic,
}

pub(super) fn respond_read(
    stream: &mut TcpStream,
    target: &str,
    mode: ReadFixture,
    probes: usize,
    history_traversed: bool,
    authorization: Option<&str>,
) {
    static OPENAPI: OnceLock<Value> = OnceLock::new();
    let schema =
        OPENAPI.get_or_init(|| serde_json::from_str(READ_SCHEMA).expect("read schema parses"));
    let url = target
        .strip_prefix("GET ")
        .and_then(|target| target.strip_suffix(" HTTP/1.1"))
        .expect("v2 reads only issue GETs");
    if mode == ReadFixture::RequireBasic && authorization != Some("Basic b3BlbmNvZGU6Zml4dHVyZQ==")
    {
        respond_json(
            stream,
            401,
            r#"{"_tag":"UnauthorizedError","message":"fixture authentication required"}"#,
        );
        return;
    }
    let url = url::Url::parse(&format!("http://fixture{url}")).expect("valid read target");
    let query = url
        .query_pairs()
        .collect::<std::collections::BTreeMap<_, _>>();
    let directory = "/fixture/workspace";
    let location = json!({"directory": directory});
    if url.path() == "/api/plugin" {
        respond_json(
            stream,
            200,
            &json!({
                "location": location,
                "data": [{"state": {"status": "active"}}]
            })
            .to_string(),
        );
        return;
    }
    let (path, data) = match url.path() {
        "/api/info" => {
            let version = match mode {
                ReadFixture::VersionDrift(version) if probes > 1 => version,
                _ => "2.4.5",
            };
            let response = json!({
                "version":version, "pid":1, "urls":["https://unused.invalid/"],
                "paths":{"tmp":"/not/the/resource"}, "capabilities":{"persistentPty":true}
            });
            ("/api/info", response)
        }
        "/api/model" | "/api/model/default" => {
            assert!(
                query
                    .get("location[directory]")
                    .is_none_or(|value| value == directory)
            );
            let mut model = json!({
                "id":"fixture-model","modelID":"upstream-model","providerID":"fixture","name":"Fixture",
                "type":"chat","enabled":true,"capabilities":{"tools":true,"input":["text"],"output":["text"]},
                "limit":{"context":1000,"input":900,"output":100},
                "time":{"released":1},"cost":[{"input":0,"output":0,"cache":{"read":0,"write":0}}],
                "status":"active","variants":[{"id":"deep-review"}]
            });
            if url.path() == "/api/model" {
                assert_eq!(query.get("types").unwrap(), "chat");
                let mut disabled = model.clone();
                disabled["id"] = json!("disabled-model");
                disabled["enabled"] = json!(false);
                let mut other_type = model.clone();
                other_type["id"] = json!("image-model");
                other_type["type"] = json!("image");
                (
                    "/api/model",
                    json!({"location":location,"data":[model,disabled,other_type]}),
                )
            } else {
                if mode == ReadFixture::ModelSnapshotDrift {
                    model["variants"] = json!([{"id":"new-mode"}]);
                }
                (
                    "/api/model/default",
                    json!({"location":location,"data":model}),
                )
            }
        }
        "/api/session" => {
            if let Some(cursor) = query.get("cursor") {
                assert_eq!(cursor, "catalogue+opaque/=");
                assert!(!query.contains_key("directory") && !query.contains_key("order"));
                ("/api/session", json!({"data":[],"cursor":{}}))
            } else {
                assert_eq!(query.get("directory").unwrap(), directory);
                assert_eq!(query.get("order").unwrap(), "desc");
                let mut row = session(location, "Fixture title");
                if mode == ReadFixture::WrongLocation {
                    row["location"]["directory"] = json!("/other/private/workspace");
                }
                (
                    "/api/session",
                    json!({"data":[row],"cursor":{"next":"catalogue+opaque/="}}),
                )
            }
        }
        "/api/session/active" => (
            "/api/session/active",
            json!({"data":if mode == ReadFixture::ActiveImport && probes >= 3 {
                json!({"ses_fixture":{"type":"running"}})
            } else {
                json!({})
            }}),
        ),
        "/api/session/ses_fixture" => {
            let mut row = session(location, "Fixture title");
            match mode {
                ReadFixture::ChangedTitle => row["title"] = json!("Changed title"),
                ReadFixture::ChangedUpdateTime => row["time"]["updated"] = json!(3),
                ReadFixture::ChangedSessionId if probes > 3 => row["id"] = json!("ses_other"),
                ReadFixture::SessionMovedAfterReplay if history_traversed => {
                    row["location"]["directory"] = json!("/other/private/workspace");
                }
                _ => {}
            }
            ("/api/session/{sessionID}", json!({"data":row}))
        }
        "/api/session/ses_fixture/message" => {
            assert!(
                !query.contains_key("type"),
                "all message types must stay in scope"
            );
            let cursor = query.get("cursor").map(std::borrow::Cow::as_ref);
            if cursor.is_some() {
                assert!(!query.contains_key("order"));
            } else {
                assert_eq!(query.get("order").unwrap(), "desc");
            }
            let mut data = match cursor {
                None => json!({
                    "data":[
                        {"type":"idle","id":"msg_3","time":{"created":3},"outcome":"succeeded"},
                        {"type":"assistant","id":"msg_2","time":{"created":2},"agent":"build",
                         "model":{"id":"fixture-model","providerID":"fixture","variant":"deep-review"},
                         "content":[{"type":"reasoning","text":"Consider options"},
                            {"type":"text","text":"Answer"},
                            {"type":"tool","id":"call","name":"fixture","time":{"created":2},
                             "state":{"status":"completed","input":{},
                                      "content":[{"type":"file","mime":"image/png","uri":"fixture:private-tool-file"}]}}]}
                    ],
                    "cursor":{"next":"message+opaque/="}
                }),
                Some("message+opaque/=") => json!({
                    "data":[{"type":"user","id":"msg_1","time":{"created":1},"text":"Question",
                        "files":[{"source":{"type":"inline"},"mime":"image/png","data":"cHJpdmF0ZQ=="}]}],
                    "cursor":{"next":if mode == ReadFixture::RepeatMessageCursor {
                        "message+opaque/="
                    } else {
                        "last-message"
                    }}
                }),
                Some("last-message") if mode == ReadFixture::EmptyMessagePageWithCursor => {
                    json!({"data":[],"cursor":{"next":"invalid-empty-continuation"}})
                }
                Some("last-message" | "invalid-empty-continuation") => {
                    json!({"data":[],"cursor":{}})
                }
                _ => panic!("unexpected message cursor"),
            };
            if cursor.is_none() && mode == ReadFixture::ReplayItemLimit {
                data["data"][1]["content"] =
                    json!(vec![json!({"type":"text","text":"bounded"}); 4097]);
            }
            if cursor.is_none() {
                let locations = match mode {
                    ReadFixture::ForeignReplayLocation => {
                        Some(("/other/private/workspace", directory))
                    }
                    ReadFixture::ForeignPreviousReplayLocation => {
                        Some((directory, "/other/private/workspace"))
                    }
                    _ => None,
                };
                if let Some((current, previous)) = locations {
                    data["data"][0] = json!({
                        "id":"msg_3","type":"location-switched","time":{"created":3},
                        "location":{"directory":current},
                        "previous":{"location":{"directory":previous}}
                    });
                }
            }
            ("/api/session/{sessionID}/message", data)
        }
        _ => panic!("unexpected v2 read fixture route"),
    };
    let schema = if path == "/api/info" {
        selected_schema()
    } else {
        schema
    };
    let operation = &schema["paths"][path]["get"];
    for key in query.keys() {
        let name = if key == "location[directory]" {
            "location"
        } else {
            key.as_ref()
        };
        assert!(
            operation["parameters"]
                .as_array()
                .unwrap()
                .iter()
                .any(|param| param["name"] == name)
        );
    }
    let response = &operation["responses"]["200"]["content"]["application/json"]["schema"];
    assert!(
        matches_schema(schema, response, &data),
        "v2 fixture response for {path} matches frozen schema"
    );
    respond_json(stream, 200, &data.to_string());
}

fn session(location: Value, title: &str) -> Value {
    json!({
        "id":"ses_fixture","projectID":"fixture","location":location,"title":title,
        "time":{"created":1,"updated":2},"cost":0,
        "tokens":{"input":0,"output":0,"reasoning":0,"cache":{"read":0,"write":0}}
    })
}

// The fake checks the object structure and tagged unions used by its authored
// responses. The pinned document remains the authority for other constraints.
fn matches_schema(document: &Value, schema: &Value, data: &Value) -> bool {
    if let Some(reference) = schema["$ref"].as_str() {
        return matches_schema(
            document,
            document
                .pointer(&reference[1..])
                .expect("local reference resolves"),
            data,
        );
    }
    if let Some(alternatives) = schema["anyOf"].as_array() {
        return alternatives
            .iter()
            .any(|alternative| matches_schema(document, alternative, data));
    }
    if let Some(variants) = schema["enum"].as_array()
        && !variants.contains(data)
    {
        return false;
    }
    match schema["type"].as_str() {
        Some("object") => data.as_object().is_some_and(|object| {
            if let Some(required) = schema["required"].as_array()
                && required
                    .iter()
                    .any(|key| !object.contains_key(key.as_str().unwrap()))
            {
                return false;
            }
            object.iter().all(|(key, value)| {
                if let Some(field) = schema["properties"].get(key) {
                    matches_schema(document, field, value)
                } else if let Some(constrained) = schema["patternProperties"]["^ses"]
                    .as_object()
                    .filter(|_| key.starts_with("ses"))
                {
                    matches_schema(document, &Value::Object(constrained.clone()), value)
                } else {
                    schema["additionalProperties"] != false
                }
            })
        }),
        Some("array") => data.as_array().is_some_and(|items| {
            items
                .iter()
                .all(|item| matches_schema(document, &schema["items"], item))
        }),
        Some("string") => data.is_string(),
        Some("number" | "integer") => data.is_number(),
        Some("boolean") => data.is_boolean(),
        Some("null") => data.is_null(),
        None => true,
        Some(_) => false,
    }
}
