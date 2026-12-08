# AI architecture

DeviceLab uses a language model as an **explanation layer**, never as a judge.
Every verdict, score and recommendation is produced by deterministic Rust code
before any model is called. The model receives a sealed evidence package and
may only write prose that cites it. If no model is available, or its output
fails validation twice, a rule-based composer writes the narrative instead and
says so.

## Pipeline

```
report (sealed JSON)
   │
   ├─ EvidencePackage::from_report      ids, statuses, scores, findings,
   │                                    coverage, confidence, gaps, verdict
   │
   ├─ fallback(package, locale)         deterministic narrative, always works
   │
   └─ compose(client, config, package, locale)
          │  system prompt + evidence JSON
          ├─ attempt 1 ──► Narrative::validate ──► accept
          │                    │ violations or unparseable JSON
          │                    ▼
          ├─ repair prompt (violations or parse error, raw text appended)
          │                    └──► attempt 2 ──► validate ──► accept
          │                                        │ violations/error
          ▼                                        ▼
      fallback + warnings                  fallback + warnings
```

`Composition` records the source (`model` or `deterministic_fallback`), the
number of attempts, the model name if one answered, and every warning. A
missing model is not an error: `compose` returns a usable narrative and the CLI
exits 0.

## What the model receives

The evidence package is a strict projection of the report, not the whole file:

- run id, mode, simulation flag, created time;
- overall grade, score, coverage, confidence and provisional flag;
- per-component status, scores and executed/not-available/not-tested counts;
- findings with id, rule id, severity, component and bilingual titles;
- outcomes with test id, component, status and measured value;
- evidence gaps (what could not be measured and why);
- `recommend_repair`, decided by the deterministic rules;
- a `citation_ids` block with the exact finding and test ids the model may
  cite, so it does not have to extract UUIDs from prose-like structures.

Serial numbers are already redacted in stored reports. Evidence payloads are
hashed and are not needed for prose.

## The contract

The system prompt tells the model, in order:

1. Use only the evidence JSON; never invent a device, test, measurement,
   finding or percentage.
2. Cite finding ids and test ids exactly as they appear in `citation_ids`; use
   `[]` rather than guess an id.
3. Copy `recommend_repair`; do not decide it.
4. Percentages must be numbers present in the evidence.
5. A test that did not run is not a pass.
6. Write in the requested locale; Arabic must be Modern Standard Arabic.
7. Write exactly five sections, eight at most; keep the object under 900 words
   and each body under 90.
8. Return one JSON object and nothing else.

The expected shape is `Narrative { schema, locale, headline, summary, sections,
limitations, recommend_repair }`, with `sections[].finding_ids` and
`sections[].test_ids`.

## Validation

`Narrative::validate` returns **all** violations so the repair prompt can list
them. Rules, all covered by tests:

| Rule | Limit / behaviour |
|---|---|
| Schema | must equal 1 |
| Headline length | ≤ 160 characters |
| Summary length | ≤ 1,200 characters |
| Section body length | ≤ 2,400 characters |
| Sections | 1–8 |
| Limitations | ≤ 8 |
| Finding ids | every id must exist in the package |
| Test ids | every id must exist in the package |
| `recommend_repair` | must equal the package value exactly |
| Percentages | within ±1.0 of a percentage the evidence supports |
| Failure contradiction | banned absolute phrases ("no faults", "all tests passed", "everything passed", "device is healthy", "no issues", and Arabic equivalents) when the package contains a failure |
| Empty sections | rejected |

The percentage allow-list is derived from the package (scores, coverage,
confidence, measured values), so a model cannot round 33.3% to "about 90%" or
invent a battery health figure.

The validator cannot judge whether prose is *misleading* while staying within
the allowed facts. That residual risk is documented below.

## Deterministic fallback

`fallback(package, locale)` builds the same schema from rules:

- a headline from the grade and the overall score/coverage;
- executed vs planned counts, failure count, finding count, uncertainty from
  confidence, and the repair recommendation;
- one section per component, naming its status, score, executed count and the
  deterministic findings attached to it;
- explicit limitations, including the simulation banner when applicable.

English and Arabic are written natively; other locales fall back to English
prose with the locale tag recorded, rather than pretending to translate.

## Transport and model management

- OpenAI-compatible `POST /v1/chat/completions`; the default endpoint is
  `http://127.0.0.1:8080` (llama.cpp `llama-server` shape).
- `temperature` 0.1, `max_tokens` 1,400, optional bearer token. `ai compose
  --timeout` defaults to 900 s because CPU inference of a 2,238-token evidence
  prompt takes minutes; the old 120 s default reported a healthy server as a
  transport failure.
- Transport errors include the cause chain; reqwest's own message for a timeout
  is only "error sending request".
- No streaming, no tool calls, no conversation memory, one request per attempt.

### Model manifest and lifecycle

