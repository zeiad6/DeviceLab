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
          │                    │ violations
          │                    ▼
          ├─ repair prompt (violations listed) ──► attempt 2 ──► validate
          │                                              │ violations/error
          ▼                                              ▼
      fallback + warnings                    fallback + warnings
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
- `recommend_repair`, decided by the deterministic rules.

Serial numbers are already redacted in stored reports. Evidence payloads are
hashed and are not needed for prose.

## The contract

The system prompt tells the model, in order:

1. Use only the evidence JSON; never invent a device, test, measurement,
   finding or percentage.
2. Cite finding ids and test ids exactly as they appear.
3. Copy `recommend_repair`; do not decide it.
4. Percentages must be numbers present in the evidence.
5. A test that did not run is not a pass.
6. Write in the requested locale; Arabic must be Modern Standard Arabic.
7. Return one JSON object and nothing else.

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
- `temperature` 0.1, `max_tokens` 1,400, timeout 120 s, optional bearer token.
- No streaming, no tool calls, no conversation memory, one request per attempt.
- `crates/ai-engine/models/manifest.json` lists three GGUF models with
  parameter count, quantization, context size, licence, languages and a
  **null** SHA-256 until an operator pins one.
- Weights are never bundled or downloaded by DeviceLab. `devicelab ai models`
  lists entries, `ai pin` prints the size and hash of a file the operator
  obtained, `ai verify` compares a file with a pinned entry.
- `gemma-2-2b-it` is listed with its own licence and is never downloaded
  automatically.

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

`crates/ai-engine` has 16 tests: package projection, allowed percentages,
finding/test id sets, validator acceptance and each rejection class, fallback in
English and Arabic, manifest parsing and hash verification, and an HTTP client
test against a local mock server (no public network). The offline path was run
end to end:

```
devicelab ai compose report.json --no-model --locale ar
```

produced a complete Arabic narrative from the deterministic composer.

## Not shipped

- No bundled inference runtime or model weights.
- No automatic download or update of models.
- No quality benchmark for generated prose (BLEU, human rating, factual
  review). The validator checks structure and grounding, not writing quality.
- No multi-model comparison or consensus.
- No GPU offload management; that belongs to the operator's llama.cpp build.
