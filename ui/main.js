// SizeLens UI — 빌드 도구 없이 Tauri 전역 API(withGlobalTauri)를 사용한다.
// 브라우저에서 index.html을 직접 열면 dev-mock.js의 가짜 데이터로 화면만 확인할 수 있다.

const api = window.__TAURI__
  ? { invoke: window.__TAURI__.core.invoke, listen: window.__TAURI__.event.listen }
  : (await import("./dev-mock.js")).default;

const SAFETY = {
  safe: { label: "안전", order: 0 },
  caution: { label: "주의", order: 1 },
  danger: { label: "위험", order: 2 },
  protected: { label: "보호", order: 3 },
  unknown: { label: "모름", order: 4 },
};

const state = {
  result: null,
  sort: "allocated",
  filter: "all",
  selected: null,
  removed: new Set(),
  freed: 0,
  aiKey: "",
  ai: new Map(), // path → AI 설명
  aiBusy: new Set(),
};

const $ = (id) => document.getElementById(id);
const el = {
  form: $("scanForm"), root: $("root"), roots: $("roots"), topN: $("topN"), minSize: $("minSize"),
  scanBtn: $("scanBtn"), cancelBtn: $("cancelBtn"),
  progress: $("progress"), pFiles: $("pFiles"), pBytes: $("pBytes"), pCurrent: $("pCurrent"),
  summary: $("summary"), stats: $("stats"), filters: $("filters"),
  empty: $("empty"), table: $("table"), rows: $("rows"), detail: $("detail"),
  confirmDlg: $("confirmDlg"), confirmName: $("confirmName"), confirmPath: $("confirmPath"), confirmNote: $("confirmNote"),
  aiDlg: $("aiDlg"), aiPayload: $("aiPayload"), aiKey: $("aiKey"),
  toast: $("toast"),
};

