use std::cmp::Ordering as CmpOrdering;
use std::collections::BinaryHeap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, UNIX_EPOCH};

use serde::Serialize;
use walkdir::WalkDir;

use crate::disk::{allocated_size, is_reparse_point};

#[derive(Debug, Clone)]
pub struct ScanOptions {
    pub root: PathBuf,
    /// 각 순위 목록에 남길 개수
    pub top_n: usize,
    /// 이보다 작은 파일은 후보에서 제외 (바이트)
    pub min_size: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgress {
    pub files: u64,
    pub dirs: u64,
    pub bytes_seen: u64,
    pub errors: u64,
    pub current: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    pub path: String,
    /// 표시 크기 (탐색기 "크기")
    pub size: u64,
    /// 실제 디스크 할당 크기 (탐색기 "디스크 할당 크기") = 지우면 확보되는 용량
    pub allocated: u64,
    /// 마지막 수정 시각 (Unix 초)
    pub modified: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanResult {
    /// 실제 할당 크기 순 (확보 가능 용량 기준)
    pub by_allocated: Vec<FileEntry>,
    /// 표시 크기 순 (탐색기와 같은 기준)
    pub by_logical: Vec<FileEntry>,
    pub files: u64,
    pub dirs: u64,
    pub bytes_seen: u64,
    pub allocated_seen: u64,
    pub errors: u64,
    pub skipped_links: u64,
    pub elapsed_ms: u64,
    pub cancelled: bool,
}

/// 상위 N개 유지용 최소 힙 원소 (작은 key가 먼저 빠짐)
struct Ranked {
    key: u64,
    entry: FileEntry,
}
impl PartialEq for Ranked {
    fn eq(&self, o: &Self) -> bool {
        self.key == o.key && self.entry.path == o.entry.path
    }
}
impl Eq for Ranked {}
impl PartialOrd for Ranked {
    fn partial_cmp(&self, o: &Self) -> Option<CmpOrdering> {
        Some(self.cmp(o))
    }
}
impl Ord for Ranked {
    // BinaryHeap은 최대 힙이므로 순서를 뒤집어 최소 힙으로 쓴다.
    fn cmp(&self, o: &Self) -> CmpOrdering {
        o.key.cmp(&self.key).then_with(|| o.entry.path.cmp(&self.entry.path))
    }
}

struct TopN {
    n: usize,
    heap: BinaryHeap<Ranked>,
}
impl TopN {
    fn new(n: usize) -> Self {
        Self { n, heap: BinaryHeap::with_capacity(n + 1) }
    }
    fn offer(&mut self, key: u64, make: impl FnOnce() -> FileEntry) {
        if self.n == 0 {
            return;
        }
        if self.heap.len() == self.n {
            match self.heap.peek() {
                Some(min) if key <= min.key => return, // 경로 문자열 생성 비용을 아끼려고 먼저 비교
                _ => {}
            }
        }
        self.heap.push(Ranked { key, entry: make() });
        if self.heap.len() > self.n {
            self.heap.pop();
        }
    }
    fn into_sorted(self) -> Vec<FileEntry> {
        // into_sorted_vec은 Ord 기준 오름차순 = key 내림차순
        self.heap.into_sorted_vec().into_iter().map(|r| r.entry).collect()
    }
}

const PROGRESS_EVERY: Duration = Duration::from_millis(150);

/// `root` 아래를 재귀 탐색해 큰 파일 상위 N개를 두 기준으로 모은다.
///
/// - 리파스 포인트(정션·심볼릭 링크)는 따라가지 않는다.
/// - 권한 오류 등은 세기만 하고 계속 진행한다.
/// - `cancel`이 켜지면 지금까지의 결과를 돌려준다.
pub fn scan(
    opts: &ScanOptions,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(&ScanProgress),
) -> ScanResult {
    let started = Instant::now();
    let mut by_alloc = TopN::new(opts.top_n);
    let mut by_size = TopN::new(opts.top_n);
    let mut progress = ScanProgress {
        files: 0,
        dirs: 0,
        bytes_seen: 0,
        errors: 0,
        current: String::new(),
    };
    let mut allocated_seen = 0u64;
    let mut skipped_links = 0u64;
    let mut cancelled = false;
    let mut last_emit = Instant::now() - PROGRESS_EVERY;

    let mut walker = WalkDir::new(&opts.root).follow_links(false).into_iter();

    while let Some(item) = walker.next() {
        if cancel.load(Ordering::Relaxed) {
            cancelled = true;
            break;
        }
        let entry = match item {
            Ok(e) => e,
            Err(_) => {
                progress.errors += 1;
                continue;
            }
        };
        let ft = entry.file_type();
        if ft.is_symlink() {
            skipped_links += 1;
            continue;
        }
        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(_) => {
                progress.errors += 1;
                continue;
            }
        };
        if ft.is_dir() {
            progress.dirs += 1;
            // Windows에서 디렉터리 정션은 is_symlink로 안 잡히는 경우가 있어 속성으로 한 번 더 확인
            if entry.depth() > 0 && is_reparse_point(&meta) {
                skipped_links += 1;
                progress.dirs -= 1;
                walker.skip_current_dir();
            }
            continue;
        }
        if !ft.is_file() {
            continue;
        }

        progress.files += 1;
        let size = meta.len();
        progress.bytes_seen += size;

        if size >= opts.min_size || opts.min_size == 0 {
            let alloc = allocated_size(entry.path(), &meta);
            allocated_seen += alloc;
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64);
            let make = || FileEntry {
                path: entry.path().to_string_lossy().into_owned(),
                size,
                allocated: alloc,
                modified,
            };
            by_alloc.offer(alloc, make);
            by_size.offer(size, make);
        } else {
            // 작은 파일은 할당 크기 조회(Windows에선 시스템 콜 1회)를 생략하고 근사
            allocated_seen += size;
        }

        if last_emit.elapsed() >= PROGRESS_EVERY {
            progress.current = entry.path().to_string_lossy().into_owned();
            on_progress(&progress);
            last_emit = Instant::now();
        }
    }

