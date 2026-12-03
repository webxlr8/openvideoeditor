# Generation model catalog

<!-- Generated from crates/ove-generate/src/catalog (doc.rs). Do not edit by hand: run
`UPDATE_GOLDEN=1 cargo test -p ove-generate --test catalog_doc`. -->

The app describes each generation model in a catalog (change extend-ai-generation-actions, D1 and D2). The catalog
compiled into the app is `crates/ove-generate/src/catalog/embedded.json`. A newer catalog is used only when it is
signed (below) by a trusted key and its `schemaVersion` is at most 1.

## Signing

- `catalog.json` is signed as its exact bytes with ed25519. The signature is stored next to it as
`catalog.json.sig`: the base64 of the 64-byte signature.
- Trusted keys are 32-byte ed25519 public keys in base64: the release keys compiled into the app, and the keys the
person adds in Settings → Generation → Model catalog.
- `ove-catalog-sign <catalog.json> <out dir>` signs with the key seed in `OVE_CATALOG_SIGNING_KEY` and prints the
public key. The release workflow runs it only for release tags, in a reviewed environment, when
that secret is set.
- Refresh is off by default. When it is on, the app fetches `<url>` and `<url>.sig` at most once a day with a GET
that sends no key, user id or project data. A local file (`<file>` and `<file>.sig`) works the same way.
- `issuedAt` (seconds since 1970, UTC) is signed with the rest of the file. A remote or cached catalog is used only
when it is newer than the catalog compiled into the app and than the cached one, so an older catalog, even one
validly signed, cannot replace a newer one. The same catalog again is reported as unchanged.
- The cache records the app version that made it; another app version deletes the cache at start.

## Entry checks

An entry is left out (with a warning), and the other entries load, when:

- its id does not start with `<provider>:`, or another entry has the same id;
- it has no modes, or an unknown action tag;
- one of its endpoints is not a plain path under the provider's API root, nor an https URL on one of the provider's
API domains (the domains its key may be sent to);
- its `minAppVersion` is above the app's version.

## Request templates

A mode's `body` is JSON with placeholders. A template can only place values; it cannot run code.

- `"{name}"` as a whole string becomes the variable's value with its JSON type. When the variable is not set,
the key (or the array element) is left out.
- `"…{name}…"` inside a longer string becomes the value's text. An unset variable leaves the key out.
- `{"$var": name, "default": v, "map": {text: v, "*": v}, "clamp": [lo, hi], "scale": n,
"round": true, "format": "{}s"}` applies, in this order: the default, the map, the clamp, the scale,
rounding to a whole number and the format.
- An endpoint can hold placeholders (`v1/text-to-speech/{voice}`); their values cannot add path segments or a
query.

`output` is a JSON pointer to the output URL in the reply (`/video/url`), `base64:<pointer>` for inline data, or
`body` when the reply is the file itself.

| Variable | Value |
| --- | --- |
| `prompt` | the prompt, with reference tags in the provider's format |
| `negative` | what to avoid (left out when empty) |
| `seed` | the seed, a whole number |
| `aspect` | the aspect ratio, such as 16:9 |
| `duration` | seconds of output, when the request sets it |
| `resolution` | the output resolution, such as 1080p |
| `audio` | true or false: whether the model makes sound (models with an audio toggle) |
| `voice` | the voice id (voice models) |
| `speed` | voice speed |
| `stability` | voice stability |
| `style` | voice style |
| `instrumental` | true for music without vocals |
| `language` | the target language code (dubbing) |
| `image1, image2, …` | image references in order (uploaded URLs) |
| `video1, …` | video references in order |
| `audio1, …` | audio references in order |
| `images, videos, audios` | all references of a kind, as a list |
| `firstFrame, lastFrame` | frame images (uploaded URLs) |
| `sourceVideo, sourceAudio` | the clip to change (uploaded URL) |
| `setting.<key>` | a typed setting of the model |

## Action tags

`upscale`, `reframe`, `lipsync`, `edit`, `v2sfx`, `v2music`, `dub`, `cleanup`, `voicechange`, `voiceclone`, `transition`.

## Schema

The JSON Schema of a catalog document:

