//! OpenAI-compatible client for a local model, plus the composition pipeline.
//!
//! The default transport is llama.cpp's `llama-server`, which speaks the same
//! `/v1/chat/completions` shape as OpenAI. Nothing else is assumed: no cloud
//! endpoint, no key, no streaming. The model is asked for JSON, the JSON is
//! validated against the evidence package, and any failure falls back to the
//! rule-based composer after one repair attempt.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{AiError, EvidencePackage, Narrative, fallback};

/// Connection settings for a local model server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LlmConfig {
    /// Base URL, for example `http://127.0.0.1:8080`.
    pub endpoint: String,
    /// Model name reported to the server; llama.cpp ignores it.
    pub model: String,
    /// Optional bearer token for a server started with `--api-key`.
    pub api_key: Option<String>,
    pub temperature: f32,
    pub max_tokens: u32,
    pub timeout_secs: u64,
}

impl Default for LlmConfig {
    fn default() -> Self {
        Self {
            endpoint: "http://127.0.0.1:8080".to_owned(),
            model: "devicelab-local".to_owned(),
            api_key: None,
            temperature: 0.1,
            max_tokens: 1_400,
            timeout_secs: 120,
        }
    }
}

impl LlmConfig {
    #[must_use]
    pub fn timeout(&self) -> Duration {
        Duration::from_secs(self.timeout_secs.max(1))
    }
}

/// Where the prose came from. Serialised so a report can state it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NarrativeSource {
    /// A model produced text that passed evidence validation.
    Model,
    /// Deterministic rules produced the text; no model was used.
    DeterministicFallback,
}

/// The narrative plus its provenance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Composition {
    pub narrative: Narrative,
    pub source: NarrativeSource,
    /// Model calls made, including the repair attempt.
    pub attempts: u8,
    pub model: Option<String>,
    /// Why a fallback happened, or what the model got wrong first.
    pub warnings: Vec<String>,
}

impl Composition {
    #[must_use]
    pub fn is_model_generated(&self) -> bool {
        self.source == NarrativeSource::Model
    }
}

#[derive(Debug, Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    messages: Vec<ChatMessage>,
    temperature: f32,
    max_tokens: u32,
    stream: bool,
    response_format: ResponseFormat,
}

#[derive(Debug, Serialize)]
struct ChatMessage {
    role: &'static str,
    content: String,
}

#[derive(Debug, Serialize)]
struct ResponseFormat {
    #[serde(rename = "type")]
    kind: &'static str,
}

#[derive(Debug, Deserialize)]
struct ChatResponse {
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    choices: Vec<Choice>,
}

#[derive(Debug, Deserialize)]
struct Choice {
    #[serde(default)]
    message: Option<ResponseMessage>,
}

#[derive(Debug, Deserialize)]
struct ResponseMessage {
    #[serde(default)]
    content: Option<String>,
}

/// The contract the model must follow. Kept short: a long prompt is a place
/// for the model to get lost.
#[must_use]
pub fn system_prompt() -> &'static str {
    r#"You are the explanation layer of DeviceLab, a hardware diagnostic tool.
The deterministic engine has already decided every verdict. You only explain.

Rules:
1. Use only the evidence JSON in the user message. Never invent a device, a test, a measurement, a finding or a percentage.
2. Cite finding ids in section.finding_ids and test ids in section.test_ids. Use them exactly as they appear in the evidence. If you are not certain of an id, use an empty list: never guess.
3. Set recommend_repair to the exact value of evidence.recommend_repair. Do not decide it yourself.
4. Percentages you write must be numbers present in the evidence (score, coverage, confidence, or a measurement).
5. If a test did not run, say so and do not treat it as a pass.
6. Write in the requested locale. Arabic must be Modern Standard Arabic.
7. Write exactly five sections. Eight is the hard maximum. A survey has four
   to six areas of interest; do not split one area into several sections.
8. Keep the whole object under 900 words. Each section body is at most 90
   words. Never repeat the summary in a section.
9. Return one JSON object and nothing else.

Shape:
{"schema":1,"locale":"en","headline":"...","summary":"...",
 "sections":[{"title":"...","body":"...","finding_ids":["<uuid>"],"test_ids":["<id>"]}],
 "limitations":["..."],"recommend_repair":false}"#
}

/// The user message: the package, serialised, with the requested locale.
#[must_use]
pub fn user_payload(package: &EvidencePackage, locale: &str) -> String {
    let payload = json!({
        "locale": locale,
        "citation_ids": {
            "finding_ids": package.finding_ids(),
            "test_ids": package.test_ids(),
        },
        "evidence": package,
    });
    serde_json::to_string_pretty(&payload)
        .unwrap_or_else(|error| format!("{{\"error\":\"package serialisation failed: {error}\"}}"))
}

