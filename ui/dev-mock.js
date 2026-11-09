// 개발용 가짜 백엔드. Tauri 밖(일반 브라우저)에서 index.html을 열 때만 쓰인다.
// 프로젝트 루트에서 `python -m http.server` 후 http://localhost:8000/ui/ 로 열면
// core/rules.json을 읽어 실제 규칙으로 설명을 붙인다.

const GB = 1024 ** 3;
const MB = 1024 ** 2;
const now = Math.floor(Date.now() / 1000);
const day = 86400;

const SAMPLE = [
  ["C:\\hiberfil.sys", 12.7 * GB, 12.7 * GB, 1],
  ["C:\\pagefile.sys", 9.5 * GB, 9.5 * GB, 1],
  ["C:\\Users\\m2517\\AppData\\Local\\Packages\\CanonicalGroupLimited.Ubuntu22.04LTS_79rhkp1fndgsc\\LocalState\\ext4.vhdx", 86.3 * GB, 86.3 * GB, 2],
  ["C:\\Users\\m2517\\AppData\\Local\\Docker\\wsl\\disk\\docker_data.vhdx", 41.2 * GB, 41.2 * GB, 5],
  ["C:\\Users\\m2517\\AppData\\Local\\Google\\Play Games\\userdata_13s24blf.c5l\\avd\\userdata.img", 512 * GB, 6.8 * GB, 40],
  ["C:\\Users\\m2517\\.cache\\huggingface\\hub\\models--stabilityai--stable-diffusion-xl-base-1.0\\blobs\\31e35c80fc4829d14f90153f4c74cd59c90b779f6afe05a74cd6119ac9b0c1ae", 6.9 * GB, 6.9 * GB, 120],
  ["D:\\experiments\\ecg_cf\\runs\\exp12\\checkpoints\\epoch=048-val_auc=0.912.ckpt", 3.1 * GB, 3.1 * GB, 61],
  ["C:\\Users\\m2517\\Downloads\\ubuntu-24.04.1-desktop-amd64.iso", 5.8 * GB, 5.8 * GB, 210],
  ["C:\\Users\\m2517\\anaconda3\\pkgs\\pytorch-2.3.1-py3.11_cuda12.1_cudnn8_0.tar.bz2", 1.6 * GB, 1.6 * GB, 150],
  ["C:\\Program Files (x86)\\Steam\\steamapps\\common\\Hollow Knight\\hollow_knight_Data\\sharedassets0.assets", 2.2 * GB, 2.2 * GB, 400],
  ["C:\\Users\\m2517\\AppData\\Local\\Temp\\CUDA-12.4-installer\\cuda_12.4.0_windows_network.exe", 3.2 * GB, 3.2 * GB, 90],
  ["C:\\Windows\\Installer\\2f3a91.msi", 1.4 * GB, 1.4 * GB, 300],
  ["C:\\Users\\m2517\\Videos\\Captures\\lab-seminar-2026-10-21.mp4", 2.7 * GB, 2.7 * GB, 17],
  ["C:\\Users\\m2517\\AppData\\Local\\NVIDIA\\DXCache\\5c1a9e3b0d.nvph", 980 * MB, 980 * MB, 3],
  ["C:\\Users\\m2517\\OneDrive\\문서\\backup_2025.zip", 4.4 * GB, 0, 330],
  ["E:\\data\\snapshot_2026_09.bin", 7.3 * GB, 7.3 * GB, 55],
  ["C:\\Users\\m2517\\AppData\\Local\\CrashDumps\\Unity.exe.18244.dmp", 1.1 * GB, 1.1 * GB, 70],
  ["C:\\Users\\m2517\\AppData\\Local\\Google\\Chrome\\User Data\\Default\\Cache\\Cache_Data\\data_3", 640 * MB, 640 * MB, 1],
];

let rules = [];
try {
  rules = await (await fetch("../core/rules.json")).json();
} catch {
  console.warn("rules.json을 읽지 못했습니다. 프로젝트 루트에서 서버를 띄우세요.");
}

