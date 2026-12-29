//! GPT Image generation and editing through broker-owned asset handles.
//!
//! One invocation is one fixed POST, with no retry and no guest-visible credential.
//! Inputs are streamed by the host; the response is borrowed and attached out of band.

use crate::error::ProviderError;
use dekopon_provider_sdk::asset;
use dekopon_provider_sdk::provider::endpoint::Base;
use dekopon_provider_sdk::provider::{
    self, Assets, Capability, Header, Http, Proposal, Provider, Response, Settings, Stdout,
    StreamedRequest, Usage,
};
use dekopon_provider_sdk::{EffectKind, RiskLevel};
use serde_json::Value;
use std::io::Write;

mod b64;
mod commands;
mod error;
mod input;
#[cfg(test)]
mod probe;
mod response;
mod wire;

#[cfg(test)]
const GENERATE: &str = "gpt-image.generate";
#[cfg(test)]
const EDIT: &str = "gpt-image.edit";

const DEFAULT_BASE: Base = Base::from_static("https://chatgpt.com/backend-api/codex");

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GptImageSettings {
    #[serde(default)]
    base_url: Option<Base>,
}

impl GptImageSettings {
    fn base(self) -> Base {
        self.base_url.unwrap_or(DEFAULT_BASE)
    }
}

pub struct GptImage;
pub struct Generate;
pub struct Edit;

impl Provider for GptImage {
    const ID: &'static str = "gpt-image";
    const COMMAND_WORDS: &'static [&'static str] = &["image"];
    const DESCRIPTION: &'static str = "Generates and edits images with OpenAI's GPT Image models, billed to a ChatGPT subscription, and attaches one PNG asset per invocation without sending it";
    type Args = commands::Image;
    type Capabilities = (Generate, Edit);
    fn propose(args: Self::Args, stdin_piped: bool) -> Result<Proposal<Self>, Usage> {
        commands::propose(args, stdin_piped)
    }
}

impl Capability for Generate {
    type Provider = GptImage;
    const NAME: &'static str = "generate";
    const DESCRIPTION: &'static str =
        "Generates one new image from a prompt and attaches a PNG asset without sending it";
    const EFFECT: EffectKind = EffectKind::ExternalWrite;
    const RISK: RiskLevel = RiskLevel::Medium;
    type Input = input::GenerateInput;
    type Needs = (Settings<GptImageSettings>, Http, Assets);
    type Error = ProviderError;
    fn run(
        input: Self::Input,
        (settings, http, assets): Self::Needs,
        out: &mut Stdout,
    ) -> Result<(), Self::Error> {
        let base = settings.into_inner().base();
        let mut host = Host { http, assets };
        invoke_with(
            "gpt-image.generate",
            serde_json::to_value(input)
                .map_err(|_| error::invalid_input("prompt could not be encoded"))?,
            &base,
            &mut host,
            out,
        )
    }
}
impl Capability for Edit {
    type Provider = GptImage;
    const NAME: &'static str = "edit";
    const DESCRIPTION: &'static str = "Remixes one to five referenced images into one new image from a prompt and attaches a PNG asset without sending it";
    const EFFECT: EffectKind = EffectKind::ExternalWrite;
    const RISK: RiskLevel = RiskLevel::Medium;
    type Input = input::EditInput;
    type Needs = (Settings<GptImageSettings>, Http, Assets);
    type Error = ProviderError;
    fn run(
        input: Self::Input,
        (settings, http, assets): Self::Needs,
        out: &mut Stdout,
    ) -> Result<(), Self::Error> {
        let base = settings.into_inner().base();
        let mut host = Host { http, assets };
        invoke_with(
            "gpt-image.edit",
            serde_json::to_value(input)
                .map_err(|_| error::invalid_input("prompt could not be encoded"))?,
            &base,
            &mut host,
            out,
        )
    }
}
fn write_result(value: Value, out: &mut impl Write) -> Result<(), ProviderError> {
    serde_json::to_writer(&mut *out, &value)
        .map_err(|_| error::failure("stdout could not be written"))?;
    out.write_all(b"\n")
        .map_err(|_| error::failure("stdout could not be written"))
}

#[allow(unsafe_code)]
mod export {
    dekopon_provider_sdk::export!(super::GptImage);
}