// ── 유틸 ────────────────────────────────────
function esc(s) {
  return String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);
}
function fmtBytes(n) {
  if (n == null) return "–";
  const u = ["B", "KB", "MB", "GB", "TB"];
  let i = 0;
  let v = n;
  while (v >= 1024 && i < u.length - 1) { v /= 1024; i++; }
  return `${v >= 100 || i === 0 ? v.toFixed(0) : v.toFixed(1)} ${u[i]}`;
}
function fmtNum(n) { return n.toLocaleString("ko-KR"); }
function fmtDate(sec) {
  if (sec == null) return "알 수 없음";
  const d = new Date(sec * 1000);
  const days = Math.floor((Date.now() - d.getTime()) / 86400000);
  const ago = days < 1 ? "오늘" : days < 31 ? `${days}일 전` : days < 365 ? `${Math.floor(days / 30)}개월 전` : `${(days / 365).toFixed(1)}년 전`;
  return `${d.toLocaleDateString("ko-KR")} (${ago})`;
}
function splitPath(p) {
  const i = Math.max(p.lastIndexOf("\\"), p.lastIndexOf("/"));
  return i < 0 ? { dir: "", name: p } : { dir: p.slice(0, i + 1), name: p.slice(i + 1) };
}
function displayDir(d) {
  return /^[A-Za-z]:\\$/.test(d) || d === "/" ? d : d.replace(/[\\/]$/, "");
}
function richText(s) {
  return esc(s).replace(/`([^`]+)`/g, '<code title="클릭해서 복사">$1</code>');
}
function isSparse(it) {
  return it.size > 0 && it.allocated < it.size * 0.5 && it.size - it.allocated > 100 * 1024 * 1024;
}
let toastTimer;
function toast(msg, err = false) {
  el.toast.textContent = msg;
  el.toast.classList.toggle("err", err);
  el.toast.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => (el.toast.hidden = true), err ? 6000 : 3000);
}

const explain = (it) => state.ai.get(it.path) ?? it.explanation;
const canDelete = (it) => !it.blocked && explain(it).inAppDelete !== false && !state.removed.has(it.path);

function currentList() {
  if (!state.result) return [];
  const all = state.sort === "allocated" ? state.result.byAllocated : state.result.byLogical;
  return all.filter((it) => !state.removed.has(it.path));
}
function visibleList() {
  const list = currentList();
  return state.filter === "all" ? list : list.filter((it) => explain(it).safety === state.filter);
}

// ── 루트 선택 ───────────────────────────────
async function loadRoots() {
  let roots = [];
  try { roots = await api.invoke("list_roots"); } catch { /* 무시 */ }
  el.roots.innerHTML = roots
    .map((r, i) => {
      const isHome = i === roots.length - 1 && !/^[A-Z]:\\$/.test(r) && r !== "/";
      return `<button type="button" class="root-chip" data-root="${esc(r)}">${isHome ? "내 폴더" : esc(r.replace(/\\$/, ""))}</button>`;
    })
    .join("");
  if (roots.length && !el.root.value) setRoot(roots[0]);
}
function setRoot(r) {
  el.root.value = r;
  for (const c of el.roots.children) c.classList.toggle("on", c.dataset.root === r);
}
el.roots.addEventListener("click", (e) => {
  const b = e.target.closest(".root-chip");
  if (b) setRoot(b.dataset.root);
});
el.root.addEventListener("input", () => setRoot(el.root.value));

// ── 스캔 ────────────────────────────────────
let unlisten = null;
el.form.addEventListener("submit", async (e) => {
  e.preventDefault();
  const root = el.root.value.trim();
  if (!root) return toast("스캔할 경로를 입력하세요.", true);

  setScanning(true);
  unlisten = await api.listen("scan-progress", ({ payload: p }) => {
    el.pFiles.textContent = fmtNum(p.files);
    el.pBytes.textContent = fmtBytes(p.bytesSeen);
    el.pCurrent.innerHTML = p.current ? `<bdi>${esc(p.current)}</bdi>` : "";
  });
  try {
    const r = await api.invoke("start_scan", {
      root,
      topN: Number(el.topN.value),
      minSizeMb: Number(el.minSize.value),
    });
    state.result = r;
    state.removed.clear();
    state.ai.clear();
    state.freed = 0;
    state.filter = "all";
    state.selected = currentList()[0]?.path ?? null;
    if (r.cancelled) toast("중지했습니다. 그때까지 찾은 결과입니다.");
    renderAll();
  } catch (err) {
    toast(String(err), true);
  } finally {
    unlisten?.();
    unlisten = null;
    setScanning(false);
  }
});
el.cancelBtn.addEventListener("click", () => api.invoke("cancel_scan"));

function setScanning(on) {
  el.progress.hidden = !on;
  el.scanBtn.disabled = on;
  el.scanBtn.innerHTML = on ? '<span class="spin"></span> 스캔 중' : "스캔";
  el.cancelBtn.hidden = !on;
  if (on) {
    el.pFiles.textContent = "0";
    el.pBytes.textContent = "0 B";
    el.pCurrent.textContent = "";
  }
}

// ── 렌더링 ──────────────────────────────────
function renderAll() {
  const has = !!state.result;
  el.empty.hidden = has;
  el.table.hidden = !has;
  el.summary.hidden = !has;
  if (!has) return;
  renderStats();
  renderFilters();
  renderRows();
  renderDetail();
}

function renderStats() {
  const r = state.result;
  const list = currentList();
  const ready = r.byAllocated
    .filter((it) => !state.removed.has(it.path) && explain(it).safety === "safe" && canDelete(it))
    .reduce((s, it) => s + it.allocated, 0);
  const notes = [];
  if (r.skippedLinks) notes.push(`링크 ${fmtNum(r.skippedLinks)}개 건너뜀`);
  if (r.errors) notes.push(`접근 불가 ${fmtNum(r.errors)}개`);
  el.stats.innerHTML = `
    <div class="stat"><b>${fmtBytes(r.allocatedSeen)}</b>스캔한 실제 사용량<div class="sub">${fmtNum(r.files)}개 파일 · ${(r.elapsedMs / 1000).toFixed(1)}초</div></div>
    <div class="stat"><b>${fmtBytes(list.reduce((s, it) => s + it.allocated, 0))}</b>상위 ${list.length}개 합계<div class="sub">확보 가능 용량 기준</div></div>
    <div class="stat"><b>${fmtBytes(ready)}</b>안전 항목 합계<div class="sub">바로 휴지통으로 보낼 수 있음</div></div>
    <div class="stat freed"><b>${fmtBytes(state.freed)}</b>이번에 정리함<div class="sub">휴지통을 비우면 확보</div></div>
    ${notes.length ? `<div class="stat"><b>&nbsp;</b><div class="sub">${notes.join(" · ")}</div></div>` : ""}`;
}

function renderFilters() {
  const list = currentList();
  const count = (k) => list.filter((it) => explain(it).safety === k).length;
  const chips = [`<button type="button" class="filter${state.filter === "all" ? " on" : ""}" data-f="all">전체 <span class="n">${list.length}</span></button>`];
  for (const [k, v] of Object.entries(SAFETY)) {
    const n = count(k);
    if (!n) continue;
    chips.push(`<button type="button" class="filter${state.filter === k ? " on" : ""}" data-f="${k}"><span class="dot s-${k}" style="background:currentColor"></span>${v.label} <span class="n">${n}</span></button>`);
  }
  el.filters.innerHTML = chips.join("");
}
el.filters.addEventListener("click", (e) => {
  const b = e.target.closest(".filter");
  if (!b) return;
  state.filter = b.dataset.f;
  const vis = visibleList();
  if (!vis.some((it) => it.path === state.selected)) state.selected = vis[0]?.path ?? null;
  renderFilters();
  renderRows();
  renderDetail();
});

document.querySelector(".seg").addEventListener("click", (e) => {
  const b = e.target.closest("button[data-sort]");
  if (!b) return;
  state.sort = b.dataset.sort;
  for (const x of b.parentElement.children) x.classList.toggle("on", x === b);
  renderAll();
});

function renderRows() {
  const list = visibleList();
  const key = state.sort === "allocated" ? "allocated" : "size";
  const max = Math.max(1, ...list.map((it) => it[key]));
  if (!list.length) {
    el.rows.innerHTML = `<tr><td colspan="5" style="color:var(--faint);text-align:center;padding:28px">해당하는 파일이 없습니다.</td></tr>`;
    return;
  }
  el.rows.innerHTML = list
    .map((it, i) => {
      const { dir, name } = splitPath(it.path);
      const ex = explain(it);
      const pct = Math.max(1.5, (it[key] / max) * 100).toFixed(1);
      return `<tr data-path="${esc(it.path)}" class="${it.path === state.selected ? "sel" : ""}">
        <td class="c-rank">${i + 1}</td>
        <td class="c-name">
          <div class="fname" title="${esc(name)}">${esc(name)}</div>
          <div class="fwhat">${esc(ex.title)}${ex.source === "ai" ? " · AI 추정" : ""}</div>
          <div class="fdir" title="${esc(dir)}"><bdi>${esc(displayDir(dir))}</bdi></div>
        </td>
        <td class="c-num"><span class="${key === "allocated" ? "size-main" : "size-muted"}">${fmtBytes(it.allocated)}</span>${key === "allocated" ? `<div class="size-bar"><i style="width:${pct}%"></i></div>` : ""}</td>
        <td class="c-num"><span class="${key === "size" ? "size-main" : "size-muted"}">${fmtBytes(it.size)}</span>${isSparse(it) ? '<span class="sparse">실제 사용량 작음</span>' : ""}${key === "size" ? `<div class="size-bar"><i style="width:${pct}%"></i></div>` : ""}</td>
        <td class="c-safety"><span class="badge s-${ex.safety}">${SAFETY[ex.safety].label}</span></td>
      </tr>`;
    })
    .join("");
}
el.rows.addEventListener("click", (e) => {
  const tr = e.target.closest("tr[data-path]");
  if (!tr) return;
  select(tr.dataset.path);
});

function select(path) {
  state.selected = path;
  for (const tr of el.rows.children) tr.classList.toggle("sel", tr.dataset.path === path);
  el.rows.querySelector("tr.sel")?.scrollIntoView({ block: "nearest" });
  renderDetail();
}

function selectedItem() {
  return currentList().find((it) => it.path === state.selected) ?? null;
}

function renderDetail() {
  const it = selectedItem();
  if (!it) {
    el.detail.innerHTML = `<div class="detail-empty">목록에서 파일을 고르면 여기에 설명이 나옵니다.</div>`;
    return;
  }
  const { name } = splitPath(it.path);
  const ex = explain(it);
  const busy = state.aiBusy.has(it.path);
  const deletable = canDelete(it);
  const blockedReason = it.blocked ?? (ex.inAppDelete === false ? `${ex.title} — 위 처리 방법을 따라 정리해 주세요.` : null);
  const sourceLabel = ex.source === "ai" ? "AI 추정" : ex.source === "rule" ? "규칙 DB" : "기본값";

  el.detail.innerHTML = `
    <h2 class="d-name">${esc(name)}</h2>
    <div class="d-path">${esc(it.path)}</div>
    <div class="d-sizes">
      <div><span>지우면 확보되는 용량</span><b>${fmtBytes(it.allocated)}</b></div>
      <div><span>표시 크기</span><b>${fmtBytes(it.size)}</b></div>
    </div>
    ${isSparse(it) ? `<p class="d-note">표시 크기는 ${fmtBytes(it.size)}지만 실제로 디스크를 쓰는 건 ${fmtBytes(it.allocated)}입니다. 희소·압축·클라우드 자리표시자 파일이라서, 지워도 ${fmtBytes(it.allocated)}만 비워집니다.</p>` : ""}
    <div class="d-meta">마지막 수정: ${fmtDate(it.modified)}</div>

    <section class="d-section">
      <div class="d-head">
        <span class="badge s-${ex.safety}">${SAFETY[ex.safety].label}</span>
        <span class="d-title">${esc(ex.title)}</span>
        <span class="d-source">${sourceLabel}</span>
      </div>
      <p class="d-desc">${richText(ex.description)}</p>
      <div class="d-how"><h3>처리 방법</h3>${richText(ex.how)}</div>
    </section>

    <div class="d-actions">
      <button type="button" class="btn" data-act="reveal">탐색기에서 보기</button>
      <button type="button" class="btn danger" data-act="trash" ${deletable ? "" : "disabled"}>휴지통으로 이동</button>
    </div>
    ${!deletable && blockedReason ? `<p class="d-blocked">이 앱에서는 지울 수 없습니다: ${esc(blockedReason)}</p>` : ""}

    ${ex.source !== "ai" ? `
    <div class="d-ai">
      ${ex.safety === "unknown" ? "규칙 DB에 없는 파일입니다." : "설명이 맞지 않는 것 같다면"}
      <button type="button" class="btn ghost" data-act="ai" ${busy ? "disabled" : ""}>${busy ? '<span class="spin"></span> 묻는 중' : "AI에게 물어보기"}</button>
    </div>` : ""}`;
}

el.detail.addEventListener("click", async (e) => {
  const code = e.target.closest(".d-how code");
  if (code) {
    try {
      await navigator.clipboard.writeText(code.textContent);
      toast("명령어를 복사했습니다.");
    } catch {
      toast("복사하지 못했습니다.", true);
    }
    return;
  }
  const b = e.target.closest("button[data-act]");
  const it = selectedItem();
  if (!b || !it) return;
  if (b.dataset.act === "reveal") {
    api.invoke("reveal_in_explorer", { path: it.path }).catch((err) => toast(String(err), true));
  } else if (b.dataset.act === "trash") {
    confirmTrash(it);
  } else if (b.dataset.act === "ai") {
    askAi(it);
  }
});

// ── 휴지통 ──────────────────────────────────
function confirmTrash(it) {
  if (!canDelete(it)) return;
  const ex = explain(it);
  el.confirmName.textContent = `${splitPath(it.path).name} · ${fmtBytes(it.allocated)}`;
  el.confirmPath.textContent = it.path;
  el.confirmNote.textContent =
    ex.safety === "safe"
      ? "다시 생성되거나 다시 받을 수 있는 파일입니다."
      : ex.safety === "unknown"
        ? "정체를 확인하지 못한 파일입니다. 휴지통에서 복원할 수 있으니, 며칠 써 보고 문제가 없을 때 비우세요."
        : `${SAFETY[ex.safety].label} 항목입니다: ${ex.description}`;
  el.confirmDlg.returnValue = "";
  el.confirmDlg.showModal();
  el.confirmDlg.addEventListener(
    "close",
    async () => {
      if (el.confirmDlg.returnValue !== "ok") return;
      try {
        await api.invoke("move_to_trash", { path: it.path });
        const next = neighbour(it.path);
        state.removed.add(it.path);
        state.freed += it.allocated;
        state.selected = next;
        renderAll();
        toast(`${splitPath(it.path).name}을(를) 휴지통으로 옮겼습니다.`);
      } catch (err) {
        toast(String(err), true);
      }
    },
    { once: true },
  );
}

function neighbour(path) {
  const list = visibleList();
  const i = list.findIndex((it) => it.path === path);
  return (list[i + 1] ?? list[i - 1])?.path ?? null;
}

// ── AI 설명 ─────────────────────────────────
async function askAi(it) {
  let payload;
  try {
    payload = await api.invoke("ai_preview", { path: it.path });
  } catch (err) {
    return toast(String(err), true);
  }
  el.aiPayload.textContent = JSON.stringify(payload, null, 2);
  el.aiKey.value = state.aiKey;
  el.aiDlg.returnValue = "";
  el.aiDlg.showModal();
  (state.aiKey ? el.aiDlg.querySelector(".btn.primary") : el.aiKey).focus();
  el.aiDlg.addEventListener(
    "close",
    async () => {
      if (el.aiDlg.returnValue !== "ok") return;
      state.aiKey = el.aiKey.value.trim();
      state.aiBusy.add(it.path);
      renderDetail();
      try {
        const ex = await api.invoke("ai_explain", { path: it.path, apiKey: state.aiKey });
        state.ai.set(it.path, ex);
        renderAll();
      } catch (err) {
        toast(String(err), true);
      } finally {
        state.aiBusy.delete(it.path);
        renderDetail();
      }
    },
    { once: true },
  );
}

// ── 키보드 ──────────────────────────────────
document.addEventListener("keydown", (e) => {
  if (!state.result || document.querySelector("dialog[open]")) return;
  if (e.target.matches("input, select, textarea")) return;
  const list = visibleList();
  const i = list.findIndex((it) => it.path === state.selected);
  if (e.key === "ArrowDown" || e.key === "j") {
    e.preventDefault();
    if (list[i + 1]) select(list[i + 1].path);
  } else if (e.key === "ArrowUp" || e.key === "k") {
    e.preventDefault();
    if (i > 0) select(list[i - 1].path);
  } else if (e.key === "Delete") {
    const it = selectedItem();
    if (it) confirmTrash(it);
  }
});

loadRoots();
renderAll();
