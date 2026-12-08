fn handle(
    mut stream: TcpStream,
    fixture: StreamFixture,
    requests: &Mutex<Vec<String>>,
    probes: &mut usize,
) {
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
    match fixture {
        StreamFixture::OpenCodeV2 => v2::respond(&mut stream, &target, &body),
        StreamFixture::OpenCodeV2Read(mode) => {
            if target == "GET /api/info HTTP/1.1" {
                *probes += 1;
            }
            v2::respond_read(
                &mut stream, &target, mode, *probes, history_traversed, authorization.as_deref(),
            );
        }
    }
}
