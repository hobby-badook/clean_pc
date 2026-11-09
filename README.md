# SizeLens

PC에서 공간을 많이 차지하는 파일을 찾아 줍니다. 파일마다 **정체**, **삭제 안전도**, **정리 방법**을 알려 주고, 안전한 것만 **휴지통**으로 보냅니다.

## 다운로드

**[SizeLens-setup.exe 받기](https://github.com/hobby-badook/clean_pc/releases/latest/download/SizeLens-setup.exe)** (Windows 10/11)

코드 서명이 없어 처음 실행할 때 "Windows의 PC 보호" 경고가 뜰 수 있습니다. **추가 정보 → 실행**을 누르세요.

---

WizTree나 WinDirStat 같은 기존 도구는 크기만 보여 줍니다. SizeLens는 "이게 뭔지, 지워도 되는지"까지 알려 주는 쪽에 초점을 둡니다.

## 기능 (MVP)

| 기능 | 설명 |
|---|---|
| 스캔 | 드라이브나 폴더를 재귀 탐색해 큰 파일 상위 N개를 찾습니다. 정션·심볼릭 링크는 따라가지 않습니다(PowerShell 5.1 `Get-ChildItem`이 멈추던 원인). 권한 오류는 건너뜁니다. 진행 상황을 실시간으로 표시하고, 중지할 수 있습니다. |
| 두 가지 크기 | **실제 크기**(디스크 할당 크기 = 지우면 확보되는 용량)와 **표시 크기**를 따로 보여 줍니다. 기본 정렬은 실제 크기입니다. 희소 파일(예: Play 게임즈 `userdata.img` 512GB)이나 OneDrive 자리표시자 파일에 속지 않습니다. |
| 규칙 DB 설명 | `core/rules.json`에 경로 패턴 46개가 들어 있습니다. 각 패턴에 정체, 안전도(안전/주의/위험/보호), 처리 방법이 정의돼 있습니다. 위에 있는 규칙이 우선합니다. |
| 휴지통 삭제 | 영구 삭제하지 않고 휴지통으로 보냅니다. 확인 대화상자를 거칩니다. |
| 삭제 차단 | 시스템 폴더, Program Files, 드라이브 루트 파일 등은 `core/src/guard.rs`에 **코드로 고정**돼 있습니다. 규칙 JSON을 고쳐도 풀리지 않습니다. UI에서 막는 것과 별개로 백엔드에서도 다시 검사합니다. |
| AI 설명 (선택) | 규칙에 없는 파일만, 사용자가 동의한 경우에 Claude API로 설명을 받습니다. 보내는 내용(사용자 이름을 가린 경로, 크기, 수정 후 경과 일수)을 먼저 보여 줍니다. API 키는 메모리에만 두고 디스크에 저장하지 않습니다. |

키보드: `↑`/`↓`(또는 `j`/`k`) 선택 이동, `Delete` 휴지통으로 보내기.

## 구조

```
sizelens/
├─ core/                 UI와 무관한 핵심 로직 (단위 테스트 19개)
│  ├─ rules.json         경로 패턴 → 설명 규칙 DB
│  └─ src/
│     ├─ scan.rs         재귀 스캔, 상위 N개 (두 기준 각각 최소 힙)
│     ├─ disk.rs         실제 할당 크기(GetCompressedFileSizeW), 리파스 포인트 판별, 드라이브 목록
│     ├─ rules.rs        globset 기반 규칙 매칭
│     ├─ guard.rs        코드에 고정한 삭제 차단 목록
│     └─ redact.rs       AI 전송 전 경로의 사용자 이름 가리기
├─ src-tauri/            Tauri v2 앱 셸
│  ├─ src/main.rs        커맨드: list_roots, start_scan, cancel_scan, move_to_trash,
│  │                     reveal_in_explorer, ai_preview, ai_explain
│  ├─ src/llm.rs         Claude API 호출
│  └─ tauri.conf.json
└─ ui/                   빌드 도구 없는 정적 HTML/CSS/JS
   ├─ index.html, style.css, main.js
   └─ dev-mock.js        브라우저에서 UI만 확인할 때 쓰는 가짜 백엔드
```

## Windows에서 빌드하기

1. **준비물**
   - [Rust](https://rustup.rs) (MSVC 툴체인)
   - Visual Studio Build Tools의 "C++를 사용한 데스크톱 개발" 워크로드
   - WebView2 (Windows 10/11에는 기본으로 설치돼 있음)
2. **Tauri CLI 설치**
   ```
   cargo install tauri-cli --version "^2" --locked
   ```
3. **개발 모드로 실행** (프로젝트 루트에서)
   ```
   cargo tauri dev
   ```
4. **설치 파일 만들기**
   ```
   cargo tauri build
   ```
   결과물은 `target\release\bundle\nsis\SizeLens_0.1.0_x64-setup.exe`와 `target\release\bundle\msi\`에 생깁니다.

**자동 배포**: `main`에 push하면 GitHub Actions가 Windows 설치 파일을 빌드해 Release에 올립니다(`.github/workflows/release.yml`). 새 버전을 내려면 `src-tauri/tauri.conf.json`과 `src-tauri/Cargo.toml`의 `version`을 올리고 push하세요.

핵심 로직 테스트는 `cargo test -p sizelens-core`로 돌립니다.

UI만 고칠 때는 프로젝트 루트에서 `python -m http.server`를 실행한 뒤 `http://localhost:8000/ui/`를 열면 됩니다. Rust 빌드 없이 가짜 데이터로 화면을 확인할 수 있습니다.

## 규칙 추가하기

`core/rules.json`에 항목을 추가합니다. 패턴은 소문자로 쓰고 구분자는 `/`를 씁니다. 매칭할 때 경로도 같은 형태로 정규화됩니다.

```json
{
  "id": "my_rule",
  "patterns": ["**/appdata/local/someapp/cache/**"],
  "title": "SomeApp 캐시",
  "description": "무엇이고 지우면 어떻게 되는지",
  "safety": "safe",
  "action": "delete",
  "how": "구체적인 처리 방법. `명령어`는 백틱으로 감싸면 클릭해서 복사할 수 있음",
  "inAppDelete": true
}
```

- `safety`: `safe` | `caution` | `danger` | `protected`. `protected`는 자동으로 앱 내 삭제가 금지됩니다.
- `action`: `delete` | `uninstall` | `app_setting` | `system_tool` | `review`.
- `inAppDelete: false`: 앱 제거나 전용 명령으로 정리해야 하는 것(예: conda 환경, WSL 디스크)에 씁니다.
- 더 구체적인 규칙을 **위에** 둡니다(첫 번째로 맞는 규칙이 적용됨). 예: 브라우저 캐시 규칙이 브라우저 프로필 규칙보다 위.

## 알려진 한계와 다음 단계

- **속도**: 지금은 단일 스레드 `walkdir`입니다. WizTree처럼 NTFS MFT를 직접 읽으면 수십 배 빨라지지만 관리자 권한이 필요합니다. 중간 단계로 `jwalk`(병렬 탐색)를 쓰는 방법도 있습니다.
- **폴더 단위 집계**: node_modules, conda 환경, HF 모델처럼 "폴더 통째로" 지워야 하는 경우를 묶어 보여 주는 뷰가 필요합니다.
- **배포**: 코드 서명 인증서가 없으면 SmartScreen 경고가 뜹니다. 파일을 지우는 앱이라 백신 오탐도 생길 수 있습니다.
- **AI 결과 처리**: AI 설명은 화면 표시용입니다. 삭제 허용 여부는 여전히 규칙과 가드가 결정합니다. AI가 "안전"이라고 답해도 한 단계 보수적인 "주의"로 표시합니다.