`crates/ai-engine/models/manifest.json` is schema 2 and pins two real files:

| Id | Params | Licence | Bytes | SHA-256 |
|---|---|---|---|---|
| `qwen2.5-1.5b-instruct-q4_k_m` | 1.5B | Apache-2.0 | 1,117,320,736 | `6a1a2eb6…9407e` |
| `qwen2.5-3b-instruct-q4_k_m` | 3B | Qwen Research License | 2,104,932,768 | `626b4a66…c62d` |

- `devicelab ai models` lists entries; `ai pin` prints the size and hash of an
  operator-supplied file; `ai verify` compares a file with its entry.
- `devicelab ai pull` downloads through `devicelab-downloader`: `.part` resume
  with a range request, full-file SHA-256, rename only on a match, delete on a
  mismatch. The 3B entry is refused without `--accept-license` because its
  licence is not Apache-2.0.
- `devicelab ai serve` starts the operator's own `llama-server` on loopback,
  waits for `/health`, writes stdout and stderr to one log, reports the log tail
  when startup fails, and kills the child on drop.
- No inference runtime and no weights are bundled. The operator supplies the
  `llama-server` binary; this is why there is no `unsafe` FFI layer.

A real pull was verified on 2026-12-08: the 1.0 GiB default model resumed from
an 84.6 MiB `.part`, matched its pinned SHA-256 and landed in
`/tmp/opencode/models`. A real `llama-server` (v8681) answered `/health` with
`{"status":"ok"}`.

## Privacy

- Nothing is sent anywhere unless `devicelab ai compose` runs without
  `--no-model`.
- The endpoint is operator-supplied. A local endpoint keeps the evidence on the
  machine; pointing it at a remote service is egress and is the operator's
  decision.
- No API key is stored by DeviceLab; the optional token is a CLI argument.
- Reports never contain the model endpoint or token.

## Threat model

| Threat | Mitigation | Residual risk |
|---|---|---|
| Hallucinated test, finding or percentage | ids checked against the package; percentages allow-listed | A false statement built only from true facts can still mislead |
| Model flips the repair verdict | exact equality with `recommend_repair` | None observed; tested |
| Model claims success despite a failure | banned-phrase check when a failure exists | Paraphrases outside the list can slip through |
| Prompt injection in report strings | the model has no tools and cannot change deterministic fields; ids still validated | Injected text may distort prose quality; it cannot alter scores |
| Model server compromised | plain HTTP to localhost; optional token | A local attacker can read evidence on loopback |
| Model output is too long or malformed | length limits, JSON parse failure → repair → fallback | None: fallback always exists |
| Silent reliance on a model | `source`, `attempts`, `model` and warnings are serialised | A caller that ignores the field can misreport the source |

## Failure behaviour

| Situation | Result |
|---|---|
| No model running | fallback, `source: deterministic_fallback`, attempt error in warnings, exit 0 |
| Model returns non-JSON | repair attempt; then fallback |
| Model returns valid JSON with a bad id | repair attempt; then fallback |
| Model repeats the violation | second rejection; fallback with both violations listed |
| `--no-model` | fallback immediately, no network call |
| Unknown locale for fallback prose | English body tagged with the requested locale |

## Tests

`crates/ai-engine` covers package projection, allowed percentages, finding/test
id sets, validator acceptance and each rejection class, fallback in English and
Arabic, malformed JSON followed by a successful repair, manifest parsing and
hash verification, model directory rules and an HTTP client test against a local
mock server (no public network).

### Recorded runs

Both runs used report `f8a59d71-0853-47d6-8808-8d5fc9f044de.json` (simulated
healthy laptop, 14 of 17 planned tests with a verdict) on 2026-12-08.

```
devicelab ai compose report.json --no-model --locale ar
→ source: deterministic_fallback, 1 attempt, Arabic five-section narrative
```

```
devicelab ai compose report.json --locale en \
    --endpoint http://127.0.0.1:8099 \
    --model qwen2.5-1.5b-instruct-q4_k_m --timeout 1800
→ source: model, 2 attempts, qwen2.5-1.5b-instruct-q4_k_m.gguf
→ attempt 1 rejected: sections: at most 8 sections are allowed
→ attempt 2: 5 sections, five cited test ids, recommend_repair false
```

The retry proves the repair loop on real model output instead of a mock: the
first answer produced ten sections, the repair prompt restated the bound, and
the second answer passed validation. The prose was terse and repeated the
package's confidence values; this is recorded as a quality limitation, not
presented as a writing sample. CPU inference took 20m51s for this report.

## Not shipped

- No bundled inference runtime or model weights; `ai pull` is explicit.
- No automatic model update, and no model-quality benchmark.
- No quality benchmark for generated prose (BLEU, human rating, factual
  review). The validator checks structure and grounding, not writing quality.
- No multi-model comparison or consensus.
- No GPU offload management; that belongs to the operator's llama.cpp build.
