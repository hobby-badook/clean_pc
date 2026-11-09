// 릴리스 빌드에서 콘솔 창이 뜨지 않게
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod llm;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde::Serialize;
use sizelens_core::{
    disk, guard, scan, Explanation, FileEntry, RuleSet, ScanOptions, ScanResult,
};
use tauri::{AppHandle, Emitter, State};

struct AppState {
    rules: Arc<RuleSet>,
    cancel: Arc<AtomicBool>,
    scanning: Arc<AtomicBool>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    #[serde(flatten)]
    entry: FileEntry,
    explanation: Explanation,
    /// 앱에서 휴지통으로 보낼 수 없는 이유 (없으면 허용)
    blocked: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ScanResponse {
    root: String,
    by_allocated: Vec<Item>,
    by_logical: Vec<Item>,
    files: u64,
    dirs: u64,
    bytes_seen: u64,
    allocated_seen: u64,
    errors: u64,
    skipped_links: u64,
    elapsed_ms: u64,
    cancelled: bool,
}

fn annotate(rules: &RuleSet, entries: Vec<FileEntry>) -> Vec<Item> {
    entries
        .into_iter()
        .map(|entry| Item {
            explanation: rules.explain(&entry.path),
            blocked: guard::delete_block_reason(rules, &entry.path),
            entry,
        })
        .collect()
}

#[tauri::command]
fn list_roots() -> Vec<String> {
    disk::list_roots()
}

#[tauri::command]
async fn start_scan(
    app: AppHandle,
    state: State<'_, AppState>,
    root: String,
    top_n: Option<usize>,
    min_size_mb: Option<u64>,
) -> Result<ScanResponse, String> {
    let root_path = PathBuf::from(root.trim());
    if !root_path.is_dir() {
        return Err(format!("폴더를 찾을 수 없습니다: {}", root_path.display()));
    }
    if state.scanning.swap(true, Ordering::SeqCst) {
        return Err("이미 스캔 중입니다.".into());
    }
    state.cancel.store(false, Ordering::SeqCst);

    let rules = state.rules.clone();
    let cancel = state.cancel.clone();
    let scanning = state.scanning.clone();
    let opts = ScanOptions {
        root: root_path.clone(),
        top_n: top_n.unwrap_or(100).clamp(10, 1000),
        min_size: min_size_mb.unwrap_or(10) * 1024 * 1024,
    };

    let joined = tauri::async_runtime::spawn_blocking(move || {
        let r: ScanResult = scan(&opts, &cancel, |p| {
            let _ = app.emit("scan-progress", p);
        });
        ScanResponse {
            root: opts.root.to_string_lossy().into_owned(),
            by_allocated: annotate(&rules, r.by_allocated),
            by_logical: annotate(&rules, r.by_logical),
            files: r.files,
            dirs: r.dirs,
            bytes_seen: r.bytes_seen,
            allocated_seen: r.allocated_seen,
            errors: r.errors,
            skipped_links: r.skipped_links,
            elapsed_ms: r.elapsed_ms,
            cancelled: r.cancelled,
        }
    })
    .await;

    scanning.store(false, Ordering::SeqCst);
    joined.map_err(|e| format!("스캔 작업 실패: {e}"))
}

#[tauri::command]
fn cancel_scan(state: State<'_, AppState>) {
    state.cancel.store(true, Ordering::SeqCst);
}

/// 휴지통으로 이동. UI가 버튼을 막아도 여기서 다시 검사한다.
#[tauri::command]
fn move_to_trash(state: State<'_, AppState>, path: String) -> Result<(), String> {
    if let Some(reason) = guard::delete_block_reason(&state.rules, &path) {
        return Err(reason);
    }
    let p = Path::new(&path);
    let meta = std::fs::symlink_metadata(p).map_err(|_| "파일이 이미 없거나 접근할 수 없습니다.".to_string())?;
    if !meta.is_file() || disk::is_reparse_point(&meta) {
        return Err("일반 파일만 지울 수 있습니다.".into());
    }
    trash::delete(p).map_err(|e| {
        format!("휴지통으로 옮기지 못했습니다. 다른 프로그램이 사용 중일 수 있습니다.\n({e})")
    })
}

/// 탐색기에서 파일 위치 열기 (파일 선택 상태로)
#[tauri::command]
fn reveal_in_explorer(path: String) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // explorer는 자체 방식으로 인자를 파싱하므로 따옴표를 직접 붙인다
        std::process::Command::new("explorer")
            .raw_arg(format!("/select,\"{path}\""))
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").args(["-R", &path]).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let dir = Path::new(&path).parent().unwrap_or(Path::new("/"));
        std::process::Command::new("xdg-open").arg(dir).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
}

#[tauri::command]
fn ai_preview(path: String) -> Result<llm::AiPayload, String> {
    llm::build_payload(&path)
}

#[tauri::command]
async fn ai_explain(path: String, api_key: String) -> Result<Explanation, String> {
    if api_key.trim().is_empty() {
        return Err("API 키를 입력하세요.".into());
    }
    let payload = llm::build_payload(&path)?;
    llm::explain(&payload, &api_key).await
}

fn main() {
    tauri::Builder::default()
        .manage(AppState {
            rules: Arc::new(RuleSet::builtin()),
            cancel: Arc::new(AtomicBool::new(false)),
            scanning: Arc::new(AtomicBool::new(false)),
        })
        .invoke_handler(tauri::generate_handler![
            list_roots,
            start_scan,
            cancel_scan,
            move_to_trash,
            reveal_in_explorer,
            ai_preview,
            ai_explain
        ])
        .run(tauri::generate_context!())
        .expect("SizeLens 실행 실패");
}
