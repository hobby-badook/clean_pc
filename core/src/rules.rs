use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use serde::{Deserialize, Serialize};

use crate::normalize_path;

/// 지워도 되는 정도.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Safety {
    /// 지워도 문제없음 (캐시, 임시 파일 등 다시 생기거나 다시 받을 수 있음)
    Safe,
    /// 지울 수 있지만 무엇을 잃는지 알고 지워야 함
    Caution,
    /// 지우면 데이터가 크게 사라짐 (VM 디스크, WSL 배포판 등)
    Danger,
    /// 시스템이 쓰는 파일. 직접 지우면 안 됨
    Protected,
    /// 규칙에 없음
    Unknown,
}

/// 권장 처리 방법의 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    /// 파일을 지우면 됨 (휴지통)
    Delete,
    /// 해당 프로그램을 제거해야 함
    Uninstall,
    /// 앱 안의 설정·메뉴로 정리
    AppSetting,
    /// Windows 설정·명령어로 정리
    SystemTool,
    /// 개인 파일. 사용자가 직접 판단
    Review,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Explanation {
    pub rule_id: Option<String>,
    /// 정체 (한 줄)
    pub title: String,
    /// 무엇이고, 지우면 어떻게 되는지
    pub description: String,
    pub safety: Safety,
    pub action: Action,
    /// 구체적인 처리 방법
    pub how: String,
    /// 이 앱에서 휴지통으로 보내는 걸 허용할지
    pub in_app_delete: bool,
    /// "rule" | "default" | "ai"
    pub source: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawRule {
    id: String,
    patterns: Vec<String>,
    title: String,
    description: String,
    safety: Safety,
    action: Action,
    how: String,
    #[serde(default = "default_true")]
    in_app_delete: bool,
}

fn default_true() -> bool {
    true
}

/// 경로 패턴 → 설명. 위에 있는 규칙이 우선한다.
pub struct RuleSet {
    rules: Vec<RawRule>,
    set: GlobSet,
    /// glob 인덱스 → 규칙 인덱스
    owner: Vec<usize>,
}

impl RuleSet {
    /// 바이너리에 포함된 기본 규칙.
    pub fn builtin() -> Self {
        Self::from_json(include_str!("../rules.json")).expect("내장 규칙 파싱 실패")
    }

    pub fn from_json(json: &str) -> Result<Self, String> {
        let mut rules: Vec<RawRule> = serde_json::from_str(json).map_err(|e| e.to_string())?;
        let mut builder = GlobSetBuilder::new();
        let mut owner = Vec::new();
        for (i, r) in rules.iter_mut().enumerate() {
            if r.safety == Safety::Protected {
                r.in_app_delete = false; // 데이터 실수로 보호 파일이 삭제 허용되는 일 방지
            }
            for p in &r.patterns {
                let glob = GlobBuilder::new(&p.to_lowercase())
                    .literal_separator(true)
                    .build()
                    .map_err(|e| format!("규칙 {} 패턴 {p}: {e}", r.id))?;
                builder.add(glob);
                owner.push(i);
            }
        }
        let set = builder.build().map_err(|e| e.to_string())?;
        Ok(Self { rules, set, owner })
    }

    pub fn len(&self) -> usize {
        self.rules.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// 경로에 맞는 첫 번째 규칙의 설명. 없으면 기본 설명.
    pub fn explain(&self, path: &str) -> Explanation {
        let norm = normalize_path(path);
        let best = self
            .set
            .matches(&norm)
            .into_iter()
            .map(|g| self.owner[g])
            .min();
        match best {
            Some(i) => {
                let r = &self.rules[i];
                Explanation {
                    rule_id: Some(r.id.clone()),
                    title: r.title.clone(),
                    description: r.description.clone(),
                    safety: r.safety,
                    action: r.action,
                    how: r.how.clone(),
                    in_app_delete: r.in_app_delete,
                    source: "rule".into(),
                }
            }
            None => Explanation {
                rule_id: None,
                title: "알려진 규칙 없음".into(),
                description: "어떤 프로그램이 만든 파일인지 규칙 DB에 없습니다. \
                    폴더 이름으로 어느 프로그램 것인지 확인하거나, AI 설명을 요청해 보세요."
                    .into(),
                safety: Safety::Unknown,
                action: Action::Review,
                how: "확실하지 않으면 지우지 마세요. 휴지통으로 보낸 뒤 며칠 써 보고 문제가 없을 때 비우는 방법도 있습니다.".into(),
                in_app_delete: true,
                source: "default".into(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rs() -> RuleSet {
        RuleSet::builtin()
    }

    #[test]
    fn builtin_parses() {
        assert!(rs().len() > 20);
    }

    #[test]
    fn play_games_image() {
        let e = rs().explain(
            r"C:\Users\m2517\AppData\Local\Google\Play Games\userdata_13s24blf.c5l\avd\userdata.img",
        );
        assert_eq!(e.rule_id.as_deref(), Some("google_play_games"));
        assert_eq!(e.safety, Safety::Caution);
    }

    #[test]
    fn system_files_are_protected() {
        for p in [r"C:\hiberfil.sys", r"D:\pagefile.sys", r"C:\Windows\WinSxS\amd64_x\big.dll"] {
            let e = rs().explain(p);
            assert_eq!(e.safety, Safety::Protected, "{p}");
            assert!(!e.in_app_delete, "{p}");
        }
    }

    #[test]
    fn first_rule_wins() {
        // 브라우저 캐시는 브라우저 프로필 규칙보다 먼저 와야 한다
        let e = rs().explain(
            r"C:\Users\a\AppData\Local\Google\Chrome\User Data\Default\Cache\Cache_Data\f_000123",
        );
        assert_eq!(e.rule_id.as_deref(), Some("browser_cache"));
        let e = rs().explain(r"C:\Users\a\AppData\Local\Google\Chrome\User Data\Default\History");
        assert_eq!(e.rule_id.as_deref(), Some("browser_profile"));
    }

    #[test]
    fn ml_caches() {
        let e = rs().explain(r"C:\Users\a\.cache\huggingface\hub\models--x\blobs\abc");
        assert_eq!(e.rule_id.as_deref(), Some("huggingface_cache"));
        let e = rs().explain(r"D:\exp\run3\checkpoints\epoch=10.ckpt");
        assert_eq!(e.rule_id.as_deref(), Some("model_weights"));
    }

    #[test]
    fn unknown_falls_back() {
        let e = rs().explain(r"E:\random\thing.bin");
        assert_eq!(e.safety, Safety::Unknown);
        assert_eq!(e.source, "default");
    }

    #[test]
    fn rules_are_well_formed() {
        let set = rs();
        let mut ids = std::collections::HashSet::new();
        for r in &set.rules {
            assert!(ids.insert(r.id.clone()), "중복 id {}", r.id);
            assert!(!r.patterns.is_empty(), "{} 패턴 없음", r.id);
            assert!(!r.title.is_empty() && !r.how.is_empty(), "{} 내용 비어 있음", r.id);
            for p in &r.patterns {
                assert_eq!(p, &p.to_lowercase(), "{} 패턴은 소문자로", r.id);
            }
        }
    }
}
