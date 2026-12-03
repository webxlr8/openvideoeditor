//! `docs/spec/generation-catalog.md`, generated from the catalog types (task 1.5). A test compares the file with this
//! output, so the documented format cannot drift from the code; `UPDATE_GOLDEN=1 cargo test -p ove-generate --test
//! catalog_doc` rewrites it.

use super::{ACTION_TAGS, Catalog, SCHEMA_VERSION, template};

/// The whole document.
pub fn markdown() -> String {
    let schema = schemars::schema_for!(Catalog);
    let json = serde_json::to_string_pretty(&schema).unwrap_or_default();
    let vars: String = template::VARIABLES.iter().map(|(k, v)| format!("| `{k}` | {v} |\n")).collect();
    let tags: String = ACTION_TAGS.iter().map(|t| format!("`{t}`")).collect::<Vec<_>>().join(", ");
    format!(
        "# Generation model catalog\n\
\n\
<!-- Generated from crates/ove-generate/src/catalog (doc.rs). Do not edit by hand: run\n\
     `UPDATE_GOLDEN=1 cargo test -p ove-generate --test catalog_doc`. -->\n\
\n\
The app describes each generation model in a catalog (change extend-ai-generation-actions, D1 and D2). The catalog\n\
compiled into the app is `crates/ove-generate/src/catalog/embedded.json`. A newer catalog is used only when it is\n\
signed (below) by a trusted key and its `schemaVersion` is at most {SCHEMA_VERSION}.\n\
\n\
## Signing\n\
\n\
- `catalog.json` is signed as its exact bytes with ed25519. The signature is stored next to it as\n\
  `catalog.json.sig`: the base64 of the 64-byte signature.\n\
- Trusted keys are 32-byte ed25519 public keys in base64: the release keys compiled into the app, and the keys the\n\
  person adds in Settings → Generation → Model catalog.\n\
- `ove-catalog-sign <catalog.json> <out dir>` signs with the key seed in `OVE_CATALOG_SIGNING_KEY` and prints the\n\
  public key. The release workflow runs it only for release tags, in a reviewed environment, when\n\
  that secret is set.\n\
- Refresh is off by default. When it is on, the app fetches `<url>` and `<url>.sig` at most once a day with a GET\n\
  that sends no key, user id or project data. A local file (`<file>` and `<file>.sig`) works the same way.\n\
- `issuedAt` (seconds since 1970, UTC) is signed with the rest of the file. A remote or cached catalog is used only\n\
  when it is newer than the catalog compiled into the app and than the cached one, so an older catalog, even one\n\
  validly signed, cannot replace a newer one. The same catalog again is reported as unchanged.\n\
- The cache records the app version that made it; another app version deletes the cache at start.\n\
\n\
## Entry checks\n\
\n\
An entry is left out (with a warning), and the other entries load, when:\n\
\n\
- its id does not start with `<provider>:`, or another entry has the same id;\n\
- it has no modes, or an unknown action tag;\n\
- one of its endpoints is not a plain path under the provider's API root, nor an https URL on one of the provider's\n\
  API domains (the domains its key may be sent to);\n\
- its `minAppVersion` is above the app's version.\n\
\n\
## Request templates\n\
\n\
A mode's `body` is JSON with placeholders. A template can only place values; it cannot run code.\n\
\n\
- `\"{{name}}\"` as a whole string becomes the variable's value with its JSON type. When the variable is not set,\n\
  the key (or the array element) is left out.\n\
- `\"…{{name}}…\"` inside a longer string becomes the value's text. An unset variable leaves the key out.\n\
- `{{\"$var\": name, \"default\": v, \"map\": {{text: v, \"*\": v}}, \"clamp\": [lo, hi], \"scale\": n,\n\
  \"round\": true, \"format\": \"{{}}s\"}}` applies, in this order: the default, the map, the clamp, the scale,\n\
  rounding to a whole number and the format.\n\
- An endpoint can hold placeholders (`v1/text-to-speech/{{voice}}`); their values cannot add path segments or a\n\
  query.\n\
\n\
`output` is a JSON pointer to the output URL in the reply (`/video/url`), `base64:<pointer>` for inline data, or\n\
`body` when the reply is the file itself.\n\
\n\
| Variable | Value |\n\
| --- | --- |\n\
{vars}\
\n\
## Action tags\n\
\n\
{tags}.\n\
\n\
## Schema\n\
\n\
The JSON Schema of a catalog document:\n\
\n\
```json\n\
{json}\n\
```\n"
    )
}
