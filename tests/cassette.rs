use base64::Engine as _;
use dekopon_gpt_image_provider::GptImage;
use dekopon_provider_sdk::provider::{Header, Response};
use dekopon_provider_sdk_testkit::{AssetConstraints, Harness};
use serde_json::{Value, json};
use std::os::unix::fs::FileExt;

type ReplayResult = Result<(), Box<dyn std::error::Error>>;

fn replay(name: &str, fixture: &str, input: Value) -> ReplayResult {
    let fixture: Value = serde_json::from_str(fixture)?;
    assert_eq!(fixture["version"], 1);
    let response = &fixture["response"];
    let run = Harness::<GptImage>::get(
        std::env::var_os("DEKOPON_PROVIDER_COMPONENT")
            .ok_or("DEKOPON_PROVIDER_COMPONENT must name the freshly built component")?,
    )
    .assets(AssetConstraints {
        attach: true,
        ..Default::default()
    })
    .http(dekopon_provider_sdk_testkit::HttpScript::new(
        "localhost",
        "POST",
        Response {
            status: response["status"]
                .as_u64()
                .ok_or("expected an unsigned integer at response.status")?
                .try_into()?,
            headers: vec![Header::text("content-type", "application/json")?],
            body: serde_json::to_vec(&response["body"]["json"])?,
        },
    ));
    let run = if name == "edit" {
        run.asset(
            1,
            "image/png",
            include_bytes!("fixtures/synthetic-image.png").to_vec(),
        )
        .asset(
            2,
            "image/png",
            include_bytes!("fixtures/synthetic-reference-2.png").to_vec(),
        )
    } else {
        run
    };
    let origin = run.origin().ok_or("missing HTTP script origin")?.to_owned();
    let output = run
        .settings(json!({"baseUrl": format!("{origin}/proxy/codex/")}))
        .call(&format!("gpt-image.{name}"), input)?;
    assert_eq!(output.status, 0, "{}", output.stderr);
    assert_eq!(output.http_calls.len(), 1);
    let sent = output
        .http_request
        .as_ref()
        .ok_or("no HTTP request captured")?;
    let request = &fixture["request"];
    assert_eq!(sent.method, request["method"]);
    let query = request["query"]
        .as_str()
        .map_or_else(String::new, |query| format!("?{query}"));
    assert_eq!(
        sent.uri,
        format!(
            "{origin}/proxy/codex{}{query}",
            request["path"]
                .as_str()
                .ok_or("expected a string at request.path")?
        )
    );
    assert_eq!(
        sent.body,
        request["body"]["text"]
            .as_str()
            .ok_or("expected a string at request.body.text")?
            .as_bytes()
    );
    for (name, value) in request["headers"]
        .as_object()
        .ok_or("expected an object at request.headers")?
    {
        let header = sent
            .headers
            .iter()
            .find(|header| header.name.eq_ignore_ascii_case(name))
            .ok_or_else(|| format!("missing request header {name}"))?;
        let expected = value
            .as_str()
            .ok_or_else(|| format!("expected a string at request.headers.{name}"))?;
        assert_eq!(header.value, expected.as_bytes());
    }
    assert!(
        !sent
            .headers
            .iter()
            .any(|header| header.name.eq_ignore_ascii_case("authorization"))
    );
    let length = sent
        .headers
        .iter()
        .find(|header| header.name.eq_ignore_ascii_case("content-length"))
        .ok_or("missing content-length header")?;
    assert_eq!(length.value, sent.body.len().to_string().as_bytes());
    let value: Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(value["image"]["generationId"], format!("synthetic-{name}"));
    assert_eq!(value["image"]["size"], "1x1");
    assert_eq!(
        value["image"]["bytes"],
        include_bytes!("fixtures/synthetic-output.png").len()
    );
    assert!(value.get("attachments").is_none());
    assert_eq!(output.assets.attached.len(), 1);
    let attached = &output.assets.attached[0];
    let file = output.assets.files[attached.descriptor as usize].file();
    assert_eq!(attached.content_type, "image/png");
    assert_eq!(serde_json::to_value(attached)?["encoding"], "base64");
    let encoded = response["body"]["json"]["data"][0]["b64_json"]
        .as_str()
        .ok_or("expected a string at response.body.json.data[0].b64_json")?;
    assert_eq!(attached.bytes, encoded.len() as u64);
    assert_eq!(file.metadata()?.len(), encoded.len() as u64);
    let mut bytes = vec![0; encoded.len()];
    file.read_exact_at(&mut bytes, 0)?;
    assert_eq!(bytes, encoded.as_bytes());
    assert_eq!(
        base64::engine::general_purpose::STANDARD.decode(&bytes)?,
        include_bytes!("fixtures/synthetic-output.png")
    );
    Ok(())
}

#[test]
fn authored_generation_cassette_replays_through_real_component() -> ReplayResult {
    replay(
        "generate",
        include_str!("cassettes/gpt-image/generate.json"),
        json!({"prompt":"a synthetic orange square"}),
    )
}

#[test]
fn authored_edit_cassette_streams_two_references_and_reads_output() -> ReplayResult {
    replay(
        "edit",
        include_str!("cassettes/gpt-image/edit.json"),
        json!({"prompt":"a synthetic orange square","images":["chat-asset:1","chat-asset:2"]}),
    )
}

#[test]
fn malformed_cassette_returns_json_error() {
    let error = replay("generate", "{", json!({})).unwrap_err();
    let cause = error
        .downcast_ref::<serde_json::Error>()
        .expect("fixture parse error");
    assert!(cause.is_eof());
    assert_eq!((cause.line(), cause.column()), (1, 1));
}