/// Native test seam for precisely the asset and HTTP operations used by production.
trait Transport {
    type Handle;
    type Writer;
    fn open(&mut self, reference: &str) -> Result<Self::Handle, ProviderError>;
    fn content_type(&self, handle: &Self::Handle) -> String;
    fn stream(
        &mut self,
        request: wire::Request<'_, Self::Handle>,
    ) -> Result<(u16, Vec<Header>, Self::Handle), ProviderError>;
    fn read_all(&mut self, handle: &Self::Handle) -> Result<Vec<u8>, ProviderError>;
    fn allocate(
        &mut self,
        content_type: &str,
        encoding: asset::Encoding,
    ) -> Result<Self::Writer, ProviderError>;
    fn write_all(&mut self, writer: &Self::Writer, bytes: &[u8]) -> Result<(), ProviderError>;
    fn attach(&mut self, writer: Self::Writer) -> Result<(), ProviderError>;
}

struct Host {
    http: Http,
    assets: Assets,
}
fn asset_error(error: asset::AssetError) -> ProviderError {
    // Only the stable code is echoed, not a host path or an upstream payload. A failure after
    // POST must never suggest silently repeating a paid generation.
    ProviderError::new(
        "asset-failure",
        format!(
            "image asset operation failed ({}); no retry was attempted",
            error.code
        ),
    )
}
impl Transport for Host {
    type Handle = asset::Handle;
    type Writer = asset::Writer;
    fn open(&mut self, reference: &str) -> Result<Self::Handle, ProviderError> {
        self.assets.open(reference).map_err(asset_error)
    }
    fn content_type(&self, handle: &Self::Handle) -> String {
        handle.info().content_type
    }
    fn stream(
        &mut self,
        request: wire::Request<'_, Self::Handle>,
    ) -> Result<(u16, Vec<Header>, Self::Handle), ProviderError> {
        let response = self
            .http
            .stream(StreamedRequest {
                method: request.method,
                uri: request.uri,
                headers: request.headers,
                body: request
                    .body
                    .into_iter()
                    .map(|part| match part {
                        wire::Part::Literal(bytes) => provider::Part::literal(bytes),
                        wire::Part::Asset { handle, encoding } => {
                            provider::Part::asset(handle, encoding)
                        }
                    })
                    .collect(),
            })
            .map_err(|failure| error::transport(&failure))?;
        Ok((response.status, response.headers, response.body))
    }
    fn read_all(&mut self, handle: &Self::Handle) -> Result<Vec<u8>, ProviderError> {
        handle.read_all().map_err(asset_error)
    }
    fn allocate(
        &mut self,
        content_type: &str,
        encoding: asset::Encoding,
    ) -> Result<Self::Writer, ProviderError> {
        self.assets
            .allocate(content_type, encoding)
            .map_err(asset_error)
    }
    fn write_all(&mut self, writer: &Self::Writer, bytes: &[u8]) -> Result<(), ProviderError> {
        writer.write_all(bytes).map_err(asset_error)
    }
    fn attach(&mut self, writer: Self::Writer) -> Result<(), ProviderError> {
        self.assets.attach(writer).map(|_| ()).map_err(asset_error)
    }
}

fn invoke_with<T: Transport>(
    capability: &str,
    input: Value,
    base: &Base,
    transport: &mut T,
    out: &mut impl Write,
) -> Result<(), ProviderError> {
    let operation = match capability {
        "gpt-image.generate" => input::Operation::Generate,
        "gpt-image.edit" => input::Operation::Edit,
        _ => return Err(error::unknown_capability()),
    };
    let input = input::parse(operation, input)?;
    let mut images = Vec::with_capacity(input.images.len());
    for reference in &input.images {
        let handle = transport.open(reference)?;
        let content_type = transport.content_type(&handle);
        images.push((handle, content_type));
    }
    let request = wire::http_request(operation, &input, &images, base)?;
    let (status, headers, handle) = transport.stream(request)?;
    drop(images);
    let body = transport.read_all(&handle)?;
    response::project(
        Response {
            status,
            headers,
            body,
        },
        |payload, result| {
            let writer = transport.allocate("image/png", asset::Encoding::Base64)?;
            transport.write_all(&writer, payload)?;
            // The broker can replace our error on refusal, but keeps stdout.
            write_result(result, out)?;
            transport.attach(writer)
        },
    )
}