/// Ask a local model for a narrative, validate it, and fall back when needed.
///
/// This function does not return an error for a missing or broken model: an
/// operator without a model still gets a usable, honest narrative. Transport
/// and validation failures are recorded in [`Composition::warnings`].
pub async fn compose(
    client: &reqwest::Client,
    config: &LlmConfig,
    package: &EvidencePackage,
    locale: &str,
) -> Composition {
    let mut messages = vec![
        ChatMessage {
            role: "system",
            content: system_prompt().to_owned(),
        },
        ChatMessage {
            role: "user",
            content: user_payload(package, locale),
        },
    ];
    let mut attempts = 0u8;
    let mut warnings = Vec::new();
    let mut last_model: Option<String> = None;

    for attempt in 0..2u8 {
        attempts = attempt + 1;
        match request_once(client, config, &messages).await {
            Ok(Attempt::Malformed { error, raw }) => {
                warnings.push(format!("attempt {attempts} rejected: {error}"));
                if attempt == 0 {
                    messages.push(ChatMessage {
                        role: "assistant",
                        content: raw,
                    });
                    messages.push(ChatMessage {
                        role: "user",
                        content: format!(
                            "That response could not be parsed as the required JSON shape: {error}. \
                             Return one JSON object only, with the exact keys from the shape in the \
                             system prompt. Use [] for finding_ids or test_ids when you are not \
                             certain of an id."
                        ),
                    });
                }
            }
            Ok(Attempt::Narrative(narrative, model)) => {
                last_model = model.or(last_model);
                match narrative.validate(package) {
                    Ok(()) => {
                        return Composition {
                            narrative,
                            source: NarrativeSource::Model,
                            attempts,
                            model: last_model,
                            warnings,
                        };
                    }
                    Err(violations) => {
                        let listed = violations
                            .iter()
                            .map(ToString::to_string)
                            .collect::<Vec<_>>()
                            .join("; ");
                        warnings.push(format!("attempt {attempts} rejected: {listed}"));
                        if attempt == 0 {
                            messages.push(ChatMessage {
                                role: "assistant",
                                content: narrative.to_json(),
                            });
                            messages.push(ChatMessage {
                                role: "user",
                                content: format!(
                                    "That narrative was rejected by evidence validation: {listed}. \
                                     Write exactly five sections (eight at most) and return \
                                     corrected JSON only."
                                ),
                            });
                        }
                    }
                }
            }
            Err(error) => {
                warnings.push(format!("attempt {attempts} failed: {error}"));
                break;
            }
        }
    }

    warnings.push(
        "No model narrative passed validation; the deterministic fallback was used.".to_owned(),
    );
    Composition {
        narrative: fallback(package, locale),
        source: NarrativeSource::DeterministicFallback,
        attempts,
        model: last_model,
        warnings,
    }
}

enum Attempt {
    Narrative(Narrative, Option<String>),
    /// The model answered, but not with JSON that fits the shape. The raw
    /// text goes back to the model so the repair attempt can correct it.
    Malformed {
        error: String,
        raw: String,
    },
}

async fn request_once(
    client: &reqwest::Client,
    config: &LlmConfig,
    messages: &[ChatMessage],
) -> Result<Attempt, AiError> {
    let url = format!(
        "{}/v1/chat/completions",
        config.endpoint.trim_end_matches('/')
    );
    let request = ChatRequest {
        model: &config.model,
        messages: messages
            .iter()
            .map(|message| ChatMessage {
                role: message.role,
                content: message.content.clone(),
            })
            .collect(),
        temperature: config.temperature,
        max_tokens: config.max_tokens,
        stream: false,
        response_format: ResponseFormat {
            kind: "json_object",
        },
    };

    let mut builder = client.post(&url).json(&request).timeout(config.timeout());
    if let Some(key) = &config.api_key {
        builder = builder.bearer_auth(key);
    }
    let response = builder
        .send()
        .await
        .map_err(|error| AiError::Transport(describe(&error)))?;

    let status = response.status();
    let body = response
        .text()
        .await
        .map_err(|error| AiError::Transport(error.to_string()))?;
    if !status.is_success() {
        return Err(AiError::Http {
            status: status.as_u16(),
            body: truncate(&body, 400),
        });
    }

    let parsed: ChatResponse = serde_json::from_str(&body)
        .map_err(|error| AiError::InvalidJson(format!("completion envelope: {error}")))?;
    let content = parsed
        .choices
        .first()
        .and_then(|choice| choice.message.as_ref())
        .and_then(|message| message.content.as_deref())
        .ok_or(AiError::Empty)?;
    if content.len() > 64 * 1024 {
        return Err(AiError::InvalidJson("narrative is oversized".to_owned()));
    }

    let json_text = extract_json(content);
    let narrative: Narrative = match serde_json::from_str(json_text) {
        Ok(narrative) => narrative,
        Err(error) => {
            return Ok(Attempt::Malformed {
                error: format!("narrative: {error}"),
                raw: truncate(content, 16_000),
            });
        }
    };
    Ok(Attempt::Narrative(narrative, parsed.model))
}

