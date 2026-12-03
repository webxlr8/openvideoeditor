# `ove generate`

Generation with the person's own provider keys: new media from a prompt, AI actions on clips that are already on the
timeline, and AI transitions. The models, their modes, limits, prices and actions come from the model catalog
(`docs/spec/generation-catalog.md`).

Nothing is spent without `--yes`. `--dry-run` shows the plan and the estimate and spends nothing. A pending placeholder
goes on the timeline first (one revision), and the result fills it when the job finishes (another revision).

```sh
ove generate image|video|voice|music|sfx <project> <prompt> [--model <id>] [--yes] [--dry-run] [--no-wait]
ove generate action <kind> <project> --item <id> [--model <id>] [--replace] [--range-only | --whole-media]
                    [--prompt <text>] [--audio <media|file>] [--language <code>] [--voice <name>] [--aspect <ratio>]
                    [--resolution <res>] [--draft] [--yes] [--dry-run] [--no-wait] [--json]
ove generate transition <project> --track <id> --at <seconds> [--fit trim|speed] [--yes] [--dry-run] [--json]
ove generate models [--kind <kind>] [--refresh] [--json]
ove generate status <job> [--wait] [--cancel]
ove generate list <project>
```

## Models

`ove generate models` lists the catalog: each model's id, kind, label, list price and the actions it does. `--refresh`
checks for a newer signed catalog now (Settings → Generation → Model catalog sets the address or a local file and the
trusted keys; refresh is off by default). Prices are list prices with the date they were checked; the provider bills
the person.

```sh
ove generate models --kind video                                          # exit 0
ove generate models --refresh --json                                      # exit 0
```

## AI actions on a clip

`<kind>` is one of these actions:

| Action | What it does | Result |
| --- | --- | --- |
| `upscale` | Restores detail at a higher resolution | A take above the clip |
| `reframe` | Extends the picture to another aspect (`--aspect`) | A take above the clip |
| `lipsync` | Matches the mouth to new speech (`--audio`) | A take above the clip |
| `edit` | Changes the clip as the prompt says (`--prompt`) | A take above the clip |
| `rerun` | Runs a generated clip's request again | A take above the clip |
| `enhance` | Finishes a draft at full quality | A take above the clip |
| `v2sfx` | Sound effects that fit the picture | An audio lane at the clip's span |
| `v2music` | Music that fits the picture | An audio lane at the clip's span |
| `dub` | The speech in another language (`--language`) | An audio lane at the clip's span |
| `cleanup` | The speech without background noise | An audio lane at the clip's span |
| `voicechange` | The speech in another voice (`--voice`) | An audio lane at the clip's span |
| `voiceclone` | A provider voice from the clip's speech (`--consent`, `--name`) | A voice, no media |

- A take is a placeholder on the lane directly above the clip, over the same span. The clip is unchanged. With
  `--replace`, the clip's media is swapped when the job finishes, and its speed, transform, effects and volume stay.
- Only the clip's visible range is sent (`--range-only`, the default); `--whole-media` sends all of it. The clip is
  downscaled and transcoded to what the model accepts and uploaded to the provider's storage with the person's key.
- An action that does not fit the clip is refused with the reason (for example, lip sync on an image: "needs a video
  clip"). An unknown item is refused with its id. Nothing is spent.
- Cloning a voice needs `--consent`: you are the speaker, or you have their permission. It never runs on `--yes`:
  it waits as a job until the person confirms it in the app's Generate panel, which then runs the clone.

```sh
ove generate action upscale Promo --item i_clip --dry-run --json          # exit 0
ove generate action upscale Promo --item i_clip                           # exit 1
ove generate action reframe Promo --item i_clip --aspect 9:16 --replace --dry-run   # exit 0
ove generate action dub Promo --item i_clip --language es --dry-run       # exit 0
ove generate action upscale Promo --item i_nope --yes                     # exit 1
```

## AI transitions

A transition fills a gap of at most 15 s on a video track, or bridges a cut, with a clip generated from the frame
before and the frame after. `--fit trim` (the default) asks for the shortest length that covers the gap and trims the
result to it, so motion is not distorted; `--fit speed` changes the result's speed so it fills the gap exactly. At a cut,
half a second is taken from each side. If a clip is put in the gap while the job runs, the result lands on the lane
above instead.

```sh
ove generate transition Promo --track t_v --at 5 --fit trim --dry-run      # exit 0
ove generate transition Promo --track t_v --at 20 --yes                    # exit 1
```

## Budgets

Every paid call has an estimate. The project's generation jobs are its spend ledger: each records the estimate, who
asked and how it ended (done, failed, cancelled, waiting, declined). Settings → Activity and usage shows it with the
project's budget; the estimates are not the provider's bill, which is on the provider's usage page.

A request that would take the project over its budget, or an agent session over its limit (Settings → Generation),
is not refused and not sent: it is saved as a job that waits for the person to confirm or decline it in the app's
Generate panel, whoever asked. `ove generate` then exits 0 with `needsConfirmation` in its result; an agent's tool call
returns the status `needsConfirmation` and follows the job with `generation_status`.
