'use strict';
/* TDLVV 极简版渲染层：只有一个个人看板 + 迷你条。没有团队 / 网络 / 设备码 / 头像 / 更新。 */
(() => {
const api = window.api;

const el = {};
[
  'app','btnMiniNow','btnPin','btnSettings','btnClose',
  'tasks','doneBar','doneCount','addBar','targetChip','dueBtn','newTask','btnAddTask','linkUrlBtn','linkPathBtn','fileChip',
  'linkEditor','linkEditorTitle','linkEditorHint','linkEditorClose','linkInput','linkClear','linkSave',
  'donePanel','doneClose','doneTotal','doneSearch','clearSearch','doneAll',
  'attachPanel','attachClose','attachTitle','attachSub','attachDrop','attachInput','attachInfo','attachPick','attachCancel','attachSave',
  'taskEditPanel','taskEditCard','taskEditClose','taskEditText','taskEditTitle','taskEditCancel','taskEditSave',
  'taskEditLinkBlock','taskEditLinkInput','taskEditLinkClear','taskEditLinkOk','taskEditLinkStatus',
  'taskFileBox','taskFileName','taskFileHint','taskFileOpen','taskFileFolder','taskFileUpload',
  'duePanel','dueClose','dueMain','dueTime','dueCalBtn','clearDue','remindList','dueCancel','dueSave',
  'duePickerView','calPrev','calNext','calMonth','calWeekdays','calGrid','datePreview','hourWheel','minuteWheel','dateCancel','dateOk',
  'taskEditDueBtn',
  'settingsPanel','settingsClose','themeSeg','fontSeg','langSeg','autoStartChk','notifyDueChk','exportDataBtn','importDataBtn','filesInfoText','checkUpdateBtn',
  'updatePanel','updateClose','updateLine','updateNotes','updateProgress','updateBarFill','updateProgressText','updateTip','updateCancel','updateOk',
  'confirmPanel','confirmTitle','confirmBody','confirmNote','confirmCancel','confirmOk','toast'
].forEach((id) => { el[id] = document.getElementById(id); });

let S = null;
let editingId = null;
let taskEditCtx = null;
let taskEditLinkType = '';
let taskEditLinkTarget = '';
let doneQuery = '';
let pendingTaskFiles = [];
let attachCtx = null;
let attachDraft = null;
let pendingDueAt = 0;
let pendingRemindHours = 0;
let pendingLinkType = '';
let pendingLinkTarget = '';
let linkEditType = '';
let sheet = null; // {mode:'new'|'task', taskId}
let sheetDue = 0;
let sheetHours = 0;
const WHEEL_H = 30;
const HOUR_VALUES = Array.from({ length: 25 }, (_, i) => i);
const MINUTE_VALUES = Array.from({ length: 61 }, (_, i) => i);
const WEEK_ZH = ['一', '二', '三', '四', '五', '六', '日'];
const WEEK_EN = ['M', 'T', 'W', 'T', 'F', 'S', 'S'];
const MONTH_EN = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
let pickerDate = null;
let pickerViewMonth = null;
let pickerHour = 0;
let pickerMinute = 0;
let firedKeys = null;
let updateInfo = null;
let updateUiState = 'idle';
let updateSavedPath = '';
let updatePollTimer = null;
let toastTimer = null;
let confirmResolver = null;
let confirmDefaultOk = false;
// 首次安装/刚被图标唤起时保持展开面板，用户动手之前不自动收成迷你条。
let firstRunHold = false;

/* 迷你条状态：与完整版逐行一致 */
let miniMode = false;
let miniCollapsing = false;
let miniTopOffset = 0;
let miniAppHeight = 0;
let expandedAppHeight = 0;
let expandAnimTimer = null;
let collapseRaf = 0;
let morphDir = null;
let miniTasksOffset = 1;
let miniTopDev = 0;
let miniTargetDev = 0;
let collapseTimer = null;
let expandTimer = null;
let dragExpanding = false;
let restOnce = false;
let hoverInside = false;
let windowFocused = true;
let restSuppressUntil = 0;
let expandSuppressUntil = 0;
let awaySince = 0;
let windowResizing = false;
let edgeHover = false;
let edgeLeaveTimer = null;
let resizeSettleTimer = null;

/* ---------------- 工具 ---------------- */
function p2(n) { return String(n).padStart(2, '0'); }
function fmtTime(ts) {
  if (!ts) return '';
  const d = new Date(ts);
  return `${d.getMonth() + 1}-${p2(d.getDate())} ${p2(d.getHours())}:${p2(d.getMinutes())}`;
}
function dateKey(ts) {
  const d = new Date(ts);
  return `${d.getFullYear()}-${p2(d.getMonth() + 1)}-${p2(d.getDate())}`;
}
function dateLabel(ts) {
  const k = dateKey(ts);
  if (k === dateKey(Date.now())) return '今天';
  if (k === dateKey(Date.now() - 86400000)) return '昨天';
  return `${new Date(ts).getMonth() + 1} 月 ${new Date(ts).getDate()} 日`;
}
function fmtDue(ts) {
  if (!ts) return '';
  const d = new Date(ts);
  const k = dateKey(ts);
  const t = `${p2(d.getHours())}:${p2(d.getMinutes())}`;
  if (k === dateKey(Date.now())) return `今天 ${t}`;
  if (k === dateKey(Date.now() + 86400000)) return `明天 ${t}`;
  if (k === dateKey(Date.now() - 86400000)) return `昨天 ${t}`;
  return `${d.getMonth() + 1}-${p2(d.getDate())} ${t}`;
}
function dueState(ts) {
  if (!ts) return '';
  const now = Date.now();
  if (ts < now) return 'over';
  if (ts - now < 12 * 3600 * 1000) return 'near';
  return '';
}
function fmtBytes(n) {
  const v = Number(n) || 0;
  if (v < 1024) return `${v} B`;
  if (v < 1024 * 1024) return `${(v / 1024).toFixed(1)} KB`;
  return `${(v / 1024 / 1024).toFixed(1)} MB`;
}
function storeRid() { return 'f' + Date.now().toString(36) + Math.random().toString(36).slice(2, 8); }
function esc(text) {
  return String(text).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
}
function trText(v) {
  return window.TDLVV_I18N ? window.TDLVV_I18N.tr(v) : v;
}
function isEnglishUI() { return !!(S && S.lang === 'en'); }
function fillText(node, text) {
  const raw = String(text == null ? '' : text);
  const re = /https?:\/\/[^\s<>"'）)】]+/g;
  let last = 0, m;
  while ((m = re.exec(raw))) {
    if (m.index > last) node.appendChild(document.createTextNode(raw.slice(last, m.index)));
    let url = m[0], tail = '';
    const trimmed = url.replace(/[.,;:!?]+$/, '');
    if (trimmed !== url) { tail = url.slice(trimmed.length); url = trimmed; }
    const a = document.createElement('a');
    a.className = 'lnk';
    a.textContent = url;
    a.href = '#';
    a.title = '在浏览器打开';
    a.onclick = (e) => { e.preventDefault(); e.stopPropagation(); api.open(url); };
    node.appendChild(a);
    if (tail) node.appendChild(document.createTextNode(tail));
    last = re.lastIndex;
  }
  if (last < raw.length) node.appendChild(document.createTextNode(raw.slice(last)));
  if (!node.childNodes.length) node.appendChild(document.createTextNode(''));
}
function toast(msg) {
  const text = trText(msg);
  el.toast.textContent = text;
  el.toast.classList.remove('hidden');
  el.toast.style.opacity = '1';
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => {
    el.toast.style.opacity = '0';
    setTimeout(() => el.toast.classList.add('hidden'), 220);
  }, 2300);
}
function settleConfirm(ok) {
  if (!confirmResolver) return;
  const resolve = confirmResolver;
  confirmResolver = null;
  confirmDefaultOk = false;
  el.confirmPanel.classList.add('hidden');
  resolve(!!ok);
}
function askConfirm(msg, opts) {
  if (confirmResolver) settleConfirm(false);
  clearTimeout(collapseTimer);
  const o = opts || {};
  confirmDefaultOk = !!o.defaultOk;
  el.confirmTitle.textContent = trText(o.title || '确认');
  el.confirmBody.textContent = String(msg == null ? '' : msg);
  el.confirmOk.textContent = trText(o.okText || '确定');
  el.confirmCancel.textContent = trText(o.cancelText || '取消');
  el.confirmOk.classList.toggle('dangerSolid', !!o.danger);
  const withNote = !!o.note;
  el.confirmNote.classList.toggle('hidden', !withNote);
  if (withNote) {
    el.confirmNote.value = String(o.noteValue || '');
    el.confirmNote.placeholder = trText(o.notePlaceholder || '可补充说明…');
  }
  el.confirmPanel.classList.remove('hidden');
  const focusTarget = withNote ? el.confirmNote : (o.defaultOk ? el.confirmOk : el.confirmCancel);
  setTimeout(() => { try { focusTarget.focus({ preventScroll: true }); } catch (e) { focusTarget.focus(); } }, 40);
  return new Promise((resolve) => {
    confirmResolver = (ok) => resolve(withNote ? { ok, note: el.confirmNote.value.trim() } : ok);
  });
}

/* ---------------- 看板 / 任务辅助 ---------------- */
function board() { return (S && S.board && S.board.state) || null; }
function team() { return S && S.board || null; }
function tasks() { const b = board(); return b ? (b.tasks || []) : []; }
function taskById(id) { return tasks().find((t) => t.id === id) || null; }
function filesOf(t) {
  if (!t) return [];
  if (Array.isArray(t.files) && t.files.length) return t.files;
  return t.file ? [t.file] : [];
}
function canEdit() { return true; }
function taskLinkIcon(type) { return type === 'path' ? '💻' : '🌐'; }
function linkPlaceholder(type) {
  if (type === 'url') return 'https://example.com';
  return navigator.userAgent.indexOf('Mac OS X') >= 0 ? '/Users/.../文件或文件夹' : 'C:\\Users\\...\\文件或文件夹';
}
function normalizeTaskLink(type, raw) {
  const value = String(raw || '').trim();
  if (!value) return { ok: true, empty: true };
  if (type === 'url') {
    if (!/^https?:\/\//i.test(value)) return { ok: false, error: '网址要以 http:// 或 https:// 开头' };
    return { ok: true, type: 'url', target: value.slice(0, 1000) };
  }
  return { ok: true, type: 'path', target: value.slice(0, 1000) };
}
function focusComposer() {
  if (!el.newTask || miniMode) return;
  try { el.newTask.focus({ preventScroll: true }); } catch (e) { el.newTask.focus(); }
}
function renderLinkTools() {
  const urlOn = pendingLinkType === 'url' && !!pendingLinkTarget;
  const pathOn = pendingLinkType === 'path' && !!pendingLinkTarget;
  el.linkUrlBtn.classList.toggle('on', urlOn);
  el.linkPathBtn.classList.toggle('on', pathOn);
  el.linkUrlBtn.title = trText(urlOn ? '编辑网页链接' : '添加网页链接');
  el.linkPathBtn.title = trText(pathOn ? '编辑本地路径' : '添加本地路径');
}
function closeLinkEditor() { linkEditType = ''; el.linkEditor.classList.add('hidden'); }
function resetPendingLink() { pendingLinkType = ''; pendingLinkTarget = ''; closeLinkEditor(); renderLinkTools(); }
function openLinkEditor(type) {
  linkEditType = type === 'path' ? 'path' : 'url';
  const isUrl = linkEditType === 'url';
  el.linkEditorTitle.textContent = trText(isUrl ? '网页链接' : '本地路径');
  el.linkEditorHint.textContent = trText(isUrl
    ? '填写完整网址，发布后点任务上的地球图标打开'
    : '填写本机完整路径，发布后点任务上的电脑图标打开');
  el.linkInput.placeholder = linkPlaceholder(linkEditType);
  el.linkInput.value = pendingLinkType === linkEditType ? pendingLinkTarget : '';
  el.linkEditor.classList.remove('hidden');
  setTimeout(() => { el.linkInput.focus(); el.linkInput.select(); }, 0);
}
function saveLinkEditor() {
  const type = linkEditType === 'path' ? 'path' : 'url';
  const r = normalizeTaskLink(type, el.linkInput.value);
  if (!r.ok) { toast(r.error); el.linkInput.focus(); return; }
  if (r.empty) { resetPendingLink(); toast('已清除链接'); return; }
  pendingLinkType = r.type;
  pendingLinkTarget = r.target;
  closeLinkEditor();
  renderLinkTools();
  toast(type === 'url' ? '已添加网页链接' : '已添加本地路径');
}
function openTaskLink(t) {
  if (!t || !t.linkType || !t.linkTarget) return;
  if (t.linkType === 'url') { api.open(t.linkTarget); return; }
  api.openPath(t.linkTarget).then((r) => {
    if (!r || !r.ok) toast((r && r.error) || '打开路径失败');
  }).catch(() => toast('打开路径失败'));
}

/* ---------------- 主题 ---------------- */
function resolvedTheme() {
  const t = (S && S.theme) || 'system';
  if (t !== 'system') return t;
  try { return window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light'; }
  catch (e) { return 'light'; }
}
function applyTheme() {
  const t = resolvedTheme();
  el.app.dataset.theme = t;
  el.app.className = 'app';
  document.body.className = `theme-${t}${miniMode ? ' mini' : ''}`;
  document.documentElement.style.colorScheme = t;
}
try {
  window.matchMedia('(prefers-color-scheme: dark)').addEventListener('change', () => {
    if (S && S.theme === 'system') applyTheme();
  });
} catch (e) { /* ignore */ }

/* ---------------- 收起成小条 / 悬停展开（与完整版一致） ---------------- */
function anyPanelOpen() {
  if (!el.linkEditor.classList.contains('hidden')) return true;
  return ['donePanel', 'duePanel', 'taskEditPanel', 'attachPanel', 'settingsPanel', 'updatePanel', 'confirmPanel'].some(
    (id) => el[id] && !el[id].classList.contains('hidden')
  );
}
function canRest() {
  if (!S || S.shot) return false;
  if (Date.now() < restSuppressUntil) return false;
  if (document.visibilityState === 'hidden') return false;
  if (miniMode) return false;
  if (windowResizing || edgeHover) return false;
  if (hoverInside && windowFocused) return false;
  if (editingId) return false;
  if (anyPanelOpen()) return false;
  const a = document.activeElement;
  if (a && (a.tagName === 'INPUT' || a.tagName === 'TEXTAREA')) return false;
  return true;
}
function miniHeightForCss(h) {
  const z = (S && S.fontScale) || 1;
  return Math.min(720, Math.max(38, Math.ceil(h * z) + 2));
}
function miniHeight() { return miniHeightForCss(el.app.getBoundingClientRect().height); }
let miniGhostEl = null;
function ensureMiniGhost() {
  if (!miniGhostEl) {
    miniGhostEl = document.createElement('div');
    miniGhostEl.className = 'miniGhost';
    miniGhostEl.innerHTML = '<span>迷你界面</span>';
    el.app.appendChild(miniGhostEl);
  }
  return miniGhostEl;
}
function showMiniGhost() {
  if (!S || miniMode || miniCollapsing) return;
  const appTop = el.app.getBoundingClientRect().top;
  const top = Math.max(0, Math.round(el.tasks.getBoundingClientRect().top - appTop));
  const z = (S && S.fontScale) || 1;
  const cssH = Math.max(24, measureMiniAppHeight());
  const g = ensureMiniGhost();
  g.style.top = `${top}px`;
  g.style.height = `${Math.round(miniHeightForCss(cssH) / z)}px`;
  g.classList.add('on');
}
function hideMiniGhost() { if (miniGhostEl) miniGhostEl.classList.remove('on'); }
function fitMini() {
  if (!miniMode) return;
  miniAppHeight = measureMiniAppHeight();
  miniTargetDev = miniHeightForCss(miniAppHeight);
  api.mini(true, miniTargetDev, miniTopOffset, 500);
}
function clearExpandAnim() {
  if (expandAnimTimer) clearTimeout(expandAnimTimer);
  expandAnimTimer = null;
  el.app.style.transition = '';
  el.app.style.transform = '';
  el.app.style.height = '';
  el.app.style.clipPath = '';
  el.app.style.willChange = '';
  el.app.style.position = '';
  el.app.style.left = '';
  el.app.style.right = '';
  el.app.style.top = '';
  el.app.style.bottom = '';
  el.tasks.style.transform = '';
  el.tasks.style.willChange = '';
  document.body.style.clipPath = '';
  document.body.classList.remove('expanding', 'collapsing', 'morphing');
  document.body.style.removeProperty('--morph-op');
}
function measureMiniAppHeight() {
  const bodyClass = document.body.className;
  const rows = Array.from(el.tasks.querySelectorAll('.row'));
  const extra = rows.slice(5);
  const frag = document.createDocumentFragment();
  extra.forEach((r) => frag.appendChild(r));
  document.body.className = `theme-${resolvedTheme()} mini measure-mini`;
  const app = el.app.getBoundingClientRect();
  const h = Math.max(38, Math.round(app.height));
  miniTasksOffset = Math.max(0, el.tasks.getBoundingClientRect().top - app.top);
  document.body.className = bodyClass;
  el.tasks.appendChild(frag);
  return h;
}
function finishCollapse() {
  if (!miniCollapsing) return;
  miniCollapsing = false;
  morphDir = null;
  if (collapseRaf) { cancelAnimationFrame(collapseRaf); collapseRaf = 0; }
  const z = (S && S.fontScale) || 1;
  const topOffset = 1 + miniTopDev / z;
  if (api.miniNow) api.miniNow(true, miniHeightForCss(miniAppHeight), topOffset);
  else if (api.miniCommitNow) api.miniCommitNow();
  miniMode = true;
  applyTheme();
  renderTasks();
  el.tasks.scrollTop = 0;
  clearExpandAnim();
}
function setMini(on) {
  if (!S) return;
  hideMiniGhost();
  if (on === miniMode && !miniCollapsing) { if (on) fitMini(); return; }
  const appTop = el.app.getBoundingClientRect().top;
  const taskTop = Math.max(0, Math.round(el.tasks.getBoundingClientRect().top - appTop));
  if (on) {
    if (miniCollapsing) return;
    if (morphDir === 'out') finishExpand();
    expandedAppHeight = Math.round(el.app.getBoundingClientRect().height);
    miniTopOffset = taskTop;
    miniAppHeight = measureMiniAppHeight();
    miniCollapsing = true;
    clearExpandAnim();
    el.tasks.scrollTop = 0;
    const z = (S && S.fontScale) || 1;
    const tDevAll = Math.max(0, Math.round((miniTopOffset - miniTasksOffset) * z));
    const targetH = miniHeightForCss(miniAppHeight);
    miniTargetDev = targetH;
    const hDevAll = Math.round(expandedAppHeight * z);
    const bDevAll = Math.max(0, hDevAll - tDevAll - targetH);
    miniTopDev = tDevAll;
    morphBegin(tDevAll, bDevAll, 'in');
  } else {
    if (miniCollapsing) {
      miniCollapsing = false;
      if (collapseRaf) { cancelAnimationFrame(collapseRaf); collapseRaf = 0; }
      miniMode = false;
      clearExpandAnim();
      if (api.miniNow) api.miniNow(false, 0, 0);
      else api.mini(false, 0, 0, 0);
      applyTheme();
      renderTasks();
      return;
    }
    const mh = Math.max(38, Math.round(el.app.getBoundingClientRect().height));
    const z = (S && S.fontScale) || 1;
    const tDevAll = miniTopDev;
    const targetH = miniTargetDev || miniHeightForCss(Math.round(window.innerHeight));
    const hDevAll = Math.round(expandedAppHeight * z);
    const bDevAll = Math.max(0, hDevAll - tDevAll - targetH);
    miniAppHeight = mh;
    clearExpandAnim();
    if (api.miniAnchor) api.miniAnchor(tDevAll);
    miniMode = false;
    applyTheme();
    renderTasks();
    morphBegin(tDevAll, bDevAll, 'out');
  }
}
function morphBegin(tDevAll, bDevAll, dir) {
  if (!api.miniStep || !expandedAppHeight) {
    miniCollapsing = false;
    miniMode = dir === 'in';
    applyTheme();
    renderTasks();
    clearExpandAnim();
    if (api.miniNow) api.miniNow(dir === 'in', miniHeightForCss(miniAppHeight), miniTopOffset);
    return;
  }
  const z = (S && S.fontScale) || 1;
  const dur = 240;
  const t0 = performance.now();
  morphDir = dir;
  document.body.classList.add('morphing');
  if (api.miniBegin) api.miniBegin(miniHeightForCss(miniAppHeight), tDevAll);
  el.app.style.top = dir === 'in' ? '0px' : `${-tDevAll / z}px`;
  el.app.style.bottom = 'auto';
  el.app.style.height = `${expandedAppHeight}px`;
  document.body.style.setProperty('--morph-op', dir === 'in' ? '1' : '0');
  const tick = (now) => {
    if (morphDir !== dir) return;
    const p = Math.min(1, Math.max(0, (now - t0) / dur));
    const e = 0.5 - 0.5 * Math.cos(Math.PI * p);
    const k = dir === 'in' ? e : 1 - e;
    if (api.miniFrame) api.miniFrame(k, k);
    else if (api.miniStep) {
      const t = Math.min(tDevAll, Math.round(tDevAll * k));
      const b = Math.min(bDevAll, Math.round(bDevAll * k));
      api.miniStep(t, b);
    }
    el.app.style.top = `${-(tDevAll * k) / z}px`;
    document.body.style.setProperty('--morph-op', String(dir === 'in' ? 1 - e : e));
    if (p < 1) collapseRaf = requestAnimationFrame(tick);
    else if (dir === 'in') finishCollapse();
    else finishExpand();
  };
  collapseRaf = requestAnimationFrame(tick);
}
function finishExpand() {
  morphDir = null;
  miniMode = false;
  el.app.style.top = '';
  el.app.style.bottom = '';
  if (api.miniNow) api.miniNow(false, 0, 0);
  else if (api.miniCommitNow) api.miniCommitNow();
  clearExpandAnim();
}
function scheduleRest(delay) {
  clearTimeout(collapseTimer);
  if (Date.now() < restSuppressUntil) return;
  collapseTimer = setTimeout(() => { if (canRest()) setMini(true); }, delay == null ? 600 : delay);
}
function autoRestTick() {
  if (firstRunHold) return;
  if (!S || miniMode || miniCollapsing || morphDir) { awaySince = 0; return; }
  if (editingId || anyPanelOpen() || windowResizing || dragExpanding) { awaySince = 0; return; }
  const a = document.activeElement;
  if (windowFocused && a && (a.tagName === 'INPUT' || a.tagName === 'TEXTAREA')) { awaySince = 0; return; }
  let pointerInside = hoverInside;
  try { pointerInside = document.body.matches(':hover'); } catch (e) { /* ignore */ }
  const away = !windowFocused || !pointerInside;
  if (!away) { awaySince = 0; return; }
  if (!awaySince) { awaySince = Date.now(); return; }
  if (Date.now() - awaySince >= 3000) {
    awaySince = 0;
    clearTimeout(collapseTimer);
    clearTimeout(expandTimer);
    expandSuppressUntil = Date.now() + 400;
    setMini(true);
  }
}

/* ---------------- 渲染 ---------------- */
function render() {
  if (!S) return;
  applyTheme();
  if (window.TDLVV_I18N) window.TDLVV_I18N.setLang(S.lang || 'zh');
  el.btnPin.classList.toggle('active', !!S.pin);
  el.targetChip.textContent = trText('发布到：我的任务');
  renderTasks();
  renderFileChip();
  renderLinkTools();
  el.dueBtn.classList.toggle('on', !!pendingDueAt || !!pendingRemindHours);
  el.dueBtn.textContent = pendingDueAt ? `🕒 ${fmtDue(pendingDueAt)}${pendingRemindHours ? ` · 提前${pendingRemindHours}h` : ''}` : pendingRemindHours ? `🕒 提前${pendingRemindHours}h` : '🕒 截止 / 提醒';
  autoGrowTask();
  const doneCount = tasks().filter((t) => t.done || t.closed).length;
  el.doneCount.textContent = String(doneCount);
  if (!el.donePanel.classList.contains('hidden')) renderDoneList();
  if (!el.settingsPanel.classList.contains('hidden')) renderSettings();
  if (el.autoStartChk) el.autoStartChk.checked = !!S.autoStart;
  if (el.notifyDueChk) el.notifyDueChk.checked = S.notifyDue !== false;
  if (S.shot) window.__tdlvvLite = { mini: setMini, fit: fitMini, ghost: showMiniGhost, unghost: hideMiniGhost };
  if (window.TDLVV_I18N) window.TDLVV_I18N.apply();
  if (miniMode) setTimeout(fitMini, 50);
  else if (!restOnce && !firstRunHold) { restOnce = true; scheduleRest(2200); }
}

function renderTasks() {
  const scrollTop = el.tasks.scrollTop;
  el.tasks.innerHTML = '';
  let list = tasks().filter((t) => !t.done && !t.closed);
  list.sort((a, b) => {
    const pa = a.pinned ? 1 : 0, pb = b.pinned ? 1 : 0;
    if (pa !== pb) return pb - pa;
    if (pa && pb && (a.pinnedAt || 0) !== (b.pinnedAt || 0)) return (b.pinnedAt || 0) - (a.pinnedAt || 0);
    const da = a.dueAt || Infinity, db = b.dueAt || Infinity;
    if (da !== db) return da - db;
    return b.createdAt - a.createdAt;
  });
  if (!list.length) {
    // 展开态保持空白；迷你态保留一行占位，避免小条缩成一条线。
    if (miniMode && !miniCollapsing) {
      const ph = document.createElement('div');
      ph.className = 'row miniEmptyRow';
      const txt = document.createElement('div');
      txt.className = 'txt';
      txt.textContent = '（暂无待办）';
      ph.appendChild(txt);
      el.tasks.appendChild(ph);
    }
    el.tasks.scrollTop = 0;
    return;
  }
  const visible = (miniMode && !miniCollapsing) ? list.slice(0, 5) : list;
  visible.forEach((t) => el.tasks.appendChild(taskRow(t)));
  el.tasks.scrollTop = scrollTop;
}

function taskRow(t) {
  const row = document.createElement('div');
  row.className = 'row' + (t.pinned ? ' pinned' : '');
  row.dataset.id = t.id;

  const cb = document.createElement('button');
  cb.className = 'cb';
  cb.title = '标记完成';
  cb.onclick = (e) => { e.stopPropagation(); toggleTask(t.id); };
  row.appendChild(cb);

  const wrap = document.createElement('div');
  wrap.className = 'txtWrap';
  const txt = document.createElement('div');
  txt.className = 'txt';
  fillText(txt, t.text);
  txt.title = '双击改内容';
  txt.ondblclick = (e) => { e.stopPropagation(); startEdit(t.id); };
  wrap.appendChild(txt);

  const meta = document.createElement('div');
  meta.className = 'meta';
  if (t.pinned) {
    const pin = document.createElement('span');
    pin.className = 'pinTag';
    pin.textContent = '📌 置顶';
    meta.appendChild(pin);
  }
  if (t.dueAt) {
    const due = document.createElement('span');
    due.className = 'due ' + dueState(t.dueAt);
    due.textContent = fmtDue(t.dueAt);
    due.title = '点一下改截止时间';
    due.onclick = (e) => { e.stopPropagation(); openDueSheet('task', t.id); };
    meta.appendChild(due);
  }
  if (t.remindHours) {
    const bell = document.createElement('span');
    bell.className = 'bell';
    bell.textContent = `🔔提前${t.remindHours}h`;
    bell.style.cursor = 'pointer';
    bell.onclick = (e) => { e.stopPropagation(); openDueSheet('task', t.id); };
    meta.appendChild(bell);
  }
  if (t.fields && t.fields.length) {
    const fields = document.createElement('div');
    fields.className = 'taskFieldsBox';
    t.fields.forEach((f) => {
      if (!f || (!f.label && !f.value)) return;
      const line = document.createElement('div');
      line.className = 'taskFieldLine';
      const k = document.createElement('b');
      k.textContent = `${f.label || '字段'}：`;
      line.appendChild(k);
      line.appendChild(document.createTextNode(f.value || ''));
      fields.appendChild(line);
    });
    if (fields.childNodes.length) wrap.appendChild(fields);
  }
  wrap.appendChild(meta);
  row.appendChild(wrap);

  const iconCol = document.createElement('div');
  iconCol.className = 'taskLinks';
  filesOf(t).forEach((f) => {
    const fb = document.createElement('button');
    fb.className = 'taskLink';
    fb.textContent = '💻';
    fb.title = `打开任务文件${filesOf(t).length > 1 ? ' · ' + (f.displayName || f.name || '') : ''}`;
    fb.setAttribute('aria-label', fb.title);
    fb.onclick = (e) => {
      e.stopPropagation();
      api.openTaskFile({ taskId: t.id, fileId: f && f.id }).then((r) => {
        if (!r || !r.ok) toast((r && r.error) || '打开文件失败');
      });
    };
    iconCol.appendChild(fb);
  });
  if (t.linkType && t.linkTarget) {
    const link = document.createElement('button');
    link.className = 'taskLink';
    link.textContent = taskLinkIcon(t.linkType);
    link.title = trText(t.linkType === 'url' ? '在浏览器打开' : '打开本地路径');
    link.onclick = (e) => { e.stopPropagation(); openTaskLink(t); };
    iconCol.appendChild(link);
  }
  if (iconCol.childNodes.length) row.appendChild(iconCol);

  const actions = document.createElement('div');
  actions.className = 'taskActions';
  const del = document.createElement('button');
  del.className = 'del';
  del.textContent = '🗑️';
  del.title = '删除这条任务';
  del.onclick = (e) => { e.stopPropagation(); deleteTask(t.id); };
  actions.appendChild(del);
  const pinBtn = document.createElement('button');
  pinBtn.className = 'del pinBtn' + (t.pinned ? ' on' : '');
  pinBtn.textContent = '📌';
  pinBtn.title = t.pinned ? '取消置顶' : '置顶到最前面';
  pinBtn.onclick = async (e) => { e.stopPropagation(); await act('pinTask', { id: t.id, on: !t.pinned }); };
  actions.appendChild(pinBtn);
  if (t.dueAt || t.remindHours) {
    const clock = document.createElement('button');
    clock.className = 'del clock';
    clock.textContent = '⏰';
    clock.title = '设置截止时间与提醒';
    clock.onclick = (e) => { e.stopPropagation(); openDueSheet('task', t.id); };
    actions.appendChild(clock);
  }
  row.appendChild(actions);
  row.ondblclick = (e) => {
    if (e.target && e.target.closest && e.target.closest('button')) return;
    startEdit(t.id);
  };
  return row;
}

function renderDoneList() {
  const all = tasks().filter((t) => t.done || t.closed).sort((a, b) => settledAt(b) - settledAt(a));
  el.doneTotal.textContent = String(all.length);
  const q = doneQuery.trim().toLowerCase();
  const list = q ? all.filter((t) => t.text.toLowerCase().includes(q)) : all;
  el.doneAll.innerHTML = '';
  if (!list.length) {
    const d = document.createElement('div');
    d.className = 'doneEmpty';
    d.textContent = q ? '没搜到相关任务' : '还没有已完成的任务';
    el.doneAll.appendChild(d);
    return;
  }
  let lastKey = '';
  list.forEach((t) => {
    const k = dateKey(settledAt(t));
    if (k !== lastKey) {
      lastKey = k;
      const gt = document.createElement('div');
      gt.className = 'doneGroupTitle';
      gt.textContent = dateLabel(settledAt(t));
      el.doneAll.appendChild(gt);
    }
    const row = document.createElement('div');
    row.className = 'dRow' + (t.closed ? ' closed' : '');
    row.dataset.id = t.id;
    const c = document.createElement('span');
    c.className = 'dCheck';
    c.textContent = t.closed ? '❌' : '✔️';
    row.appendChild(c);
    const txt = document.createElement('span');
    txt.className = 'dText';
    txt.textContent = t.text;
    txt.title = '双击恢复成未完成';
    row.appendChild(txt);
    const meta = document.createElement('span');
    meta.className = 'dMeta';
    meta.textContent = `${fmtTime(settledAt(t))}`;
    row.appendChild(meta);
    row.ondblclick = () => {
      askConfirm('恢复成未完成？', { title: '恢复任务', okText: '恢复' }).then((ok) => {
        if (ok) toggleTask(t.id);
      });
    };
    el.doneAll.appendChild(row);
  });
}
function settledAt(t) { return t.done ? (t.doneAt || 0) : (t.closedAt || 0); }

/* ---------------- 文件附件 ---------------- */
// 同一文件（同名同大小）重复拖入时只保留一份，避免重复附件。
function pendingFileKey(name, size) { return `${String(name || '任务文件')}|${Number(size) || 0}`; }
function addPendingFile(name, data) {
  const key = pendingFileKey(name, data.length);
  if (pendingTaskFiles.some((f) => (f.key || pendingFileKey(f.name, f.size)) === key)) {
    toast('该文件已添加，已跳过重复项');
    return false;
  }
  pendingTaskFiles.push({ id: storeRid(), key, name: String(name || '任务文件'), data, size: data.length });
  renderFileChip();
  return true;
}

function renderFileChip() {
  const has = pendingTaskFiles.length > 0;
  el.linkPathBtn.classList.toggle('on', has);
  el.linkPathBtn.title = has
    ? `已附加 ${pendingTaskFiles.length} 个文件 · 点击继续添加`
    : '添加任务文件（可粘贴/拖动/选择）';
  el.fileChip.classList.toggle('hidden', !has);
  el.fileChip.textContent = '';
  if (!has) { el.fileChip.title = ''; el.fileChip.onclick = null; return; }
  pendingTaskFiles.forEach((f, idx) => {
    const item = document.createElement('span');
    item.className = 'fileChipItem';
    const name = document.createElement('span');
    name.className = 'fileChipName';
    name.textContent = `💻 ${f.name} · ${fmtBytes(f.size)}`;
    const rm = document.createElement('b');
    rm.textContent = ' 🗑️';
    item.appendChild(name);
    item.appendChild(rm);
    item.title = `移除 ${f.name}`;
    item.onclick = (e) => {
      e.stopPropagation();
      pendingTaskFiles.splice(idx, 1);
      renderFileChip();
      toast('已移除附加文件');
    };
    el.fileChip.appendChild(item);
  });
  el.fileChip.title = '点某个文件上的 🗑️ 可移除';
}

async function attachPendingFile(file, bytes) {
  if (!file) return;
  const name = String(file.name || '任务文件');
  let data;
  try {
    data = bytes ? new Uint8Array(bytes) : new Uint8Array(await file.arrayBuffer());
  } catch (e) {
    toast('读取文件失败：' + ((e && e.message) || '未知错误'));
    return;
  }
  if (!data.length) { toast('文件是空的'); return; }
  if (data.length > 200 * 1024 * 1024) { toast('文件不能超过 200MB'); return; }
  if (!addPendingFile(name, data)) return;
  toast('文件已附加，发布任务时会一起保存');
}

function openAttachPanel(ctx) {
  attachCtx = ctx || { mode: 'composer' };
  attachDraft = null;
  el.attachInfo.innerHTML = '';
  el.attachSave.disabled = true;
  el.attachPick.classList.add('hidden');
  el.attachSave.textContent = '保存文件';
  el.attachPanel.classList.remove('hidden');
}
function closeAttachPanel() { el.attachPanel.classList.add('hidden'); attachCtx = null; attachDraft = null; }
async function pickAttachFile(file) {
  if (!file) return;
  const size = Number(file.size) || 0;
  if (size > 200 * 1024 * 1024) { toast('文件不能超过 200MB'); return; }
  try {
    const data = new Uint8Array(await file.arrayBuffer());
    attachDraft = { name: file.name || '任务文件', data, size: data.length };
    el.attachInfo.innerHTML = `已选择：<b>${esc(attachDraft.name)}</b> · ${fmtBytes(attachDraft.size)}`;
    el.attachSave.disabled = false;
  } catch (e) { toast('读取文件失败，请重试'); }
}
async function saveAttachFile() {
  if (!attachDraft) return;
  if (attachCtx && attachCtx.mode === 'composer') {
    const added = addPendingFile(attachDraft.name, attachDraft.data);
    closeAttachPanel();
    if (added) toast('文件已附加，发布任务时会一起保存');
    return;
  }
  // 已有任务的附件：直接替换第一个 / 追加
  const taskId = attachCtx && attachCtx.taskId;
  const t = taskById(taskId);
  if (!t) return closeAttachPanel();
  const up = await api.attachFile({
    taskId,
    name: attachDraft.name,
    data: attachDraft.data,
    fileId: attachCtx.fileId || '',
    append: !!attachCtx.append
  });
  if (!up || !up.ok) { toast((up && up.error) || '保存文件失败'); return; }
  closeAttachPanel();
  await refresh();
  toast('文件已保存');
}

function renderTaskFileBox(t) {
  const list = filesOf(t);
  if (!list.length) {
    el.taskFileName.textContent = '还没有附件';
    // 无附件任务不再建文件夹；旧数据可能残留 folderPath，这里不再显示。
    el.taskFileHint.textContent = '';
    el.taskFileOpen.disabled = true;
    el.taskFileFolder.disabled = true;
    return;
  }
  el.taskFileName.textContent = '';
  list.forEach((f) => {
    const item = document.createElement('span');
    item.className = 'taskFileNameItem';
    item.textContent = f.displayName || f.name || '任务文件';
    item.title = item.textContent;
    el.taskFileName.appendChild(item);
  });
  el.taskFileHint.textContent = `${isEnglishUI() ? 'Task folder' : '任务文件夹'}：${t.folderPath || t.folder || ''} · ${list.length}`;
  el.taskFileOpen.disabled = false;
  el.taskFileFolder.disabled = false;
}

/* ---------------- 截止面板（精简：日期输入 + 提醒列表） ---------------- */
function fmtPickerLabel(ts) {
  if (!ts) return '';
  const d = new Date(ts);
  return `${dateKey(ts)} ${p2(d.getHours())}:${p2(d.getMinutes())}`;
}
function fillDueTime() {
  el.dueTime.textContent = sheetDue ? fmtPickerLabel(sheetDue) : (isEnglishUI() ? 'Select due time (optional)' : '选择截止时间（可留空）');
}
function showDueMain() {
  el.dueMain.classList.remove('hidden');
  el.duePickerView.classList.add('hidden');
  if (el.duePanel.firstElementChild) el.duePanel.firstElementChild.scrollTop = 0;
}
function openDueSheet(mode, taskId) {
  sheet = { mode, taskId };
  const t = taskId ? taskById(taskId) : null;
  if (mode === 'edit' && taskEditCtx) {
    sheetDue = taskEditCtx.dueAt || 0;
    sheetHours = taskEditCtx.remindHours || 0;
  } else {
    sheetDue = (mode === 'task' || mode === 'edit') && t ? (t.dueAt || 0) : pendingDueAt;
    sheetHours = (mode === 'task' || mode === 'edit') && t ? (t.remindHours || 0) : pendingRemindHours;
  }
  fillDueTime();
  showDueMain();
  renderRemindList();
  el.duePanel.classList.remove('hidden');
}
function closeDueSheet() { showDueMain(); el.duePanel.classList.add('hidden'); }

function pickerTimestamp() {
  const base = new Date(pickerDate.getFullYear(), pickerDate.getMonth(), pickerDate.getDate(), 0, 0, 0, 0).getTime();
  return base + pickerHour * 3600000 + pickerMinute * 60000;
}
function updatePickerPreview() {
  if (!el.datePreview || !pickerDate) return;
  el.datePreview.textContent = `${dateKey(pickerDate.getTime())} ${p2(pickerHour)}:${p2(pickerMinute)}`;
}
function renderCalendar() {
  if (!pickerViewMonth) return;
  const year = pickerViewMonth.getFullYear();
  const month = pickerViewMonth.getMonth();
  const en = isEnglishUI();
  el.calMonth.textContent = en ? `${MONTH_EN[month]} ${year}` : `${year} 年 ${month + 1} 月`;
  el.calWeekdays.innerHTML = '';
  (en ? WEEK_EN : WEEK_ZH).forEach((w) => {
    const span = document.createElement('span');
    span.textContent = w;
    el.calWeekdays.appendChild(span);
  });
  el.calGrid.innerHTML = '';
  const first = new Date(year, month, 1);
  const offset = (first.getDay() + 6) % 7;
  const days = new Date(year, month + 1, 0).getDate();
  for (let i = 0; i < 42; i++) {
    const day = i - offset + 1;
    if (day < 1 || day > days) {
      const blank = document.createElement('span');
      blank.className = 'calBlank';
      el.calGrid.appendChild(blank);
      continue;
    }
    const d = new Date(year, month, day);
    const b = document.createElement('button');
    b.type = 'button';
    b.textContent = String(day);
    b.title = `${year}-${p2(month + 1)}-${p2(day)}`;
    const today = new Date();
    if (d.getTime() === new Date(today.getFullYear(), today.getMonth(), today.getDate()).getTime()) b.classList.add('today');
    if (pickerDate && d.getTime() === new Date(pickerDate.getFullYear(), pickerDate.getMonth(), pickerDate.getDate()).getTime()) b.classList.add('on');
    b.onclick = () => {
      pickerDate = new Date(year, month, day, 0, 0, 0, 0);
      renderCalendar();
      updatePickerPreview();
    };
    el.calGrid.appendChild(b);
  }
}
function buildTimeWheel(wrap, values, selected, onChange) {
  if (!wrap) return;
  clearTimeout(wrap._snapTimer);
  wrap.innerHTML = '';
  wrap._wheelIndex = selected;
  const padTop = document.createElement('div');
  padTop.className = 'wheelPad';
  wrap.appendChild(padTop);
  const items = [];
  const paint = (idx) => items.forEach((item, i) => item.classList.toggle('on', i === idx));
  values.forEach((v, i) => {
    const item = document.createElement('div');
    item.className = 'wheelItem';
    item.textContent = p2(v);
    item.onclick = () => wrap.scrollTo({ top: i * WHEEL_H, behavior: 'smooth' });
    items.push(item);
    wrap.appendChild(item);
  });
  const padBottom = document.createElement('div');
  padBottom.className = 'wheelPad';
  wrap.appendChild(padBottom);
  paint(selected);
  wrap.onscroll = () => {
    const idx = Math.max(0, Math.min(values.length - 1, Math.round(wrap.scrollTop / WHEEL_H)));
    if (idx !== wrap._wheelIndex) {
      wrap._wheelIndex = idx;
      paint(idx);
      onChange(values[idx]);
    }
    clearTimeout(wrap._snapTimer);
    wrap._snapTimer = setTimeout(() => {
      const target = wrap._wheelIndex * WHEEL_H;
      if (Math.abs(wrap.scrollTop - target) > 1) wrap.scrollTo({ top: target, behavior: 'smooth' });
    }, 120);
  };
  requestAnimationFrame(() => { wrap.scrollTop = selected * WHEEL_H; });
}
function openDuePicker() {
  const base = sheetDue ? new Date(sheetDue) : new Date();
  if (!sheetDue) base.setHours(0, 0, 0, 0);
  pickerDate = new Date(base.getFullYear(), base.getMonth(), base.getDate(), 0, 0, 0, 0);
  pickerViewMonth = new Date(base.getFullYear(), base.getMonth(), 1);
  pickerHour = sheetDue ? base.getHours() : 0;
  pickerMinute = sheetDue ? base.getMinutes() : 0;
  el.dueMain.classList.add('hidden');
  el.duePickerView.classList.remove('hidden');
  if (el.duePanel.firstElementChild) el.duePanel.firstElementChild.scrollTop = 0;
  renderCalendar();
  buildTimeWheel(el.hourWheel, HOUR_VALUES, pickerHour, (v) => { pickerHour = v; updatePickerPreview(); });
  buildTimeWheel(el.minuteWheel, MINUTE_VALUES, pickerMinute, (v) => { pickerMinute = v; updatePickerPreview(); });
  updatePickerPreview();
}
function confirmDuePicker() {
  sheetDue = pickerTimestamp();
  fillDueTime();
  showDueMain();
}
function renderRemindList() {
  el.remindList.innerHTML = '';
  const none = document.createElement('button');
  none.textContent = isEnglishUI() ? 'No reminder' : '不提醒';
  none.className = sheetHours ? '' : 'on';
  none.onclick = () => { sheetHours = 0; renderRemindList(); };
  el.remindList.appendChild(none);
  [1, 2, 4, 8, 12, 24, 48].forEach((h) => {
    const b = document.createElement('button');
    b.textContent = isEnglishUI() ? `${h} h` : `${h} 小时`;
    b.className = sheetHours === h ? 'on' : '';
    b.onclick = () => { sheetHours = h; renderRemindList(); setTimeout(() => b.scrollIntoView({ block: 'center' }), 60); };
    el.remindList.appendChild(b);
  });
}
async function saveDueSheet() {
  if (sheet.mode === 'new') {
    pendingDueAt = sheetDue;
    pendingRemindHours = sheetHours;
    closeDueSheet();
    render();
    return;
  }
  if (sheet.mode === 'edit' && taskEditCtx) {
    taskEditCtx.dueAt = sheetDue;
    taskEditCtx.remindHours = sheetHours;
    fillTaskEditDueBtn();
    closeDueSheet();
    return;
  }
  const r = await act('editTask', { id: sheet.taskId, dueAt: sheetDue, remindHours: sheetHours });
  if (r && r.ok) closeDueSheet();
  await refresh();
}

/* ---------------- 任务增删改 ---------------- */
async function act(type, payload) {
  try { return await api.action('local', type, payload || {}); }
  catch (e) { return { ok: false, error: e && e.message }; }
}
async function refresh() { S = await api.getState(); render(); }

function autoGrowTask() {
  const ta = el.newTask;
  if (!ta) return;
  ta.style.height = 'auto';
  ta.style.height = Math.min(160, ta.scrollHeight) + 'px';
}

// 建一条任务并把 fileArray（{name,data}）作为它的附件保存；返回是否成功
async function createTaskWith(text, fileArray, opts) {
  const options = opts || {};
  const files = fileArray || [];
  const r = await act('addTask', {
    text,
    dueAt: options.dueAt || 0,
    remindHours: options.remindHours || 0,
    linkType: options.linkType || '',
    linkTarget: options.linkTarget || '',
    files: files.map((f) => ({ name: f.name, data: f.data }))
  });
  if (!r || !r.ok) { toast((r && r.error) || '发布失败'); return false; }
  let targetId = r.createdId;
  if (!targetId) {
    await refresh();
    const created = tasks().find((x) => x.text === text && x.creatorId === 'me');
    if (created) targetId = created.id;
  }
  const saved = Number((r && r.filesSaved) || 0);
  for (let i = saved; i < files.length; i++) {
    const f = files[i];
    const up = await api.attachFile({ taskId: targetId, name: f.name, data: f.data, fileId: f.id || undefined, append: i > 0 });
    if (!up || !up.ok) toast((up && up.error) || '任务文件保存失败');
  }
  await refresh();
  setTimeout(focusComposer, 60);
  return true;
}

async function addTask() {
  const text = el.newTask.value.trim();
  if (!text) return;
  el.newTask.value = '';
  autoGrowTask();
  const ok = await createTaskWith(text, pendingTaskFiles, {
    dueAt: pendingDueAt,
    remindHours: pendingRemindHours,
    linkType: pendingLinkType,
    linkTarget: pendingLinkTarget
  });
  if (!ok) {
    el.newTask.value = text;
    autoGrowTask();
    return;
  }
  pendingTaskFiles = [];
  pendingDueAt = 0;
  pendingRemindHours = 0;
  resetPendingLink();
  renderFileChip();
}

// 从外部拖入的文本直接建成任务（微信文本消息等），可同时带附件
async function addTaskDirect(text, fileArray) {
  const clean = String(text || '').trim();
  if (!clean && !(fileArray && fileArray.length)) return;
  const label = clean || (isEnglishUI() ? 'File' : '文件');
  const ok = await createTaskWith(label, fileArray || []);
  if (ok) toast(isEnglishUI() ? 'Task added from dropped content' : '已从拖入内容新建任务');
}

async function toggleTask(id) {
  const t = taskById(id);
  if (!t) return;
  t.done = !t.done;
  t.doneAt = t.done ? Date.now() : 0;
  editingId = null;
  render();
  await act('toggleTask', { id });
}

async function deleteTask(id) {
  const t = taskById(id);
  if (!t) return;
  const msg = t.done
    ? '从已完成记录里彻底删掉这条？'
    : '删除这条任务？';
  if (!(await askConfirm(msg, { title: '删除任务', okText: '删除', danger: true }))) return;
  await act('deleteTask', { id });
  await refresh();
  setTimeout(focusComposer, 80);
}

function fillTaskEditDueBtn() {
  if (!el.taskEditDueBtn) return;
  const due = (taskEditCtx && taskEditCtx.dueAt) || 0;
  const hours = (taskEditCtx && taskEditCtx.remindHours) || 0;
  const label = due
    ? `${fmtDue(due)}${hours ? ` · ${isEnglishUI() ? `${h}h before` : `提前${hours}h`}` : ''}`
    : (isEnglishUI() ? 'Due / reminder: none' : '截止 / 提醒：未设置');
  el.taskEditDueBtn.textContent = `⏰ ${label}`;
  el.taskEditDueBtn.classList.toggle('on', !!due);
}
function startEdit(id) {
  const t = taskById(id);
  if (!t) return;
  taskEditCtx = { id, dueAt: t.dueAt || 0, remindHours: t.remindHours || 0 };
  editingId = id;
  el.taskEditTitle.textContent = isEnglishUI() ? 'Edit task' : '编辑任务';
  fillTaskEditDueBtn();
  el.taskEditText.value = t.text;
  taskEditLinkType = t.linkType || '';
  taskEditLinkTarget = t.linkTarget || '';
  el.taskEditLinkInput.value = taskEditLinkTarget;
  el.taskEditLinkStatus.textContent = taskEditLinkTarget
    ? (taskEditLinkType === 'url' ? '网页链接' : '本地路径') : '';
  renderTaskFileBox(t);
  el.taskEditPanel.classList.remove('hidden');
  setTimeout(() => { el.taskEditText.focus(); el.taskEditText.setSelectionRange(el.taskEditText.value.length, el.taskEditText.value.length); }, 80);
}
function closeTaskEditor() {
  el.taskEditPanel.classList.add('hidden');
  taskEditCtx = null;
  editingId = null;
}
async function saveTaskEditor() {
  if (!taskEditCtx) return;
  const { id } = taskEditCtx;
  const t = taskById(id);
  if (!t) return closeTaskEditor();
  const val = el.taskEditText.value.replace(/\r\n/g, '\n').trim();
  if (!val) { toast('任务内容不能为空'); el.taskEditText.focus(); return; }
  const linkInput = el.taskEditLinkInput.value.trim();
  const lr = normalizeTaskLink(linkInput ? (taskEditLinkType || 'url') : '', linkInput);
  if (!lr.ok) { toast(lr.error); return; }
  const nextType = lr.empty ? '' : (lr.type || taskEditLinkType);
  const nextTarget = lr.empty ? '' : lr.target;
  const nextDue = taskEditCtx.dueAt || 0;
  const nextHours = taskEditCtx.remindHours || 0;
  if (val !== t.text || nextType !== (t.linkType || '') || nextTarget !== (t.linkTarget || '')
      || nextDue !== (t.dueAt || 0) || nextHours !== (t.remindHours || 0)) {
    await act('editTask', { id, text: val, linkType: nextType, linkTarget: nextTarget, dueAt: nextDue, remindHours: nextHours });
  }
  closeTaskEditor();
  await refresh();
}

/* ---------------- 设置 ---------------- */
function renderSettings() {
  const mark = (wrap, val) => {
    if (!wrap) return;
    Array.from(wrap.querySelectorAll('button')).forEach((b) => b.classList.toggle('on', b.dataset.v === val));
  };
  mark(el.themeSeg, S.theme || 'system');
  mark(el.fontSeg, S.fontSize || 'm');
  mark(el.langSeg, S.lang || 'zh');
  el.autoStartChk.checked = !!S.autoStart;
  el.notifyDueChk.checked = S.notifyDue !== false;
}
function openSettings() {
  el.settingsPanel.classList.remove('hidden');
  renderSettings();
  api.filesInfo().then((r) => {
    if (r && r.ok) el.filesInfoText.textContent = `任务文件目录：${r.root} · 共 ${r.files} 个附件`;
  }).catch(() => {});
}

/* ---------------- 事件绑定 ---------------- */
function bind() {
  const releaseHold = () => {
    if (!firstRunHold) return;
    firstRunHold = false;
    restSuppressUntil = Date.now() + 4000;
  };
  window.addEventListener('pointerdown', releaseHold, { once: true });
  window.addEventListener('keydown', releaseHold, { once: true });
  el.btnAddTask.onclick = () => addTask();
  el.newTask.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' && !e.shiftKey && !e.ctrlKey && !e.metaKey) { e.preventDefault(); addTask(); }
  });
  el.newTask.addEventListener('input', autoGrowTask);
  el.newTask.addEventListener('focus', () => { clearTimeout(collapseTimer); });

  // Ctrl+V 粘贴文件：直接作为待发布附件
  el.newTask.addEventListener('paste', async (e) => {
    const cd = e.clipboardData;
    const inline = cd && cd.files ? Array.from(cd.files) : [];
    if (inline.length) {
      e.preventDefault();
      for (const f of inline) await attachPendingFile(f);
      return;
    }
    try {
      const r = await api.readClipboardFiles();
      if (r && r.ok && r.files && r.files.length) {
        e.preventDefault();
        for (const f of r.files) await attachPendingFile({ name: f.name, size: f.size }, f.data);
      }
    } catch (err) { /* 普通文字粘贴照常 */ }
  });

  // 拖文件 / 拖文本（微信文本消息）到窗口任意位置，避免浏览器导航白屏
  document.addEventListener('dragover', (e) => {
    if (!e.dataTransfer) return;
    // 一律允许 drop：微信/QQ 拖文本消息时 types 可能是私有格式，不能只认 Files/text/plain
    e.preventDefault();
  });
  document.addEventListener('drop', async (e) => {
    const dt = e.dataTransfer;
    if (!dt) return;
    if (e.target && e.target.closest && e.target.closest('#attachDrop')) return;
    const types = Array.from(dt.types || []);
    const files = dt.files ? Array.from(dt.files) : [];
    e.preventDefault();

    // 读文本：微信/QQ 拖文本消息时 dataTransfer 常是私有格式，标准 text/plain 读不到。
    // 依次尝试 dataTransfer 各格式 → 系统剪贴板（这类拖放几乎总会把文本写进剪贴板）。
    let droppedText = '';
    if (!files.length) {
      for (const fmt of ['text/plain', 'Text', 'text/unicode', 'text/html']) {
        try { droppedText = dt.getData(fmt) || ''; } catch (err) { droppedText = ''; }
        if (fmt === 'text/html' && droppedText) {
          const div = document.createElement('div');
          div.innerHTML = droppedText;
          droppedText = div.textContent || div.innerText || '';
        }
        if (droppedText) break;
      }
      // 兜底：从系统剪贴板读（微信拖文本消息会把文本写入剪贴板）
      if (!droppedText && api.readClipboardText) {
        try {
          const cr = await api.readClipboardText();
          if (cr && cr.ok && cr.text) droppedText = cr.text;
        } catch (err) { /* 读不到就算了 */ }
      }
      droppedText = String(droppedText || '').trim();
      // 诊断：拖入了却读不到文本时提示格式，便于定位微信到底给了什么
      if (!droppedText && types.length) toast('未识别拖入内容，格式：' + types.join(', '));
    }

    // 纯文本：直接建成任务
    if (droppedText && !files.length) { await addTaskDirect(droppedText, []); return; }

    // 有文件：读成字节
    const fileArray = [];
    for (const f of files) {
      try {
        const data = new Uint8Array(await f.arrayBuffer());
        if (data.length) fileArray.push({ name: f.name, data });
      } catch (err) { /* 跳过读不出的文件 */ }
    }
    // 文本 + 文件：一次建成带附件的任务；只有文件：作为待发布附件
    if (droppedText && fileArray.length) { await addTaskDirect(droppedText, fileArray); return; }
    for (const f of fileArray) await addPendingFile(f.name, f.data);
  });

  el.dueBtn.onclick = () => openDueSheet('new');
  el.linkUrlBtn.onclick = () => openLinkEditor('url');
  // 电脑图标：有文件时点击继续添加，不弹“替换”
  el.linkPathBtn.onclick = () => openAttachPanel({ mode: 'composer' });
  el.linkSave.onclick = saveLinkEditor;
  el.linkClear.onclick = () => { resetPendingLink(); toast('已清除链接'); };
  el.linkEditorClose.onclick = closeLinkEditor;
  el.linkInput.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') { e.preventDefault(); saveLinkEditor(); }
    if (e.key === 'Escape') { e.preventDefault(); closeLinkEditor(); }
  });

  el.doneBar.onclick = () => { renderDoneList(); el.donePanel.classList.remove('hidden'); };
  el.doneClose.onclick = () => el.donePanel.classList.add('hidden');
  el.donePanel.addEventListener('click', (e) => { if (e.target === el.donePanel) el.donePanel.classList.add('hidden'); });
  el.doneSearch.addEventListener('input', () => {
    doneQuery = el.doneSearch.value;
    el.clearSearch.classList.toggle('hidden', !doneQuery);
    renderDoneList();
  });
  el.clearSearch.onclick = () => { el.doneSearch.value = ''; doneQuery = ''; el.clearSearch.classList.add('hidden'); renderDoneList(); };

  // 附件面板
  el.attachClose.onclick = closeAttachPanel;
  el.attachCancel.onclick = closeAttachPanel;
  el.attachPanel.addEventListener('click', (e) => { if (e.target === el.attachPanel) closeAttachPanel(); });
  // 文件框透明覆盖在拖拽区上：点击就是真实手势，选中后直接把所有文件加入待发布附件
  el.attachInput.addEventListener('change', async () => {
    const files = Array.from(el.attachInput.files || []);
    if (!files.length) return;
    for (const f of files) await attachPendingFile(f);
    el.attachInput.value = '';
    closeAttachPanel();
  });
  el.attachDrop.addEventListener('dragover', (e) => { e.preventDefault(); el.attachDrop.classList.add('over'); });
  el.attachDrop.addEventListener('dragleave', () => el.attachDrop.classList.remove('over'));
  el.attachDrop.addEventListener('drop', async (e) => {
    e.preventDefault();
    e.stopPropagation();
    el.attachDrop.classList.remove('over');
    const files = Array.from((e.dataTransfer && e.dataTransfer.files) || []);
    for (const f of files) await attachPendingFile(f);
    if (files.length) closeAttachPanel();
  });
  el.attachPick.onclick = () => el.attachInput.click();
  el.attachSave.onclick = saveAttachFile;

  // 任务编辑
  el.taskEditClose.onclick = closeTaskEditor;
  el.taskEditCancel.onclick = closeTaskEditor;
  el.taskEditPanel.addEventListener('click', (e) => { if (e.target === el.taskEditPanel) closeTaskEditor(); });
  el.taskEditSave.onclick = saveTaskEditor;
  el.taskEditLinkOk.onclick = () => {
    const r = normalizeTaskLink(el.taskEditLinkInput.value.trim() ? (taskEditLinkType || 'url') : '', el.taskEditLinkInput.value);
    if (!r.ok) { toast(r.error); return; }
    taskEditLinkType = r.empty ? '' : (r.type || taskEditLinkType);
    taskEditLinkTarget = r.empty ? '' : r.target;
    el.taskEditLinkStatus.textContent = taskEditLinkTarget ? (taskEditLinkType === 'url' ? '网页链接' : '本地路径') : '';
    toast(r.empty ? '已清除链接' : '链接已就绪，点保存生效');
  };
  el.taskEditLinkClear.onclick = () => {
    el.taskEditLinkInput.value = '';
    taskEditLinkType = '';
    taskEditLinkTarget = '';
    el.taskEditLinkStatus.textContent = '';
    toast('已清除链接');
  };
  el.taskFileUpload.onclick = () => {
    if (!taskEditCtx) return;
    openAttachPanel({ mode: 'task', taskId: taskEditCtx.id, append: true });
  };
  el.taskFileOpen.onclick = () => {
    if (!taskEditCtx) return;
    api.openTaskFile({ taskId: taskEditCtx.id }).then((r) => {
      if (!r || !r.ok) toast((r && r.error) || '打开文件失败');
    });
  };
  el.taskFileFolder.onclick = () => {
    if (!taskEditCtx) return;
    api.openTaskFolder({ taskId: taskEditCtx.id }).then((r) => {
      if (!r || !r.ok) toast((r && r.error) || '打开任务文件夹失败');
    });
  };

  // 截止面板
  el.dueClose.onclick = closeDueSheet;
  el.dueCancel.onclick = closeDueSheet;
  el.duePanel.addEventListener('click', (e) => { if (e.target === el.duePanel) closeDueSheet(); });
  el.clearDue.onclick = () => { sheetDue = 0; sheetHours = 0; fillDueTime(); renderRemindList(); toast(isEnglishUI() ? 'Due time cleared. Click Save to apply.' : '已清除截止，点保存生效'); };
  el.dueSave.onclick = saveDueSheet;
  el.dueTime.onclick = openDuePicker;
  el.dueCalBtn.onclick = openDuePicker;
  el.dateCancel.onclick = showDueMain;
  el.dateOk.onclick = confirmDuePicker;
  el.calPrev.onclick = () => { pickerViewMonth = new Date(pickerViewMonth.getFullYear(), pickerViewMonth.getMonth() - 1, 1); renderCalendar(); };
  el.calNext.onclick = () => { pickerViewMonth = new Date(pickerViewMonth.getFullYear(), pickerViewMonth.getMonth() + 1, 1); renderCalendar(); };
  el.taskEditDueBtn.onclick = () => openDueSheet('edit', taskEditCtx && taskEditCtx.id);

  // 更新
  el.checkUpdateBtn.onclick = doCheckUpdate;
  el.updateClose.onclick = closeUpdatePanel;
  el.updateCancel.onclick = closeUpdatePanel;
  el.updatePanel.addEventListener('click', (e) => { if (e.target === el.updatePanel) closeUpdatePanel(); });
  el.updateOk.onclick = startUpdateDownload;

  // 设置
  el.btnSettings.onclick = openSettings;
  el.settingsClose.onclick = () => el.settingsPanel.classList.add('hidden');
  el.settingsPanel.addEventListener('click', (e) => { if (e.target === el.settingsPanel) el.settingsPanel.classList.add('hidden'); });
  el.themeSeg.onclick = async (e) => { const b = e.target.closest('button'); if (b) { await api.setTheme(b.dataset.v); await refresh(); } };
  el.fontSeg.onclick = async (e) => { const b = e.target.closest('button'); if (b) { await api.setFont(b.dataset.v); await refresh(); } };
  el.langSeg.onclick = async (e) => { const b = e.target.closest('button'); if (b) { await api.setLang(b.dataset.v); await refresh(); } };
  el.autoStartChk.onchange = async () => {
    const want = el.autoStartChk.checked;
    const r = await api.setAutoStart(want);
    if (r && r.ok === false) {
      el.autoStartChk.checked = !want;
      toast(r.error || trText('设置开机自启失败'));
      return;
    }
    toast(want ? trText('已设置开机自动启动') : trText('已关闭开机自动启动'));
    await refresh();
  };
  el.notifyDueChk.onchange = async () => { await api.setNotify(el.notifyDueChk.checked); await refresh(); };
  el.exportDataBtn.onclick = async () => {
    const r = await api.exportData(S.lang || 'zh');
    if (r && r.ok) toast(`已导出 ${r.name}`);
  };
  el.importDataBtn.onclick = async () => {
    const ok = await askConfirm('导入备份会覆盖当前所有任务，确定继续吗？', { title: '导入备份', okText: '导入', danger: true });
    if (!ok) return;
    const r = await api.importData(S.lang || 'zh');
    if (r && r.ok) toast('导入成功');
    else if (r && !r.canceled) toast((r && r.error) || '导入失败');
  };

  // 窗口控制
  el.btnClose.onclick = () => api.close();
  el.btnPin.onclick = async () => { await api.pin(!S.pin); };
  el.btnMiniNow.onclick = () => {
    closeLinkEditor();
    if (document.activeElement && document.activeElement.blur) document.activeElement.blur();
    clearTimeout(collapseTimer);
    clearTimeout(expandTimer);
    clearTimeout(edgeLeaveTimer);
    hoverInside = false;
    edgeHover = false;
    expandSuppressUntil = Date.now() + 700;
    setMini(true);
  };

  el.confirmCancel.onclick = () => settleConfirm(false);
  el.confirmOk.onclick = () => settleConfirm(true);
  el.confirmPanel.addEventListener('click', (e) => { if (e.target === el.confirmPanel) settleConfirm(false); });
  document.addEventListener('keydown', (e) => {
    if (!confirmResolver) return;
    if (e.key === 'Enter') { e.preventDefault(); settleConfirm(confirmDefaultOk); }
    else if (e.key === 'Escape') { e.preventDefault(); settleConfirm(false); }
  });

  // 鼠标移入/移出 + 失焦：自动收成小条
  document.body.addEventListener('mouseenter', () => {
    hoverInside = true;
    edgeHover = false;
    clearTimeout(collapseTimer);
    clearTimeout(edgeLeaveTimer);
    clearTimeout(expandTimer);
    if (miniMode && !dragExpanding && Date.now() >= expandSuppressUntil) {
      expandTimer = setTimeout(() => {
        if (miniMode && !dragExpanding && Date.now() >= expandSuppressUntil) setMini(false);
      }, 260);
    }
  });
  document.body.addEventListener('mousemove', (e) => {
    const r = el.app.getBoundingClientRect();
    edgeHover = e.clientX - r.left <= 8 || r.right - e.clientX <= 8 || e.clientY - r.top <= 8 || r.bottom - e.clientY <= 8;
  });
  document.body.addEventListener('mouseleave', () => {
    hoverInside = false;
    edgeHover = false;
    if (document.activeElement === el.newTask && !el.newTask.value.trim()) el.newTask.blur();
    restSuppressUntil = Math.max(restSuppressUntil, Date.now() + 3000);
    clearTimeout(collapseTimer);
    collapseTimer = setTimeout(() => { if (canRest()) setMini(true); }, 3000);
  });
  if (api.onWindowResizing) {
    api.onWindowResizing((on) => {
      windowResizing = !!on;
      clearTimeout(resizeSettleTimer);
      if (windowResizing) clearTimeout(collapseTimer);
      else resizeSettleTimer = setTimeout(() => {
        if (!miniMode && !edgeHover && hoverInside === false) scheduleRest(3000);
      }, 700);
    });
  }
  if (api.onWindowFocus) {
    api.onWindowFocus((focused) => {
      windowFocused = !!focused;
      if (focused) {
        clearTimeout(collapseTimer);
        if (miniMode && !dragExpanding && Date.now() >= expandSuppressUntil) {
          clearTimeout(expandTimer);
          expandTimer = setTimeout(() => {
            if (miniMode && !dragExpanding && Date.now() >= expandSuppressUntil) setMini(false);
          }, 260);
        }
      } else { hoverInside = false; edgeHover = false; scheduleRest(3000); }
    });
  }
  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'hidden') { hoverInside = false; windowFocused = false; scheduleRest(3000); }
    else { windowFocused = true; clearTimeout(collapseTimer); }
  });

  // 拖动窗口：展开态拖顶栏，迷你态拖小条
  const barEl = document.querySelector('.bar');
  let dragOn = false, dragRaf = 0, dragFrom = null, dragLast = null, dragCaptureEl = null;
  const endDrag = (e) => {
    if (!dragOn) return;
    dragOn = false;
    dragExpanding = false;
    if (dragRaf) { cancelAnimationFrame(dragRaf); dragRaf = 0; }
    api.dragEnd();
    dragFrom = null; dragLast = null;
    try { if (dragCaptureEl) dragCaptureEl.releasePointerCapture(e.pointerId); } catch (err) { /* ignore */ }
    dragCaptureEl = null;
  };
  const beginDrag = (e, captureEl) => {
    if (e.button !== 0) return;
    clearTimeout(expandTimer);
    if (miniMode) dragExpanding = true;
    dragOn = true;
    dragCaptureEl = captureEl;
    try { captureEl.setPointerCapture(e.pointerId); } catch (err) { /* ignore */ }
    api.dragStart();
    dragFrom = { x: e.screenX, y: e.screenY };
    dragLast = { x: e.screenX, y: e.screenY };
    e.preventDefault();
  };
  barEl.addEventListener('pointerdown', (e) => {
    if (e.target.closest('button,input,.brand,.ctrls')) return;
    beginDrag(e, barEl);
  });
  el.tasks.addEventListener('pointerdown', (e) => {
    if (!miniMode) return;
    if (e.target.closest('button,input,a')) return;
    beginDrag(e, el.app);
  });
  const onDragMove = (e) => {
    if (!dragOn) return;
    dragLast = { x: e.screenX, y: e.screenY };
    if (dragRaf) return;
    dragRaf = requestAnimationFrame(() => {
      dragRaf = 0;
      if (dragFrom && dragLast) api.dragMove(dragLast.x - dragFrom.x, dragLast.y - dragFrom.y);
    });
  };
  barEl.addEventListener('pointermove', onDragMove);
  el.app.addEventListener('pointermove', onDragMove);
  ['pointerup', 'pointercancel', 'lostpointercapture'].forEach((ev) => {
    barEl.addEventListener(ev, endDrag);
    el.app.addEventListener(ev, endDrag);
  });

  window.addEventListener('resize', autoGrowTask);
}