/// Models sometimes wrap JSON in a fenced block despite instructions.
fn extract_json(content: &str) -> &str {
    let trimmed = content.trim();
    let start = trimmed.find('{');
    let end = trimmed.rfind('}');
    match (start, end) {
        (Some(start), Some(end)) if start < end => &trimmed[start..=end],
        _ => trimmed,
    }
}

fn truncate(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(limit).collect();
    out.push('…');
    out
}

/// Flatten an error and its causes, because reqwest's top-level message for a
/// timeout is only "error sending request".
fn describe(error: &dyn std::error::Error) -> String {
    let mut message = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        message.push_str(": ");
        message.push_str(&cause.to_string());
        source = cause.source();
    }
    message
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use super::*;
    use crate::NARRATIVE_SCHEMA;
    use crate::{MAX_LIMITATIONS, PackageComponent, PackageFinding, PackageOutcome};
    use devicelab_common::{Component, RiskLevel, TestStatus};
    use uuid::Uuid;

    fn package() -> EvidencePackage {
        let finding = PackageFinding {
            id: Uuid::new_v4(),
            rule_id: "RULE-TEST".to_owned(),
            component: Component::Battery,
            severity: RiskLevel::High,
            confidence: 0.9,
            title_en: "Battery health is low".to_owned(),
            title_ar: "صحة البطارية منخفضة".to_owned(),
            detail_en: "Capacity is below design.".to_owned(),
            detail_ar: "السعة أقل من التصميم.".to_owned(),
            test_ids: vec!["battery.health".to_owned()],
            evidence_ids: vec![Uuid::new_v4()],
        };
        EvidencePackage {
            report_id: Uuid::new_v4(),
            device_label: "Test Laptop".to_owned(),
            platform: "linux".to_owned(),
            simulation: false,
            grade_en: "Needs attention".to_owned(),
            grade_ar: "يحتاج انتباهاً".to_owned(),
            overall: Some(62.5),
            coverage: 0.5,
            confidence: 0.5,
            provisional: false,
            recommend_repair: true,
            components: vec![PackageComponent {
                component: Component::Battery,
                status: "FAIL".to_owned(),
                score: Some(0.0),
                confidence: 0.8,
                executed: 2,
                passed: 1,
                warnings: 0,
                failed: 1,
                not_available: 0,
                not_tested: 0,
            }],
            findings: vec![finding],
            outcomes: vec![PackageOutcome {
                test_id: "battery.health".to_owned(),
                component: Component::Battery,
                status: TestStatus::Fail,
                measurement: Some("health_percent = 62.500 %".to_owned()),
                note: None,
            }],
            evidence_gaps: Vec::new(),
            limitations: vec!["One device only.".to_owned()],
        }
    }

    fn valid_narrative(package: &EvidencePackage) -> Narrative {
        Narrative {
            schema: NARRATIVE_SCHEMA,
            locale: "en".to_owned(),
            headline: "Battery health is low".to_owned(),
            summary: "The battery failed on 50.0% coverage.".to_owned(),
            sections: vec![crate::NarrativeSection {
                title: "Battery".to_owned(),
                body: "Health measured 62.5%.".to_owned(),
                finding_ids: vec![package.findings[0].id],
                test_ids: vec!["battery.health".to_owned()],
            }],
            limitations: vec!["One device only.".to_owned()],
            recommend_repair: true,
        }
    }

    /// A one-shot HTTP server that always returns the same completion.
    fn serve(narrative: &Narrative, connections: usize) -> String {
        let content = serde_json::to_string(narrative).unwrap();
        let body = json!({
            "model": "mock-model",
            "choices": [{"message": {"role": "assistant", "content": content}}]
        })
        .to_string();
        serve_raw(&body, connections)
    }

    fn serve_raw(body: &str, connections: usize) -> String {
        serve_responses(vec![body.to_owned(); connections])
    }

    fn serve_responses(bodies: Vec<String>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for body in bodies {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut data = Vec::new();
                let mut buffer = [0u8; 8192];
                let mut header_end = None;
                loop {
                    match stream.read(&mut buffer) {
                        Ok(0) | Err(_) => break,
                        Ok(read) => {
                            data.extend_from_slice(&buffer[..read]);
                            if header_end.is_none() {
                                header_end = data
                                    .windows(4)
                                    .position(|window| window == b"\r\n\r\n")
                                    .map(|position| position + 4);
                            }
                            if let Some(end) = header_end {
                                let head =
                                    String::from_utf8_lossy(&data[..end]).to_ascii_lowercase();
                                let length = head
                                    .lines()
                                    .find_map(|line| {
                                        line.strip_prefix("content-length:")
                                            .map(|value| value.trim().parse::<usize>().unwrap_or(0))
                                    })
                                    .unwrap_or(0);
                                if data.len() >= end + length {
                                    break;
                                }
                            }
                        }
                    }
                }
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        format!("http://{address}")
    }

    fn config(endpoint: String) -> LlmConfig {
        LlmConfig {
            endpoint,
            timeout_secs: 5,
            ..LlmConfig::default()
        }
    }

    #[tokio::test]
    async fn a_valid_model_narrative_is_accepted() {
        let package = package();
        let endpoint = serve(&valid_narrative(&package), 1);
        let composition = compose(&reqwest::Client::new(), &config(endpoint), &package, "en").await;
        assert_eq!(composition.source, NarrativeSource::Model);
        assert_eq!(composition.attempts, 1);
        assert_eq!(composition.model.as_deref(), Some("mock-model"));
        assert!(
            composition.warnings.is_empty(),
            "{:?}",
            composition.warnings
        );
    }

    #[tokio::test]
    async fn an_invalid_narrative_is_retried_then_replaced_by_the_fallback() {
        let package = package();
        let mut invalid = valid_narrative(&package);
        invalid.sections[0].finding_ids = vec![Uuid::new_v4()];
        let endpoint = serve(&invalid, 2);
        let composition = compose(&reqwest::Client::new(), &config(endpoint), &package, "en").await;
        assert_eq!(composition.source, NarrativeSource::DeterministicFallback);
        assert_eq!(composition.attempts, 2);
        assert!(
            composition
                .warnings
                .iter()
                .any(|line| line.contains("rejected"))
        );
        assert!(composition.narrative.validate(&package).is_ok());
        assert!(composition.narrative.limitations.len() <= MAX_LIMITATIONS);
    }

    fn envelope(content: &str) -> String {
        json!({
            "model": "mock-model",
            "choices": [{"message": {"role": "assistant", "content": content}}]
        })
        .to_string()
    }

    #[tokio::test]
    async fn malformed_json_is_repaired_on_the_second_attempt() {
        let package = package();
        let valid = serde_json::to_string(&valid_narrative(&package)).unwrap();
        let endpoint = serve_responses(vec![envelope("this is not JSON at all"), envelope(&valid)]);
        let composition = compose(&reqwest::Client::new(), &config(endpoint), &package, "en").await;
        assert_eq!(composition.source, NarrativeSource::Model);
        assert_eq!(composition.attempts, 2);
        assert!(
            composition
                .warnings
                .iter()
                .any(|line| line.contains("could not be parsed") || line.contains("rejected")),
            "{:?}",
            composition.warnings
        );
        assert!(composition.narrative.validate(&package).is_ok());
    }

    #[tokio::test]
    async fn a_dead_model_falls_back_without_an_error() {
        let package = package();
        // Bind and drop to get a port that is certainly closed.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        drop(listener);
        let composition = compose(&reqwest::Client::new(), &config(endpoint), &package, "ar").await;
        assert_eq!(composition.source, NarrativeSource::DeterministicFallback);
        assert_eq!(composition.attempts, 1);
        assert!(composition.narrative.headline.contains("الدرجة الكلية"));
    }

    #[tokio::test]
    async fn fenced_json_is_accepted() {
        let package = package();
        let content = format!(
            "```json\n{}\n```",
            serde_json::to_string(&valid_narrative(&package)).unwrap()
        );
        let body = json!({
            "choices": [{"message": {"content": content}}]
        })
        .to_string();
        let endpoint = serve_raw(&body, 1);
        let composition = compose(&reqwest::Client::new(), &config(endpoint), &package, "en").await;
        assert_eq!(composition.source, NarrativeSource::Model);
    }

    #[test]
    fn the_prompt_contains_the_package_and_the_locale() {
        let package = package();
        let payload = user_payload(&package, "ar");
        assert!(payload.contains("\"locale\": \"ar\""));
        assert!(payload.contains("battery.health"));
        assert!(payload.contains("recommend_repair"));
    }
}
