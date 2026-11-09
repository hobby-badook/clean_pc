//! AI에 경로를 보낼 때 사용자 이름을 가린다.

/// - 홈 디렉터리 접두어 → `%USERPROFILE%` (Windows) 또는 `~`
/// - 그 밖의 위치에 사용자 이름이 경로 구성요소로 나오면 `<user>`
pub fn redact_path(path: &str, home: Option<&str>) -> String {
    let Some(home) = home.filter(|h| !h.is_empty()) else {
        return path.to_string();
    };
    let windows = path.contains('\\') || home.contains('\\');
    let sep = if windows { '\\' } else { '/' };
    let norm = |s: &str| s.replace('\\', "/").trim_end_matches('/').to_lowercase();
    let home_n = norm(home);
    let path_n = path.replace('\\', "/").to_lowercase();

    let mut out = if path_n == home_n || path_n.starts_with(&format!("{home_n}/")) {
        let rest = &path[home.trim_end_matches(['\\', '/']).len()..];
        format!("{}{rest}", if windows { "%USERPROFILE%" } else { "~" })
    } else {
        path.to_string()
    };

    let user = home_n.rsplit('/').next().unwrap_or("").to_string();
    if user.len() >= 2 {
        out = out
            .split(sep)
            .map(|c| if c.to_lowercase() == user { "<user>" } else { c })
            .collect::<Vec<_>>()
            .join(&sep.to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_windows_home() {
        let home = Some(r"C:\Users\m2517");
        assert_eq!(
            redact_path(r"C:\Users\M2517\AppData\Local\x.img", home),
            r"%USERPROFILE%\AppData\Local\x.img"
        );
        assert_eq!(redact_path(r"D:\backup\m2517\a.zip", home), r"D:\backup\<user>\a.zip");
        assert_eq!(redact_path(r"D:\games\a.pak", home), r"D:\games\a.pak");
    }

    #[test]
    fn redacts_unix_home() {
        assert_eq!(redact_path("/home/chan/.cache/x", Some("/home/chan")), "~/.cache/x");
        assert_eq!(redact_path("/home/chanmin/x", Some("/home/chan")), "/home/chanmin/x");
    }
}
