//! 규칙 DB에 없는 파일만 사용자가 동의하면 Claude API로 설명을 받는다.
//! 보내는 내용: 사용자 이름을 가린 경로, 크기, 마지막 수정 후 경과 일수. 파일 내용은 보내지 않는다.

use std::path::Path;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use sizelens_core::{redact::redact_path, Action, Explanation, Safety};

const MODEL: &str = "claude-haiku-5-5";
const API_URL: &str = "https://api.anthropic.com/v1/messages";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiPayload {
    pub path: String,
    pub size_bytes: u64,
    pub allocated_bytes: u64,
    pub days_since_modified: Option<u64>,
}

pub fn home_dir() -> Option<String> {
    std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .ok()
}

/// 실제로 전송될 내용을 만든다. UI는 이걸 그대로 보여 주고 동의를 받는다.
pub fn build_payload(path: &str) -> Result<AiPayload, String> {
    let p = Path::new(path);
    let meta = std::fs::symlink_metadata(p).map_err(|e| format!("파일 정보를 읽을 수 없습니다: {e}"))?;
    let days = meta
        .modified()
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .map(|d| d.as_secs() / 86_400);
    Ok(AiPayload {
        path: redact_path(path, home_dir().as_deref()),
        size_bytes: meta.len(),
        allocated_bytes: sizelens_core::disk::allocated_size(p, &meta),
        days_since_modified: days,
    })
}

const SYSTEM_PROMPT: &str = r#"너는 Windows PC의 디스크 정리 도우미다. 사용자가 큰 파일 하나의 경로와 크기를 준다.
이 파일이 어떤 프로그램의 무엇인지, 지우면 어떻게 되는지, 어떻게 정리하는 게 맞는지 한국어로 알려 줘라.

규칙:
- 경로의 %USERPROFILE% 와 <user> 는 사용자 이름을 가린 것이다.
- 확실하지 않으면 추측이라고 description에 밝히고 safety를 caution 이상으로 둔다.
- 프로그램 본체·시스템 파일·가상 디스크처럼 직접 지우면 안 되는 것은 앱 제거나 앱 내 메뉴를 안내한다.
- 출력은 아래 JSON 객체 하나만. 다른 텍스트 금지.

{"title": "정체 한 줄", "description": "무엇이고 지우면 어떻게 되는지 2~3문장", "safety": "safe|caution|danger|protected", "action": "delete|uninstall|app_setting|system_tool|review", "how": "구체적인 처리 방법 1~2문장"}"#;

#[derive(Deserialize)]
struct ApiResponse {
    content: Vec<ContentBlock>,
}
#[derive(Deserialize)]
struct ContentBlock {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    text: String,
}

#[derive(Deserialize)]
struct AiAnswer {
    title: String,
    description: String,
    safety: Safety,
    action: Action,
    how: String,
}

pub async fn explain(payload: &AiPayload, api_key: &str) -> Result<Explanation, String> {
    let user_msg = serde_json::to_string_pretty(payload).map_err(|e| e.to_string())?;
    let body = serde_json::json!({
        "model": MODEL,
        "max_tokens": 700,
        "system": SYSTEM_PROMPT,
        "messages": [{ "role": "user", "content": user_msg }]
    });

    let res = reqwest::Client::new()
        .post(API_URL)
        .header("x-api-key", api_key.trim())
        .header("anthropic-version", "2023-06-01")
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("API에 연결하지 못했습니다: {e}"))?;

    let status = res.status();
    if !status.is_success() {
        let detail = res.text().await.unwrap_or_default();
        return Err(match status.as_u16() {
            401 => "API 키가 올바르지 않습니다.".into(),
            429 => "요청이 너무 많습니다. 잠시 후 다시 시도하세요.".into(),
            _ => format!("API 오류 {status}: {}", detail.chars().take(300).collect::<String>()),
        });
    }

    let api: ApiResponse = res.json().await.map_err(|e| format!("응답 형식 오류: {e}"))?;
    let text: String = api
        .content
        .into_iter()
        .filter(|b| b.kind == "text")
        .map(|b| b.text)
        .collect();
    let json = extract_json_object(&text).ok_or("AI 응답에서 JSON을 찾지 못했습니다.")?;
    let a: AiAnswer = serde_json::from_str(json).map_err(|e| format!("AI 응답 해석 실패: {e}"))?;

    Ok(Explanation {
        rule_id: None,
        title: a.title,
        description: a.description,
        // AI가 safe라고 해도 규칙 기반보다 한 단계 보수적으로 표시
        safety: if a.safety == Safety::Safe { Safety::Caution } else { a.safety },
        action: a.action,
        how: a.how,
        in_app_delete: a.safety != Safety::Protected,
        source: "ai".into(),
    })
}

fn extract_json_object(s: &str) -> Option<&str> {
    let start = s.find('{')?;
    let end = s.rfind('}')?;
    (end > start).then(|| &s[start..=end])
}