/* ---------------- 检查更新 ---------------- */
function openUpdatePanel() { el.updatePanel.classList.remove('hidden'); }
function closeUpdatePanel() { el.updatePanel.classList.add('hidden'); }
function setUpdateUi(state, percent, received, total) {
  updateUiState = state;
  if (!el.updateProgress) return;
  el.updateProgress.classList.toggle('hidden', state !== 'downloading' && state !== 'done');
  el.updateBarFill.style.width = `${Math.max(0, Math.min(100, Number(percent) || 0))}%`;
  if (state === 'downloading') {
    el.updateProgressText.textContent = total
      ? `${fmtBytes(received)} / ${fmtBytes(total)} · ${Math.round(Number(percent) || 0)}%`
      : `${fmtBytes(received)} · ${trText('后台下载中')}`;
    el.updateOk.textContent = trText('后台下载中');
    el.updateOk.disabled = true;
    el.updateCancel.textContent = trText('关闭');
  } else if (state === 'done') {
    el.updateProgressText.textContent = trText('下载完成，点击安装');
    el.updateOk.textContent = trText('立即安装');
    el.updateOk.disabled = false;
    el.updateCancel.textContent = trText('稍后安装');
  } else if (state === 'checking') {
    el.updateOk.textContent = trText('检查中…');
    el.updateOk.disabled = true;
    el.updateCancel.textContent = trText('关闭');
  } else if (state === 'error') {
    el.updateOk.textContent = trText('检查失败，请稍后重试');
    el.updateOk.disabled = true;
    el.updateCancel.textContent = trText('关闭');
  } else {
    el.updateOk.textContent = updateInfo && updateInfo.available ? trText('更新版本') : trText('检查更新');
    el.updateOk.disabled = !(updateInfo && updateInfo.available && updateInfo.asset && updateInfo.asset.url);
    el.updateCancel.textContent = trText('关闭');
  }
}
async function doCheckUpdate() {
  openUpdatePanel();
  el.updateLine.textContent = trText('检查中…');
  el.updateNotes.innerHTML = '';
  el.updateTip.textContent = '';
  setUpdateUi('checking');
  let r;
  try {
    const prev = await api.updateStatus();
    r = await api.checkUpdate();
    // 上次下载的包必须和当前最新版本资产同名才复用；否则是旧版遗留（例如误下的 mac 包），忽略它
    const sameAsset = prev && prev.done && prev.path && prev.asset_name && r.asset && prev.asset_name === r.asset.name;
    updateSavedPath = sameAsset ? prev.path : '';
  }
  catch (e) { r = { ok: false, error: e && e.message }; }
  if (!r || !r.ok) {
    el.updateLine.textContent = trText('检查失败，请稍后重试');
    el.updateTip.textContent = (r && r.error) || '';
    setUpdateUi('error');
    return;
  }
  updateInfo = r;
  if (r.available && r.asset) {
    el.updateLine.textContent = `${trText('发现新版本')} ${r.latest}（${trText('当前版本')} ${r.current}）`;
    (r.notes || []).forEach((n) => {
      const li = document.createElement('li');
      li.textContent = n;
      el.updateNotes.appendChild(li);
    });
    el.updateTip.textContent = `${r.asset.name} · ${fmtBytes(r.asset.size || 0)}`;
  } else if (r.available) {
    el.updateLine.textContent = `${trText('仓库暂无极简版发布包')} ${r.latest}`;
    el.updateTip.textContent = trText('仓库里没有找到安装包');
  } else {
    el.updateLine.textContent = `${trText('已是最新版本')} ${r.current}`;
    el.updateTip.textContent = '';
  }
  if (updateSavedPath && r.available && r.asset) { setUpdateUi('done', 100, 0, 0); return; }
  setUpdateUi('idle');
}
async function pollUpdateStatus() {
  if (updatePollTimer) clearInterval(updatePollTimer);
  const tick = async () => {
    let s;
    try { s = await api.updateStatus(); } catch (e) { return; }
    if (!s) return;
    if (s.error && !s.active && !s.done) {
      setUpdateUi('error');
      el.updateTip.textContent = s.error;
      if (updatePollTimer) { clearInterval(updatePollTimer); updatePollTimer = null; }
      return;
    }
    if (s.active) {
      const total = Number(s.total) || 0;
      const received = Number(s.received) || 0;
      setUpdateUi('downloading', total ? Math.min(99, Math.round(received * 100 / total)) : 0, received, total);
      return;
    }
    if (s.done) {
      updateSavedPath = s.path;
      setUpdateUi('done', 100, Number(s.received) || 0, Number(s.total) || 0);
      if (updatePollTimer) { clearInterval(updatePollTimer); updatePollTimer = null; }
    }
  };
  await tick();
  updatePollTimer = setInterval(tick, 1000);
}
async function startUpdateDownload() {
  if (updateUiState === 'done' && updateSavedPath) {
    api.openPath(updateSavedPath).catch(() => toast(trText('打开安装包失败')));
    return;
  }
  if (!updateInfo || !updateInfo.asset || !updateInfo.asset.url) { toast(trText('仓库里没有找到安装包')); return; }
  const asset = updateInfo.asset;
  setUpdateUi('downloading', 0, 0, asset.size || 0);
  el.updateTip.textContent = '';
  let r;
  try { r = await api.downloadUpdate(asset.url, asset.name, asset.size || 0); }
  catch (e) { r = { ok: false, error: e && e.message }; }
  if (!r || !r.ok) {
    setUpdateUi('error');
    el.updateTip.textContent = (r && r.error) || trText('下载失败');
    return;
  }
  updateSavedPath = r.path || '';
  pollUpdateStatus();
}