function globToRe(g) {
  let re = "";
  for (let i = 0; i < g.length; i++) {
    const c = g[i];
    if (g.startsWith("**/", i)) { re += "(?:.*/)?"; i += 2; }
    else if (g.startsWith("/**", i) && i + 3 === g.length) { re += "(?:/.*)?"; i += 2; }
    else if (g.startsWith("**", i)) { re += ".*"; i += 1; }
    else if (c === "*") re += "[^/]*";
    else if (c === "?") re += "[^/]";
    else if (c === "{") re += "(?:";
    else if (c === "}") re += ")";
    else if (c === ",") re += "|";
    else re += c.replace(/[.+^$()|[\]\\]/g, "\\$&");
  }
  return new RegExp(`^${re}$`);
}
const compiled = rules.map((r) => ({ ...r, res: r.patterns.map(globToRe) }));
const norm = (p) => p.replace(/\\/g, "/").toLowerCase();

function explain(path) {
  const n = norm(path);
  const r = compiled.find((r) => r.res.some((re) => re.test(n)));
  if (!r) {
    return {
      ruleId: null, title: "알려진 규칙 없음",
      description: "어떤 프로그램이 만든 파일인지 규칙 DB에 없습니다. 폴더 이름으로 어느 프로그램 것인지 확인하거나, AI 설명을 요청해 보세요.",
      safety: "unknown", action: "review",
      how: "확실하지 않으면 지우지 마세요. 휴지통으로 보낸 뒤 며칠 써 보고 문제가 없을 때 비우는 방법도 있습니다.",
      inAppDelete: true, source: "default",
    };
  }
  const inApp = r.safety === "protected" ? false : r.inAppDelete ?? true;
  return { ruleId: r.id, title: r.title, description: r.description, safety: r.safety, action: r.action, how: r.how, inAppDelete: inApp, source: "rule" };
}

const HARD = [/^[a-z]:\/[^/]*$/, /^[a-z]:\/windows\//, /^[a-z]:\/program files/, /^[a-z]:\/\$recycle\.bin\//];
function blocked(path, ex) {
  if (HARD.some((re) => re.test(norm(path)))) return "시스템 또는 프로그램 폴더 — 직접 삭제할 수 없습니다.";
  if (!ex.inAppDelete) return `${ex.title} — 아래 처리 방법을 따라 정리해 주세요.`;
  return null;
}

const items = SAMPLE.map(([path, size, allocated, age]) => {
  const ex = explain(path);
  return { path, size: Math.round(size), allocated: Math.round(allocated), modified: now - age * day, explanation: ex, blocked: blocked(path, ex) };
});

const listeners = new Map();
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function invoke(cmd, args = {}) {
  switch (cmd) {
    case "list_roots":
      return ["C:\\", "D:\\", "E:\\", "C:\\Users\\m2517"];
    case "start_scan": {
      const cb = listeners.get("scan-progress");
      for (let i = 1; i <= 6; i++) {
        cb?.({ payload: { files: i * 48211, bytesSeen: i * 61 * GB, current: SAMPLE[i][0] } });
        await sleep(120);
      }
      return {
        root: args.root,
        byAllocated: [...items].sort((a, b) => b.allocated - a.allocated),
        byLogical: [...items].sort((a, b) => b.size - a.size),
        files: 412883, dirs: 98312, bytesSeen: 871 * GB, allocatedSeen: 362 * GB,
        errors: 214, skippedLinks: 37, elapsedMs: 18400, cancelled: false,
      };
    }
    case "cancel_scan":
      return null;
    case "move_to_trash":
      await sleep(150);
      return null;
    case "reveal_in_explorer":
      return null;
    case "ai_preview":
      return { path: args.path.replace("C:\\Users\\m2517", "%USERPROFILE%"), sizeBytes: 7838315315, allocatedBytes: 7838315315, daysSinceModified: 55 };
    case "ai_explain":
      await sleep(900);
      return {
        ruleId: null, title: "데이터 스냅샷으로 보이는 바이너리 (추정)",
        description: "확장자와 폴더 이름으로 보아 직접 만든 데이터 덤프로 추정됩니다. 어떤 프로그램 파일인지 확실하지 않습니다.",
        safety: "caution", action: "review", how: "원본 데이터가 다른 곳에 있는지 확인한 뒤 지우세요.",
        inAppDelete: true, source: "ai",
      };
    default:
      throw new Error(`mock: ${cmd}`);
  }
}

async function listen(name, cb) {
  listeners.set(name, cb);
  return () => listeners.delete(name);
}

export default { invoke, listen };
