use std::fs::Metadata;
use std::path::Path;

/// 디스크에 실제로 할당된 바이트 수.
///
/// 희소 파일(예: Play 게임즈 `userdata.img`), NTFS 압축 파일, OneDrive 자리표시자는
/// 표시 크기(`len`)와 실제 사용량이 크게 다르다. 지워서 확보되는 건 이 값이다.
#[cfg(windows)]
pub fn allocated_size(path: &Path, meta: &Metadata) -> u64 {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{GetLastError, NO_ERROR};
    use windows_sys::Win32::Storage::FileSystem::{GetCompressedFileSizeW, INVALID_FILE_SIZE};

    let wide: Vec<u16> = long_path(path)
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut high: u32 = 0;
    // SAFETY: `wide`는 NUL 종료 UTF-16 문자열이고 `high`는 유효한 u32 포인터다.
    let low = unsafe { GetCompressedFileSizeW(wide.as_ptr(), &mut high) };
    if low == INVALID_FILE_SIZE && unsafe { GetLastError() } != NO_ERROR {
        return meta.len(); // 조회 실패 시 표시 크기로 대체
    }
    ((high as u64) << 32) | low as u64
}

#[cfg(unix)]
pub fn allocated_size(_path: &Path, meta: &Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    meta.blocks() * 512
}

#[cfg(not(any(windows, unix)))]
pub fn allocated_size(_path: &Path, meta: &Metadata) -> u64 {
    meta.len()
}

/// MAX_PATH(260자)를 넘는 경로를 Win32 API에 넘기기 위한 `\\?\` 접두어.
#[cfg(windows)]
fn long_path(path: &Path) -> std::path::PathBuf {
    let s = path.as_os_str().to_string_lossy();
    if s.len() < 240 || s.starts_with(r"\\?\") || !path.is_absolute() {
        return path.to_path_buf();
    }
    if let Some(unc) = s.strip_prefix(r"\\") {
        format!(r"\\?\UNC\{unc}").into()
    } else {
        format!(r"\\?\{s}").into()
    }
}

/// 정션, 심볼릭 링크, 마운트 포인트 등 리파스 포인트인지.
/// 따라 들어가면 같은 파일을 두 번 세거나 무한 루프에 빠지고,
/// PowerShell 5.1 `Get-ChildItem -Recurse`가 멈췄던 원인도 이것이다.
#[cfg(windows)]
pub fn is_reparse_point(meta: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
pub fn is_reparse_point(meta: &Metadata) -> bool {
    meta.file_type().is_symlink()
}

/// 스캔 시작점으로 고를 수 있는 루트 목록.
#[cfg(windows)]
pub fn list_roots() -> Vec<String> {
    use windows_sys::Win32::Storage::FileSystem::GetLogicalDrives;
    // SAFETY: 인자 없는 단순 조회 함수.
    let mask = unsafe { GetLogicalDrives() };
    let mut roots: Vec<String> = (0u8..26)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| format!("{}:\\", (b'A' + i) as char))
        .collect();
    if let Ok(home) = std::env::var("USERPROFILE") {
        roots.push(home);
    }
    roots
}

#[cfg(not(windows))]
pub fn list_roots() -> Vec<String> {
    let mut roots = vec!["/".to_string()];
    if let Ok(home) = std::env::var("HOME") {
        roots.push(home);
    }
    roots
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::io::{Seek, SeekFrom, Write};

    #[test]
    fn sparse_file_reports_small_allocation() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("sparse.img");
        let mut f = std::fs::File::create(&p).unwrap();
        f.seek(SeekFrom::Start(512 * 1024 * 1024)).unwrap(); // 512MB 지점까지 건너뜀
        f.write_all(b"x").unwrap();
        drop(f);
        let meta = std::fs::metadata(&p).unwrap();
        assert!(meta.len() > 512 * 1024 * 1024);
        assert!(allocated_size(&p, &meta) < 1024 * 1024, "희소 파일의 실제 할당은 작아야 함");
    }
}
