use crate::error::ProviderError;
use dekopon_provider_sdk::{
    asset::Encoding,
    provider::{Header, endpoint::Base, method},
};

use crate::{error, input::ImageRequest, input::Operation};

pub(crate) const MODEL: &str = "gpt-image-2";
pub(crate) const ORIGINATOR: &str = "dekopon";
// Not offered as options: in nine live calls on 2026-09-10 the service accepted quality, size,
// background and model, ignored them all and sent a PNG. The prompt does steer the shape: one that
// asked for a vertical 2:3 poster came back 1024x1536. The body is the one Codex sends, read at
// openai/codex ea53c8d.
const FIXED_TAIL: &str =
    r#","model":"gpt-image-2","background":"auto","quality":"auto","size":"auto"}"#;

pub(crate) enum Part<'a, H> {
    Literal(Vec<u8>),
    Asset { handle: &'a H, encoding: Encoding },
}

pub(crate) struct Request<'a, H> {
    pub(crate) method: String,
    pub(crate) uri: String,
    pub(crate) headers: Vec<Header>,
    pub(crate) body: Vec<Part<'a, H>>,
}

pub(crate) fn http_request<'a, H>(
    operation: Operation,
    request: &ImageRequest,
    images: &'a [(H, String)],
    base: &Base,
) -> Result<Request<'a, H>, ProviderError> {
    let mut body = Vec::new();
    let mut literal = Vec::from(&b"{"[..]);
    if !images.is_empty() {
        literal.extend_from_slice(br#""images":["#);
        for (index, (handle, content_type)) in images.iter().enumerate() {
            if !matches!(
                content_type.as_str(),
                "image/png" | "image/jpeg" | "image/webp"
            ) {
                return Err(error::invalid_input(
                    "reference images must be image/png, image/jpeg or image/webp",
                ));
            }
            if index > 0 {
                literal.push(b',');
            }
            literal.extend_from_slice(br#"{"image_url":"data:"#);
            literal.extend_from_slice(content_type.as_bytes());
            literal.extend_from_slice(b";base64,");
            body.push(Part::Literal(std::mem::take(&mut literal)));
            body.push(Part::Asset {
                handle,
                encoding: Encoding::Base64,
            });
            literal.extend_from_slice(br#""}"#);
        }
        literal.extend_from_slice(b"],");
    }
    literal.extend_from_slice(br#""prompt":"#);
    serde_json::to_writer(&mut literal, &request.prompt)
        .map_err(|_| error::invalid_input("prompt could not be encoded as JSON"))?;
    literal.extend_from_slice(FIXED_TAIL.as_bytes());
    body.push(Part::Literal(literal));
    let headers = [
        ("content-type", "application/json"),
        ("accept", "application/json"),
        ("originator", ORIGINATOR),
    ]
    .into_iter()
    .map(|(name, value)| {
        Header::text(name, value)
            .map_err(|_| error::failure("the fixed image request could not be constructed"))
    })
    .collect::<Result<_, _>>()?;
    Ok(Request {
        method: method::POST.into(),
        uri: base
            .join(match operation {
                Operation::Generate => "/images/generations",
                Operation::Edit => "/images/edits",
            })
            .map_err(|_| error::failure("the fixed image path could not be joined"))?,
        headers,
        body,
    })
}
