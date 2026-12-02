'use strict';
/* Tauri 适配层：把 Electron 的 window.api 接口映射到 Tauri commands，
   这样 lite 的 app.js 可以原样复用。 */
(function () {
  const invoke = window.__TAURI_INTERNALS__?.invoke;
  if (!invoke) { console.error('Tauri invoke 不可用'); return; }

  const listeners = {};

  // Tauri 2 的事件监听走 event 插件命令；回调通过 transformCallback 注册到内部表
  function listen(event, cb) {
    const handler = window.__TAURI_INTERNALS__.transformCallback((e) => cb(e && e.payload));
    invoke('plugin:event|listen', { event, target: { kind: 'Any' }, handler }).catch(() => {});
  }

  const noop = (ok = true) => Promise.resolve({ ok });

  const pixRatio = () => window.devicePixelRatio || 1;
  const phys = (v) => Math.round((Number(v) || 0) * pixRatio());
  const curBounds = () => {
    const z = pixRatio();
    return {
      x: Math.round((window.screenX || 0) * z),
      y: Math.round((window.screenY || 0) * z),
      w: Math.round((window.outerWidth || 408) * z),
      h: Math.round((window.outerHeight || 680) * z),
    };
  };

  // 渲染层监听 resize，把新尺寸交给后端写盘。节流避免频繁写文件。
  let boundsTimer = null;
  window.addEventListener('resize', () => {
    if (boundsTimer) clearTimeout(boundsTimer);
    boundsTimer = setTimeout(() => {
      boundsTimer = null;
      invoke('save_bounds', { payload: curBounds() }).catch(() => {});
    }, 350);
  });

  window.api = {
    getState: () => invoke('get_state'),
    onState: (cb) => listen('state', cb),
    onShow: (cb) => listen('tdlvv-show', cb),
    onWindowResizing: () => {},
    onWindowFocus: () => {},
    onOpenTask: () => {},

    exportData: () => invoke('dummy'),
    importData: () => invoke('dummy'),
    // 新建任务时把待发布附件一起交给后端，后端在同一个任务文件夹里写原始文件。
    action: (teamId, type, payload) => {
      const p = { type, ...(payload || {}) };
      if (Array.isArray(p.files)) {
        p.files = p.files.map((f) => ({ ...f, data: Array.from(f && f.data ? f.data : []) }));
      }
      return invoke('team_action', { payload: p });
    },


    setTheme: (theme) => invoke('set_theme', { theme }),
    setFont: (size) => invoke('set_font', { size }),
    setLang: (lang) => invoke('set_lang', { lang }),
    setNotify: (on) => invoke('set_notify', { on }),
    notify: (title, body) => invoke('notify_due', { title, body }),
    checkUpdate: () => invoke('update_check'),
    downloadUpdate: (url, name, total) => invoke('update_download', { url, name, total }),
    updateStatus: () => invoke('update_status'),
    setAutoStart: (on) => invoke('set_autostart', { on }),

    copy: (text) => navigator.clipboard?.writeText(text).then(() => ({ ok: true })).catch(() => ({ ok: false })) || noop(false),
    open: (url) => invoke('open_url', { url }),
    openPath: (path) => invoke('open_path', { path }),

    // Uint8Array 走普通数组传参，后端再还原成字节，避免 IPC 序列化差异
    attachFile: (payload) => invoke('attach_file', {
      payload: { ...payload, data: Array.from(payload && payload.data ? payload.data : []) }
    }),
    readClipboardFiles: () => Promise.resolve({ ok: true, files: [] }),
    readClipboardText: () => invoke('read_clipboard_text'),
    openTaskFile: (payload) => invoke('open_task_file', { payload }),
    openTaskFolder: (payload) => invoke('open_task_folder', { payload }),
    filesInfo: () => invoke('files_info'),

    pin: (on) => invoke('win_pin', { on }),
    // 把当前窗口数值随命令一起传给后端，避免后端在事件/命令里反向查询窗口。
    // 前端动画数值是 CSS 像素，而 Tauri 的 set_size/set_position 接收物理像素；
    // Retina 屏必须在这里换算，否则迷你条被压成一半高度，内容会被裁掉。
    mini: (on, height, topOffset) => invoke('win_mini', { payload: { on, height: phys(height), topOffset: phys(topOffset), ...curBounds() } }),
    miniNow: (on, height, topOffset) => invoke('win_mini', { payload: { on, height: phys(height), topOffset: phys(topOffset), ...curBounds() } }),
    miniStep: () => {},
    miniBegin: () => {},
    miniFrame: () => {},
    miniCommit: () => noop(),
    miniCommitNow: () => ({ ok: true }),
    miniAnchor: () => ({ ok: true }),
    min: () => invoke('dummy'),
    close: () => invoke('win_close'),
    dragStart: () => invoke('win_drag'),
    dragMove: () => noop(),
    dragEnd: () => noop(),
    quit: () => invoke('win_quit'),
    show: () => invoke('win_show')
  };
})();