#[cfg(test)]
fn capability(value: &str) -> String {
    value.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::b64::tests::{encode, png_payload};
    use serde_json::json;

    const RESPONSE: &str = include_str!("../tests/fixtures/generate-response.json");
    struct Fake {
        events: Vec<&'static str>,
        opened: Vec<String>,
        body: Vec<u8>,
        content_length: usize,
        status: u16,
        response: Option<Vec<u8>>,
        mime: String,
        fail: &'static str,
        written: usize,
        expected_uri: Option<String>,
    }
    impl Default for Fake {
        fn default() -> Self {
            Self {
                events: vec![],
                opened: vec![],
                body: vec![],
                content_length: 0,
                status: 200,
                response: Some(RESPONSE.as_bytes().to_vec()),
                mime: "image/png".into(),
                fail: "",
                written: 0,
                expected_uri: None,
            }
        }
    }
    impl Fake {
        fn step(&mut self, event: &'static str) -> Result<(), ProviderError> {
            self.events.push(event);
            if self.fail == event {
                return Err(error::failure("injected failure"));
            }
            Ok(())
        }
    }
    impl Transport for Fake {
        type Handle = usize;
        type Writer = ();
        fn open(&mut self, reference: &str) -> Result<usize, ProviderError> {
            self.step("open")?;
            self.opened.push(reference.into());
            Ok(reference
                .strip_prefix("chat-asset:")
                .unwrap()
                .parse()
                .unwrap())
        }
        fn content_type(&self, _: &usize) -> String {
            self.mime.clone()
        }
        fn stream(
            &mut self,
            request: wire::Request<'_, usize>,
        ) -> Result<(u16, Vec<Header>, usize), ProviderError> {
            self.step("post")?;
            assert_eq!(self.events.iter().filter(|e| **e == "post").count(), 1);
            assert_eq!(request.method, "POST");
            assert_eq!(
                request.uri,
                self.expected_uri
                    .as_deref()
                    .unwrap_or(if self.opened.is_empty() {
                        "https://chatgpt.com/backend-api/codex/images/generations"
                    } else {
                        "https://chatgpt.com/backend-api/codex/images/edits"
                    })
            );
            assert_eq!(
                request.headers,
                vec![
                    Header::text("content-type", "application/json").unwrap(),
                    Header::text("accept", "application/json").unwrap(),
                    Header::text("originator", "dekopon").unwrap()
                ]
            );
            // Emulate the host's fixed-length composition, encoding only outside the guest.
            // Each fake asset is three distinct bytes; the response handle is deliberately separate.
            for part in request.body {
                let bytes = match part {
                    wire::Part::Literal(bytes) => bytes,
                    wire::Part::Asset { handle, encoding } => {
                        assert!(matches!(encoding, asset::Encoding::Base64));
                        encode(&[*handle as u8; 3]).into_bytes()
                    }
                };
                self.content_length += bytes.len();
                self.body.extend_from_slice(&bytes);
            }
            Ok((self.status, vec![], 999))
        }
        fn read_all(&mut self, handle: &usize) -> Result<Vec<u8>, ProviderError> {
            self.step("read-response")?;
            assert_eq!(
                *handle, 999,
                "input bytes must never be read into the guest"
            );
            Ok(self.response.take().unwrap())
        }
        fn allocate(&mut self, mime: &str, encoding: asset::Encoding) -> Result<(), ProviderError> {
            self.step("allocate")?;
            assert_eq!(mime, "image/png");
            assert!(matches!(encoding, asset::Encoding::Base64));
            Ok(())
        }
        fn write_all(&mut self, _: &(), bytes: &[u8]) -> Result<(), ProviderError> {
            self.step("write")?;
            assert!(crate::b64::starts_with_png_signature(
                str::from_utf8(bytes).unwrap()
            ));
            self.written = bytes.len();
            Ok(())
        }
        fn attach(&mut self, _: ()) -> Result<(), ProviderError> {
            self.step("attach")
        }
    }

    #[test]
    fn owner_settings_preserve_default_and_prefixed_routes() {
        for (settings, expected_base) in [
            (json!({}), "https://chatgpt.com/backend-api/codex"),
            (
                json!({"baseUrl":"https://fixture.test/proxy/codex/"}),
                "https://fixture.test/proxy/codex",
            ),
        ] {
            let base = serde_json::from_value::<GptImageSettings>(settings)
                .unwrap()
                .base();
            for (capability, path, input) in [
                (
                    GENERATE,
                    "/images/generations",
                    json!({"prompt":"synthetic"}),
                ),
                (
                    EDIT,
                    "/images/edits",
                    json!({"prompt":"synthetic","images":["chat-asset:1"]}),
                ),
            ] {
                let mut fake = Fake {
                    expected_uri: Some(format!("{expected_base}{path}")),
                    ..Fake::default()
                };
                let mut out = Vec::new();
                invoke_with(capability, input, &base, &mut fake, &mut out).unwrap();
                let output: Value = serde_json::from_slice(&out).unwrap();
                assert_eq!(
                    fake.events.iter().filter(|event| **event == "post").count(),
                    1
                );
                assert_eq!(output["image"]["bytes"], 69);
            }
        }
    }

    #[test]
    fn manifest_preserves_authority_and_closed_inputs() {
        let manifest = provider::manifest::<GptImage>().unwrap();
        assert_eq!(manifest.id.as_str(), "gpt-image");
        assert_eq!(manifest.command_words, ["image"]);
        for (cap, name) in manifest.capabilities.iter().zip(["generate", "edit"]) {
            assert_eq!(cap.id.as_str(), format!("gpt-image.{name}"));
            assert_eq!(cap.effect, EffectKind::ExternalWrite);
            assert_eq!(cap.risk, RiskLevel::Medium);
            assert_eq!(cap.input_schema["additionalProperties"], false);
            assert!(cap.input_schema["properties"].get("quality").is_none());
        }
        let images = &manifest.capabilities[1].input_schema["properties"]["images"];
        assert_eq!(images["minItems"], 1);
        assert_eq!(images["maxItems"], 5);
        assert_eq!(images["items"]["minLength"], 12);
        assert_eq!(images["items"]["maxLength"], 31);
        assert_eq!(images["items"]["pattern"], "^chat-asset:");
    }

    #[test]
    fn golden_one_and_five_inputs_have_exact_body_and_fixed_length() {
        for (count, golden, length) in [
            (
                1,
                include_str!("../tests/fixtures/edit-request-one.json"),
                158,
            ),
            (
                5,
                include_str!("../tests/fixtures/edit-request-five.json"),
                330,
            ),
        ] {
            let mut fake = Fake::default();
            let images: Vec<_> = (1..=count).map(|id| format!("chat-asset:{id}")).collect();
            let mut out = Vec::new();
            invoke_with(
                &capability(EDIT),
                json!({"prompt":"repaint \"orange\"\n","images":images}),
                &DEFAULT_BASE,
                &mut fake,
                &mut out,
            )
            .unwrap();
            let output: Value = serde_json::from_slice(&out).unwrap();
            assert_eq!(fake.body, golden.trim_end().as_bytes());
            assert_eq!(fake.content_length, length);
            assert_eq!(fake.body.len(), length);
            assert_eq!(fake.opened, images);
            assert_eq!(
                &fake.events[count..],
                ["post", "read-response", "allocate", "write", "attach"]
            );
            assert_eq!(output["image"]["bytes"], 69);
            assert!(output.get("attachments").is_none());
        }
    }

    fn result_line() -> Vec<u8> {
        let mut line = serde_json::to_vec(&json!({
            "image": {"generationId":"img_01JQ8Z7K3M4N5P6Q7R8S9T0V1W", "bytes":69,
                      "quality":"medium", "size":"1370x1148", "background":"opaque", "outputFormat":"png"},
            "model":"gpt-image-2",
            "usage":{"inputTokens":26, "outputTokens":772, "totalTokens":798}
        })).unwrap();
        line.push(b'\n');
        line
    }

    #[test]
    fn generate_keeps_its_fixed_body_and_attaches_once() {
        let mut fake = Fake::default();
        let mut out = Vec::new();
        invoke_with(
            &capability(GENERATE),
            json!({"prompt":"a tangerine"}),
            &DEFAULT_BASE,
            &mut fake,
            &mut out,
        )
        .unwrap();
        assert_eq!(out, result_line());
        assert_eq!(
            str::from_utf8(&fake.body).unwrap(),
            r#"{"prompt":"a tangerine","model":"gpt-image-2","background":"auto","quality":"auto","size":"auto"}"#
        );
        assert_eq!(
            fake.events,
            ["post", "read-response", "allocate", "write", "attach"]
        );
    }

    #[test]
    fn invalid_inputs_and_unsupported_mime_cost_no_post() {
        for (id, input) in [
            ("gpt-image.upscale", json!({"prompt":"x"})),
            (EDIT, json!({"prompt":"x"})),
            (
                EDIT,
                json!({"prompt":"x","images":["data:image/png;base64,AAAA"]}),
            ),
        ] {
            let mut fake = Fake::default();
            let mut out = Vec::new();
            assert!(invoke_with(id, input, &DEFAULT_BASE, &mut fake, &mut out).is_err());
            assert!(out.is_empty());
            assert!(fake.events.is_empty());
        }
        for mime in ["image/gif", "image/png\"},\"injected\":true", "text/plain"] {
            let mut fake = Fake {
                mime: mime.into(),
                ..Fake::default()
            };
            let mut out = Vec::new();
            assert!(
                invoke_with(
                    &capability(EDIT),
                    json!({"prompt":"x","images":["chat-asset:1"]}),
                    &DEFAULT_BASE,
                    &mut fake,
                    &mut out,
                )
                .is_err()
            );
            assert!(out.is_empty());
            assert_eq!(fake.events, ["open"]);
        }
    }

    #[test]
    fn every_host_failure_stops_without_retry_or_later_effects() {
        let sequence = [
            "open",
            "post",
            "read-response",
            "allocate",
            "write",
            "attach",
        ];
        for (index, fail) in sequence.iter().enumerate() {
            let mut fake = Fake {
                fail,
                ..Fake::default()
            };
            let mut out = Vec::new();
            let error = invoke_with(
                EDIT,
                json!({"prompt":"x","images":["chat-asset:1"]}),
                &DEFAULT_BASE,
                &mut fake,
                &mut out,
            )
            .unwrap_err();
            assert_eq!(error.message(), "injected failure");
            assert_eq!(provider::Failure::code(&error).status().get(), 1);
            assert_eq!(fake.events, sequence[..=index]);
            if *fail == "attach" {
                assert_eq!(out, result_line());
            } else {
                assert!(out.is_empty(), "{fail}");
            }
        }
        for (status, body) in [(429, RESPONSE), (500, RESPONSE), (200, "not json")] {
            let mut fake = Fake {
                status,
                response: Some(body.as_bytes().to_vec()),
                ..Fake::default()
            };
            let mut out = Vec::new();
            assert!(
                invoke_with(
                    &capability(GENERATE),
                    json!({"prompt":"x"}),
                    &DEFAULT_BASE,
                    &mut fake,
                    &mut out,
                )
                .is_err()
            );
            assert!(out.is_empty());
            assert_eq!(fake.events, ["post", "read-response"]);
        }
    }

    #[test]
    fn full_size_response_and_five_references_keep_json_small_and_one_image_allocation() {
        let payload = png_payload(11_184_808);
        let body = format!(r#"{{"data":[{{"b64_json":"{payload}"}}]}}"#);
        let (output, measured) = probe::measure(|| {
            let mut fake = Fake {
                response: Some(body.as_bytes().to_vec()),
                ..Fake::default()
            };
            let mut out = Vec::new();
            let images: Vec<_> = (1..=5).map(|id| format!("chat-asset:{id}")).collect();
            invoke_with(
                EDIT,
                json!({"prompt":"x","images":images}),
                &DEFAULT_BASE,
                &mut fake,
                &mut out,
            )
            .unwrap();
            assert_eq!(fake.written, payload.len());
            out
        });
        assert!(output.len() < 1024);
        assert!(
            measured.copying < 12 * 1024 * 1024,
            "{}",
            measured.describe()
        );
        println!("asset edit: {}", measured.describe());
    }
}