/* ---------------- 到点提醒 ---------------- */
function loadFired() {
  if (firedKeys) return firedKeys;
  try { firedKeys = JSON.parse(localStorage.getItem('tdlvv_lite_fired') || '{}') || {}; }
  catch (e) { firedKeys = {}; }
  return firedKeys;
}
function saveFired() {
  try { localStorage.setItem('tdlvv_lite_fired', JSON.stringify(firedKeys)); } catch (e) { /* ignore */ }
}
async function checkReminders() {
  if (!S || S.notifyDue === false || !api.notify) return;
  const now = Date.now();
  const fired = loadFired();
  let dirty = false;
  for (const t of tasks()) {
    if (t.done || t.closed) continue;
    const due = t.dueAt || 0;
    if (!due) continue;
    const early = t.remindAt || 0;
    const points = [];
    if (early && early !== due) {
      points.push({ key: `early:${t.id}:${early}`, at: early, label: isEnglishUI() ? `Reminder ${t.remindHours}h before` : `提前${t.remindHours || 0}小时提醒` });
    }
    points.push({ key: `due:${t.id}:${due}`, at: due, label: isEnglishUI() ? 'Due now' : '已到截止时间' });
    for (const p of points) {
      if (p.at > now || now - p.at > 6 * 3600 * 1000) continue;
      if (fired[p.key]) continue;
      fired[p.key] = now;
      dirty = true;
      const text = String(t.text || '').replace(/\s+/g, ' ').slice(0, 80);
      const body = `${text}（${p.label} · ${fmtDue(due)}）`;
      try { await api.notify(isEnglishUI() ? 'TDLVV · Due reminder' : 'TDLVV · 截止提醒', body); }
      catch (e) { /* 通知失败不阻断界面 */ }
    }
  }
  if (dirty) saveFired();
}

/* ---------------- 启动 ---------------- */
async function init() {
  bind();
  api.onState((v) => { S = v; render(); });
  if (api.onShow) api.onShow(() => {
    firstRunHold = false;
    restSuppressUntil = Date.now() + 4000;
    if (miniMode) setMini(false);
    // 从极小尺寸还原后让 WebView 立刻按新尺寸重排一次，避免内容区仍是空白。
    requestAnimationFrame(() => window.dispatchEvent(new Event('resize')));
    setTimeout(focusComposer, 120);
  });
  api.onOpenTask(({ taskId }) => {
    if (!taskId) return;
    if (miniMode) setMini(false);
    setTimeout(() => startEdit(taskId), 260);
  });
  S = await api.getState();
  firstRunHold = !!S.firstRun || S.windowShown === false;
  render();
  checkReminders();
  setInterval(autoRestTick, 500);
  setInterval(checkReminders, 15000);
}
init();
})();
