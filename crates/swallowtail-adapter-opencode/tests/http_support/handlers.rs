fn handle(mut stream: TcpStream, fixture: StreamFixture, state: HandleState, server_version: &str) {
    let HandleState {
        requests,
        aborted,
        callback_replies,
        health_requests,
        delete_gate,
        stop,
    } = state;
    stream
        .set_nonblocking(false)
        .expect("accepted fixture stream is blocking");
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .expect("read timeout sets");
    let Some((target, body, authorization)) = read_request(&mut stream) else {
        return;
    };
    let recorded = if body.is_empty() {
        target.clone()
    } else {
        format!("{target}\n{body}")
    };
    let history_traversed = {
        let mut requests = requests.lock().expect("fixture request lock poisoned");
        let history_traversed = fixture == StreamFixture::OpenCodeV2Read(v2::ReadFixture::SessionMovedAfterReplay)
            && requests.iter().any(|request| {
                request.starts_with("GET /api/session/ses_fixture/message?")
                    && request.contains("cursor=last-message")
            });
        requests.push(recorded);
        history_traversed
    };
    if fixture == StreamFixture::OpenCodeV2 {
        v2::respond(&mut stream, &target, &body);
        return;
    }
    if let StreamFixture::OpenCodeV2Read(mode) = fixture {
        let probes = if target == "GET /api/info HTTP/1.1" {
            health_requests.fetch_add(1, Ordering::SeqCst) + 1
        } else {
            health_requests.load(Ordering::SeqCst)
        };
        v2::respond_read(
            &mut stream, &target, mode, probes, history_traversed, authorization.as_deref(),
        );
        return;
    }
    let path = target
        .split_once(' ')
        .map_or(target.as_str(), |(_, target)| target);
    if path.starts_with("/global/health") {
        let health_request = health_requests.fetch_add(1, Ordering::SeqCst);
        let observed_version =
            if matches!(fixture, StreamFixture::DeleteHealthDrift) && health_request >= 2 {
                "1.18.5"
            } else {
                server_version
            };
        respond_json(
            &mut stream,
            200,
            &serde_json::json!({"healthy": true, "version": observed_version}).to_string(),
        );
    } else if path.starts_with("/provider") {
        let fixture: serde_json::Value =
            serde_json::from_str(HTTP_SUCCESS).expect("fixture parses");
        respond_json(
            &mut stream,
            200,
            &fixture[1]["response"]["body"].to_string(),
        );
    } else if target.starts_with("GET ") && path.starts_with("/session/status?") {
        if matches!(fixture, StreamFixture::ImportGated) {
            delete_gate.mark_dispatched_and_wait_for_release();
        }
        respond_json(
            &mut stream,
            200,
            &serde_json::json!({
                "ses_fixture": {"type": if matches!(fixture, StreamFixture::ReconciliationActive | StreamFixture::WaitForAbort) {"busy"} else {"idle"}},
                "ses_child": {"type":"idle"},
                "ses_busy": {"type":"busy"}
            }).to_string(),
        );
    } else if target.starts_with("GET ") && path.starts_with("/session?") {
        let directory = std::env::temp_dir().to_string_lossy().into_owned();
        let start = path.split(['?', '&']).find_map(|part| part.strip_prefix("start=")).and_then(|value| value.parse::<u32>().ok()).unwrap_or(0);
        let sessions = match start {
            0 => serde_json::json!([
                {"id":"ses_fixture","directory":directory,"title":"Fixture session","version":server_version,"time":{"created":1,"updated":4}},
                {"id":"ses_child","directory":directory,"parentID":"ses_fixture","title":"Child session","version":server_version,"time":{"created":2,"updated":3}}
            ]),
            2 => serde_json::json!([
                {"id":"ses_busy","directory":directory,"title":"Busy session","version":server_version,"time":{"created":2,"updated":2}}
            ]),
            _ => serde_json::json!([]),
        };
        respond_json(&mut stream, 200, &sessions.to_string());
    } else if target.starts_with("POST ") && path.starts_with("/session?") {
        let fixture: serde_json::Value =
            serde_json::from_str(HTTP_SUCCESS).expect("fixture parses");
        let mut body = fixture[2]["response"]["body"].clone();
        body["version"] = serde_json::Value::String(server_version.to_owned());
        respond_json(&mut stream, 200, &body.to_string());
    } else if target.starts_with("GET ") && path.starts_with("/session/ses_fixture/message?") {
        if matches!(fixture, StreamFixture::RepeatedCursor) {
            // A repeated pagination cursor must be rejected instead of looping.
            respond_json_with_cursor(
                &mut stream,
                &message_page(&[("msg_3", "Later question."), ("msg_4", "Later answer.")])
                    .to_string(),
                "cursor-older",
            );
        } else if path.contains("before=") {
            if matches!(fixture, StreamFixture::HoldHistoryPage) {
                delete_gate.mark_dispatched_and_wait_for_release();
                return;
            }
            respond_json(
                &mut stream,
                200,
                &message_page(&[("msg_1", "Earlier question."), ("msg_2", "Earlier answer.")])
                    .to_string(),
            );
        } else {
            respond_json_with_cursor(
                &mut stream,
                &message_page(&[("msg_3", "Later question."), ("msg_4", "Later answer.")])
                    .to_string(),
                "cursor-older",
            );
        }
    } else if target.starts_with("GET ") && path.starts_with("/session/ses_fixture?") {
        let directory = std::env::temp_dir().to_string_lossy().into_owned();
        let title = if matches!(fixture, StreamFixture::ImportTitleDrift) {
            "Changed fixture session"
        } else {
            "Fixture session"
        };
        respond_json(
            &mut stream,
            200,
            &serde_json::json!({"id":"ses_fixture","directory":directory,"title":title,"version":server_version,"time":{"created":1,"updated":4}}).to_string(),
        );
    } else if target.starts_with("DELETE ") && path.starts_with("/session/") {
        match fixture {
            StreamFixture::DeleteMissing => respond_json(
                &mut stream,
                404,
                r#"{"error":"private missing-target detail"}"#,
            ),
            StreamFixture::DeleteUnauthorized => respond_json(
                &mut stream,
                401,
                r#"{"error":"private authorization detail"}"#,
            ),
            StreamFixture::DeleteServerError => {
                respond_json(&mut stream, 500, r#"{"error":"private server detail"}"#)
            }
            StreamFixture::DeleteMalformedSuccess => respond_json(&mut stream, 200, "false"),
            StreamFixture::DeleteDisconnect => {}
            StreamFixture::DeleteGated => {
                delete_gate.mark_dispatched_and_wait_for_release();
                respond_json(&mut stream, 200, "true");
            }
            StreamFixture::DeleteHealthDrift => respond_json(&mut stream, 200, "true"),
            _ => respond_json(&mut stream, 200, "true"),
        }
    } else if path.contains("/prompt_async?") {
        if matches!(
            fixture,
            StreamFixture::HoldPromptAndAbort | StreamFixture::HoldPromptAbortAndMalformedSse
        ) {
            while !stop.load(Ordering::SeqCst) {
                thread::sleep(Duration::from_millis(5));
            }
            return;
        }
        respond_empty(&mut stream, 204);
    } else if path.starts_with("/permission/per_fixture/reply?")
        || path.starts_with("/question/que_fixture/reply?")
        || path.starts_with("/question/que_fixture/reject?")
    {
        if matches!(
            fixture,
            StreamFixture::GatedCallbackReply
                | StreamFixture::GatedCallbackCompletion
                | StreamFixture::GatedCallbackDisconnect
        ) {
            delete_gate.mark_dispatched_and_wait_for_release();
        }
        respond_json(&mut stream, 200, "true");
        flush_fixture(&mut stream);
        callback_replies.fetch_add(1, Ordering::SeqCst);
    } else if path.contains("/abort?") {
        aborted.store(true, Ordering::SeqCst);
        if matches!(
            fixture,
            StreamFixture::HoldPromptAndAbort | StreamFixture::HoldPromptAbortAndMalformedSse
        ) {
            while !stop.load(Ordering::SeqCst) {
                thread::sleep(Duration::from_millis(5));
            }
            return;
        }
        respond_json(&mut stream, 200, "true");
    } else if path.starts_with("/event?") {
        respond_sse(
            &mut stream,
            fixture,
            &aborted,
            &callback_replies,
            &delete_gate,
            &stop,
        );
    } else {
        respond_json(&mut stream, 404, r#"{"error":"private fixture payload"}"#);
    }
}