```json
{
  "$schema": "http://json-schema.org/draft-07/schema#",
  "title": "Catalog",
  "description": "A whole catalog document.",
  "type": "object",
  "required": [
    "models",
    "schemaVersion"
  ],
  "properties": {
    "issuedAt": {
      "description": "When the catalog was issued (seconds since 1970, UTC). Signed with the rest of the file: a remote or cached catalog is used only when it is newer than the embedded one and than the cached one (no rollback to an older, validly signed catalog).",
      "default": 0,
      "type": "integer",
      "format": "uint64",
      "minimum": 0.0
    },
    "models": {
      "type": "array",
      "items": {
        "$ref": "#/definitions/Model"
      }
    },
    "priceAsOf": {
      "description": "When the list prices were last checked.",
      "default": "",
      "type": "string"
    },
    "prompts": {
      "description": "Our own prompt texts for actions (transition, reframe, …), tunable and translatable with the catalog.",
      "default": {},
      "type": "object",
      "additionalProperties": {
        "type": "string"
      }
    },
    "schemaVersion": {
      "type": "integer",
      "format": "uint32",
      "minimum": 0.0
    }
  },
  "definitions": {
    "Caps": {
      "description": "What a model accepts beyond the prompt.",
      "type": "object",
      "properties": {
        "audioToggle": {
          "description": "The model's sound can be turned off (priced lower).",
          "default": false,
          "type": "boolean"
        },
        "draft": {
          "anyOf": [
            {
              "$ref": "#/definitions/Draft"
            },
            {
              "type": "null"
            }
          ]
        },
        "framesExcludeRefs": {
          "description": "First / last frames and references cannot be used together.",
          "default": false,
          "type": "boolean"
        },
        "maxAudios": {
          "default": 0,
          "type": "integer",
          "format": "uint32",
          "minimum": 0.0
        },
        "maxImages": {
          "default": 0,
          "type": "integer",
          "format": "uint32",
          "minimum": 0.0
        },
        "maxVideos": {
          "default": 0,
          "type": "integer",
          "format": "uint32",
          "minimum": 0.0
        },
        "refTag": {
          "description": "How the provider names references in a prompt, with `{n}` for the number (`@image{n}`); absent: ours (`@Image1`) are sent as they are.",
          "type": [
            "string",
            "null"
          ]
        },
        "resolutions": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "sourceAudio": {
          "anyOf": [
            {
              "$ref": "#/definitions/SourceLimits"
            },
            {
              "type": "null"
            }
          ]
        },
        "sourceVideo": {
          "anyOf": [
            {
              "$ref": "#/definitions/SourceLimits"
            },
            {
              "type": "null"
            }
          ]
        }
      }
    },
    "Draft": {
      "description": "A cheaper draft and how to finish it.",
      "type": "object",
      "required": [
        "enhance",
        "resolution"
      ],
      "properties": {
        "enhance": {
          "description": "`rerun` (same seed, the full resolution) or `upscale:<model id>`.",
          "type": "string"
        },
        "resolution": {
          "type": "string"
        }
      }
    },
    "Kind": {
      "type": "string",
      "enum": [
        "image",
        "video",
        "voice",
        "music",
        "sfx"
      ]
    },
    "Mode": {
      "description": "One way to call a model: the provider endpoint, the request template and where the result is.",
      "type": "object",
      "required": [
        "body",
        "endpoint",
        "mode"
      ],
      "properties": {
        "body": {
          "description": "The request body: JSON with placeholders ([`template`])."
        },
        "endpoint": {
          "description": "A path under the provider's API root (`fal-ai/flux/dev`, `v1/music`, `v1/text-to-speech/{voice}`), or an https URL on one of the provider's API domains.",
          "type": "string"
        },
        "mode": {
          "$ref": "#/definitions/ModeKind"
        },
        "output": {
          "description": "Where the output is in the reply: a JSON pointer to its URL (`/video/url`), `base64:<pointer>` for inline data, or `body` when the reply is the file itself. Absent: the provider's usual places.",
          "type": [
            "string",
            "null"
          ]
        }
      }
    },
    "ModeKind": {
      "description": "How a request uses its inputs.",
      "oneOf": [
        {
          "description": "Prompt only.",
          "type": "string",
          "enum": [
            "text"
          ]
        },
        {
          "description": "A first frame (image to video).",
          "type": "string",
          "enum": [
            "firstFrame"
          ]
        },
        {
          "description": "A first and a last frame.",
          "type": "string",
          "enum": [
            "firstLast"
          ]
        },
        {
          "description": "Image, video or audio references addressed in the prompt.",
          "type": "string",
          "enum": [
            "references"
          ]
        },
        {
          "description": "A source video to change (upscale, reframe, lip sync, edit, video to audio).",
          "type": "string",
          "enum": [
            "sourceVideo"
          ]
        },
        {
          "description": "A source audio to change (dubbing, voice cleanup, voice changer).",
          "type": "string",
          "enum": [
            "sourceAudio"
          ]
        }
      ]
    },
    "Model": {
      "type": "object",
      "required": [
        "id",
        "kind",
        "label",
        "provider",
        "remote"
      ],
      "properties": {
        "actions": {
          "description": "Action tags ([`ACTION_TAGS`]).",
          "default": [],
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "aspects": {
          "default": [],
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "caps": {
          "default": {
            "maxImages": 0,
            "maxVideos": 0,
            "maxAudios": 0,
            "framesExcludeRefs": false,
            "audioToggle": false
          },
          "allOf": [
            {
              "$ref": "#/definitions/Caps"
            }
          ]
        },
        "default": {
          "description": "The default for its kind.",
          "default": false,
          "type": "boolean"
        },
        "durations": {
          "description": "Allowed durations in seconds (video); empty = free choice within `max_seconds`.",
          "default": [],
          "type": "array",
          "items": {
            "type": "number",
            "format": "double"
          }
        },
        "id": {
          "description": "Our id: `<provider>:<name>`.",
          "type": "string"
        },
        "kind": {
          "$ref": "#/definitions/Kind"
        },
        "label": {
          "type": "string"
        },
        "maxSeconds": {
          "default": 0.0,
          "type": "number",
          "format": "double"
        },
        "minAppVersion": {
          "type": [
            "string",
            "null"
          ]
        },
        "modes": {
          "default": [],
          "type": "array",
          "items": {
            "$ref": "#/definitions/Mode"
          }
        },
        "price": {
          "default": {
            "per": "unknown"
          },
          "allOf": [
            {
              "$ref": "#/definitions/Price"
            }
          ]
        },
        "priceAsOf": {
          "description": "When the prices were last checked (the catalog's date when absent).",
          "type": [
            "string",
            "null"
          ]
        },
        "provider": {
          "$ref": "#/definitions/Provider"
        },
        "remote": {
          "description": "The provider's model / endpoint id.",
          "type": "string"
        },
        "remoteFromImage": {
          "description": "For image-to-video: the provider endpoint that takes a first frame.",
          "default": null,
          "type": [
            "string",
            "null"
          ]
        },
        "settings": {
          "default": [],
          "type": "array",
          "items": {
            "$ref": "#/definitions/Setting"
          }
        }
      }
    },
    "Per": {
      "description": "What a price rule counts.",
      "oneOf": [
        {
          "description": "Per generated image.",
          "type": "string",
          "enum": [
            "image"
          ]
        },
        {
          "description": "Per second of output.",
          "type": "string",
          "enum": [
            "second"
          ]
        },
        {
          "description": "Per 1000 characters of text.",
          "type": "string",
          "enum": [
            "kiloChar"
          ]
        },
        {
          "description": "A fixed amount per request.",
          "type": "string",
          "enum": [
            "flat"
          ]
        },
        {
          "description": "Not known (a passed-through model).",
          "type": "string",
          "enum": [
            "unknown"
          ]
        }
      ]
    },
    "Price": {
      "description": "How a model is priced, for the estimate shown before spending (list prices; the provider's bill is what counts). See [`crate::spend::estimate`].",
      "type": "object",
      "required": [
        "per"
      ],
      "properties": {
        "audioOffUsd": {
          "description": "USD per unit when the model's audio is turned off.",
          "type": [
            "number",
            "null"
          ],
          "format": "double"
        },
        "byResolution": {
          "description": "USD per unit at a given output resolution (`720p`, `1080p`, …), replacing `usd`.",
          "type": "object",
          "additionalProperties": {
            "type": "number",
            "format": "double"
          }
        },
        "draftUsd": {
          "description": "USD per unit for a draft (see [`Draft`]).",
          "type": [
            "number",
            "null"
          ],
          "format": "double"
        },
        "per": {
          "$ref": "#/definitions/Per"
        },
        "usd": {
          "description": "USD per unit; absent when unknown.",
          "type": [
            "number",
            "null"
          ],
          "format": "double"
        }
      }
    },
    "Provider": {
      "oneOf": [
        {
          "type": "string",
          "enum": [
            "fal",
            "openai",
            "elevenlabs"
          ]
        },
        {
          "description": "Stock photos and video (search and download; free with a key, no generation).",
          "type": "string",
          "enum": [
            "pexels"
          ]
        }
      ]
    },
    "Setting": {
      "description": "A typed setting the Generate panel shows as a form field; its value is the template variable `setting.<key>`.",
      "type": "object",
      "required": [
        "key",
        "label",
        "type"
      ],
      "properties": {
        "default": true,
        "key": {
          "type": "string"
        },
        "label": {
          "type": "string"
        },
        "max": {
          "type": [
            "number",
            "null"
          ],
          "format": "double"
        },
        "min": {
          "type": [
            "number",
            "null"
          ],
          "format": "double"
        },
        "options": {
          "type": "array",
          "items": {
            "type": "string"
          }
        },
        "type": {
          "description": "`number`, `integer`, `boolean`, `select` or `text`.",
          "type": "string"
        }
      }
    },
    "SourceLimits": {
      "description": "Limits of a source input.",
      "type": "object",
      "properties": {
        "encoding": {
          "description": "What the model accepts: `h264` (MP4), `aac` (M4A), `wav`, `png` or `jpeg`.",
          "default": "",
          "type": "string"
        },
        "maxSeconds": {
          "description": "Longest source in seconds (0: no limit).",
          "default": 0.0,
          "type": "number",
          "format": "double"
        },
        "maxShortSide": {
          "description": "Largest short side in pixels (0: no limit); bigger sources are downscaled.",
          "default": 0,
          "type": "integer",
          "format": "uint32",
          "minimum": 0.0
        }
      }
    }
  }
}
```