    progress.current.clear();
    on_progress(&progress);

    ScanResult {
        by_allocated: by_alloc.into_sorted(),
        by_logical: by_size.into_sorted(),
        files: progress.files,
        dirs: progress.dirs,
        bytes_seen: progress.bytes_seen,
        allocated_seen,
        errors: progress.errors,
        skipped_links,
        elapsed_ms: started.elapsed().as_millis() as u64,
        cancelled,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;

    fn write(p: &std::path::Path, bytes: usize) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::File::create(p).unwrap().write_all(&vec![7u8; bytes]).unwrap();
    }

    #[test]
    fn keeps_top_n_sorted_desc() {
        let dir = tempfile::tempdir().unwrap();
        for (i, kb) in [5usize, 50, 20, 80, 1, 64].iter().enumerate() {
            write(&dir.path().join(format!("d{}/f{i}.bin", i % 2)), kb * 1024);
        }
        let opts = ScanOptions { root: dir.path().into(), top_n: 3, min_size: 0 };
        let r = scan(&opts, &AtomicBool::new(false), |_| {});
        let sizes: Vec<u64> = r.by_logical.iter().map(|e| e.size / 1024).collect();
        assert_eq!(sizes, vec![80, 64, 50]);
        assert_eq!(r.files, 6);
        assert!(!r.cancelled);
    }

    #[test]
    fn min_size_filters_candidates() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("small.bin"), 100);
        write(&dir.path().join("big.bin"), 200_000);
        let opts = ScanOptions { root: dir.path().into(), top_n: 10, min_size: 100_000 };
        let r = scan(&opts, &AtomicBool::new(false), |_| {});
        assert_eq!(r.by_logical.len(), 1);
        assert!(r.by_logical[0].path.ends_with("big.bin"));
        assert_eq!(r.files, 2);
    }

    #[cfg(unix)]
    #[test]
    fn does_not_follow_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real");
        write(&real.join("big.bin"), 300_000);
        std::os::unix::fs::symlink(&real, dir.path().join("link")).unwrap();
        // 자기 자신을 가리키는 루프
        std::os::unix::fs::symlink(dir.path(), real.join("loop")).unwrap();
        let opts = ScanOptions { root: dir.path().into(), top_n: 10, min_size: 0 };
        let r = scan(&opts, &AtomicBool::new(false), |_| {});
        assert_eq!(r.files, 1, "링크를 따라가면 같은 파일이 두 번 잡힘");
        assert_eq!(r.skipped_links, 2);
    }

    #[cfg(unix)]
    #[test]
    fn sparse_file_ranks_low_by_allocation() {
        use std::io::{Seek, SeekFrom};
        let dir = tempfile::tempdir().unwrap();
        let sparse = dir.path().join("userdata.img");
        let mut f = fs::File::create(&sparse).unwrap();
        f.seek(SeekFrom::Start(256 * 1024 * 1024)).unwrap();
        f.write_all(b"x").unwrap();
        drop(f);
        write(&dir.path().join("real.bin"), 2 * 1024 * 1024);
        let opts = ScanOptions { root: dir.path().into(), top_n: 10, min_size: 0 };
        let r = scan(&opts, &AtomicBool::new(false), |_| {});
        assert!(r.by_logical[0].path.ends_with("userdata.img"));
        assert!(r.by_allocated[0].path.ends_with("real.bin"));
    }

    #[test]
    fn cancel_stops_early() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("a.bin"), 10);
        let opts = ScanOptions { root: dir.path().into(), top_n: 10, min_size: 0 };
        let r = scan(&opts, &AtomicBool::new(true), |_| {});
        assert!(r.cancelled);
        assert_eq!(r.files, 0);
    }
}
