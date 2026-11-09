//! SizeLens 핵심 로직. Tauri와 무관하게 테스트할 수 있도록 분리했다.
//!
//! - `scan`  : 리파스 포인트(정션·심볼릭 링크)를 건너뛰며 큰 파일 상위 N개를 수집
//! - `disk`  : 실제 디스크 할당 크기(희소·압축·클라우드 자리표시자 반영), 드라이브 목록
//! - `rules` : 경로 패턴 → "이게 뭔지 / 지워도 되는지 / 어떻게 지우는지" 설명
//! - `guard` : 규칙 데이터와 무관하게 코드에 박아 둔 삭제 차단 목록
//! - `redact`: AI에 보낼 때 사용자 이름이 담긴 경로를 가리기

pub mod disk;
pub mod guard;
pub mod redact;
pub mod rules;
pub mod scan;

pub use rules::{Action, Explanation, RuleSet, Safety};
pub use scan::{scan, FileEntry, ScanOptions, ScanProgress, ScanResult};

/// 경로를 규칙 매칭용으로 정규화: 소문자, `/` 구분자, `\\?\` 접두어 제거.
pub fn normalize_path(path: &str) -> String {
    let mut p = path.replace('\\', "/");
    if let Some(rest) = p.strip_prefix("//?/UNC/") {
        p = format!("//{rest}");
    } else if let Some(rest) = p.strip_prefix("//?/") {
        p = rest.to_string();
    }
    p.to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::normalize_path;

    #[test]
    fn normalizes_windows_paths() {
        assert_eq!(
            normalize_path(r"\\?\C:\Users\M2517\AppData\Local\Temp\a.TMP"),
            "c:/users/m2517/appdata/local/temp/a.tmp"
        );
        assert_eq!(normalize_path(r"\\?\UNC\nas\share\x"), "//nas/share/x");
        assert_eq!(normalize_path("/home/a/B"), "/home/a/b");
    }
}
