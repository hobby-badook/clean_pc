//! 삭제 차단. 규칙 JSON을 고쳐도 풀리지 않도록 코드에 직접 둔다.

use std::sync::OnceLock;

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};

use crate::normalize_path;
use crate::rules::RuleSet;

/// 차단 목록보다 먼저 확인하는 예외. 시스템·프로그램 폴더 안에 있어도
/// 다시 받거나 다시 생성되는 것이 확실한 임시 파일만 둔다.
/// (Steam은 기본으로 Program Files (x86) 아래에 설치된다.)
const ALLOWED: &[&str] = &[
    "?:/program files*/steam/steamapps/downloading/**",
    "?:/program files*/steam/steamapps/temp/**",
    "?:/program files*/steam/steamapps/shadercache/**",
];

const BLOCKED: &[(&str, &str)] = &[
    // Windows
    ("?:/*", "드라이브 루트의 시스템 파일"),
    ("?:/windows/**", "Windows 시스템 폴더"),
    ("?:/windows.old/**", "이전 Windows 백업 (디스크 정리로만 삭제 가능)"),
    ("?:/program files/**", "설치된 프로그램 폴더 (앱 제거로 지워야 함)"),
    ("?:/program files (x86)/**", "설치된 프로그램 폴더 (앱 제거로 지워야 함)"),
    ("?:/programdata/microsoft/**", "Windows 구성 요소 데이터"),
    ("?:/system volume information/**", "시스템 복원 지점"),
    ("?:/$recycle.bin/**", "이미 휴지통에 있는 파일"),
    ("?:/recovery/**", "복구 파티션 데이터"),
    // 개발·테스트용 (Linux/macOS)
    ("/*", "루트의 시스템 파일"),
    ("/{bin,sbin,lib,lib64,usr,etc,boot,proc,sys,dev,var/lib}/**", "운영체제 시스템 폴더"),
    ("/system/**", "macOS 시스템 폴더"),
];

fn allowed_set() -> &'static GlobSet {
    static SET: OnceLock<GlobSet> = OnceLock::new();
    SET.get_or_init(|| {
        let mut b = GlobSetBuilder::new();
        for p in ALLOWED {
            b.add(GlobBuilder::new(p).literal_separator(true).build().unwrap());
        }
        b.build().unwrap()
    })
}

fn blocked_set() -> &'static GlobSet {
    static SET: OnceLock<GlobSet> = OnceLock::new();
    SET.get_or_init(|| {
        let mut b = GlobSetBuilder::new();
        for (p, _) in BLOCKED {
            b.add(GlobBuilder::new(p).literal_separator(true).build().unwrap());
        }
        b.build().unwrap()
    })
}

/// 코드에 고정된 차단 목록에 걸리면 이유를 돌려준다.
pub fn hard_block_reason(path: &str) -> Option<&'static str> {
    let norm = normalize_path(path);
    if allowed_set().is_match(&norm) {
        return None;
    }
    blocked_set()
        .matches(&norm)
        .into_iter()
        .min()
        .map(|i| BLOCKED[i].1)
}

/// 이 앱에서 휴지통으로 보내면 안 되는 이유. `None`이면 허용.
/// UI가 버튼을 막더라도 백엔드에서 다시 확인하는 용도.
pub fn delete_block_reason(rules: &RuleSet, path: &str) -> Option<String> {
    if let Some(r) = hard_block_reason(path) {
        return Some(format!("{r} — 직접 삭제할 수 없습니다."));
    }
    let e = rules.explain(path);
    if !e.in_app_delete {
        return Some(format!("{} — 아래 처리 방법을 따라 정리해 주세요.", e.title));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_system_paths() {
        for p in [
            r"C:\hiberfil.sys",
            r"C:\Windows\System32\x.dll",
            r"C:\Program Files (x86)\Steam\steamapps\common\Game\data.pak",
            r"C:\$Recycle.Bin\S-1-5\$R1.zip",
            r"\\?\C:\Windows\Installer\abc.msi",
            "/usr/lib/libc.so",
        ] {
            assert!(hard_block_reason(p).is_some(), "{p}");
        }
    }

    #[test]
    fn allows_user_files() {
        for p in [
            r"C:\Users\a\Downloads\big.iso",
            r"D:\games\x.pak",
            r"C:\Users\a\AppData\Local\Temp\x.tmp",
            "/home/a/big.bin",
        ] {
            assert!(hard_block_reason(p).is_none(), "{p}");
        }
    }

    #[test]
    fn steam_temp_files_are_allowed() {
        let rules = RuleSet::builtin();
        for p in [
            r"C:\Program Files (x86)\Steam\steamapps\downloading\1426210\Nuts\Content\Paks\pakchunk0-WindowsNoEditor.pak",
            r"C:\Program Files (x86)\Steam\steamapps\shadercache\1426210\fozpipelinesv6\steamapp.foz",
            r"C:\Program Files\Steam\steamapps\temp\x.tmp",
        ] {
            assert!(hard_block_reason(p).is_none(), "{p}");
            assert!(delete_block_reason(&rules, p).is_none(), "{p}");
            assert_eq!(rules.explain(p).safety, crate::Safety::Safe, "{p}");
        }
        // 설치된 게임 본체는 여전히 차단
        let p = r"C:\Program Files (x86)\Steam\steamapps\common\It Takes Two\Nuts\Content\Paks\a.pak";
        assert!(delete_block_reason(&rules, p).is_some());
        // 예외가 Steam 밖으로 새지 않는지
        assert!(hard_block_reason(r"C:\Program Files (x86)\Other\steamapps\downloading\x").is_some());
    }

    #[test]
    fn rules_can_block_in_app_delete() {
        let rules = RuleSet::builtin();
        // WSL 배포판 디스크: 시스템 폴더는 아니지만 규칙상 앱 내 삭제 금지
        let p = r"C:\Users\a\AppData\Local\Packages\CanonicalGroupLimited.Ubuntu_79rhkp1fndgsc\LocalState\ext4.vhdx";
        assert!(hard_block_reason(p).is_none());
        assert!(delete_block_reason(&rules, p).is_some());
        // Play 게임즈 이미지는 허용 (주의 표시만)
        let p = r"C:\Users\a\AppData\Local\Google\Play Games\u\avd\userdata.img";
        assert!(delete_block_reason(&rules, p).is_none());
    }
}
