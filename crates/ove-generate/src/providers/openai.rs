//! OpenAI Images: `POST /v1/images/generations` with `Authorization: Bearer <key>`; GPT Image models answer with
//! base64 PNG data (`data[0].b64_json`). The endpoint, body and output pointer come from the catalog.

use serde_json::{Map, Value, json};

use super::{Data, GenError, Output, Result, Run, agent, b64_decode, base, http_error};
use crate::build::{self, Inputs};
use crate::catalog::Model;
use crate::job::Request;

pub fn size(aspect: &str) -> &'static str {
    match aspect {
        "1:1" => "1024x1024",
        "9:16" | "3:4" | "4:5" | "2:3" => "1024x1536",
        _ => "1536x1024",
    }
}

/// The URL for a catalog endpoint: a path under the API root, or the absolute URL the catalog check allowed.
pub fn url(root: &str, endpoint: &str) -> String {
    if endpoint.contains("://") { endpoint.to_string() } else { format!("{root}/{endpoint}") }
}

pub fn run(model: &Model, req: &Request, aspect: &str, r: &mut Run) -> Result<Output> {
    let inputs = Inputs::legacy(model.kind, req)?;
    run_with(model, req, aspect, &inputs, r)
}

pub fn run_with(model: &Model, req: &Request, aspect: &str, inputs: &Inputs, r: &mut Run) -> Result<Output> {
    let c = build::call(model, req, aspect, inputs, &Map::new())?;
    let root = base("OVE_OPENAI_URL", "https://api.openai.com");
    (r.progress)(Some(0.1), None);
    let v: Value = agent()
        .post(&url(&root, &c.endpoint))
        .set("Authorization", &format!("Bearer {}", r.key))
        .send_json(c.body)
        .map_err(|e| http_error("OpenAI", e))?
        .into_json()
        .map_err(|e| GenError::new("provider.failed", format!("OpenAI: {e}")))?;
    if (r.cancelled)() {
        return Err(GenError::new("cancelled", "cancelled"));
    }
    let pointer = c.output.as_deref().and_then(|o| o.strip_prefix("base64:")).unwrap_or("/data/0/b64_json");
    let b64 = v
        .pointer(pointer)
        .and_then(Value::as_str)
        .ok_or_else(|| GenError::new("provider.failed", "OpenAI: no image in the reply"))?;
    Ok(Output {
        data: Data::Bytes(b64_decode(b64)?),
        ext: "png".into(),
        details: json!({"size": size(aspect), "revisedPrompt": v.pointer("/data/0/revised_prompt")}),
    })
}
