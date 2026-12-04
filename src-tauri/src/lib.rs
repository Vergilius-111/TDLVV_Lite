use serde_json::{json, Map, Value};
use std::fs;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::menu::{MenuBuilder, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};

struct AppState {
    board: Mutex<Value>,
    prefs: Mutex<Value>,
    data_path: PathBuf,
    first_run: bool,
}

// 窗口当前是否处于可见状态：隐藏启动时禁止前端自动收成迷你条，
// 否则隐藏窗口里改尺寸会被忽略，首次唤起就变成“巨大的迷你条”。
static WINDOW_SHOWN: AtomicBool = AtomicBool::new(false);

// 迷你态切换前记住展开态的原始位置和尺寸，恢复时按原样还原。
struct MiniBounds {
    active: bool,
    base: Option<(i32, i32, u32, u32)>,
}
static MINI_BOUNDS: Mutex<MiniBounds> = Mutex::new(MiniBounds { active: false, base: None });

// 后台下载状态：前端每 1 秒查询一次，不依赖事件推送
#[derive(Clone)]
struct UpdateState {
    active: bool,
    done: bool,
    path: String,
    asset_name: String,
    received: u64,
    total: u64,
    error: String,
}
static UPDATE_STATE: Mutex<Option<UpdateState>> = Mutex::new(None);

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn rid() -> String {
    let chars = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mut x = n ^ (std::process::id() as u64) << 32;
    let mut out = String::new();
    for _ in 0..8 {
        out.push(chars[(x % chars.len() as u64) as usize] as char);
        x = x / chars.len() as u64 + 1;
    }
    out
}

// 单实例：用本机回环端口占用判定，Windows/macOS 都可靠且零外部依赖。
const SINGLE_INSTANCE_PORT: u16 = 9647;

fn show_request_path(data_path: &PathBuf) -> PathBuf {
    runtime_file(data_path, "tdlvv-lite-show.request")
}

fn runtime_file(data_path: &PathBuf, name: &str) -> PathBuf {
    let dir = data_path.parent().unwrap_or_else(|| Path::new("."));
    let probe = dir.join(".tdlvv-lite-write-test");
    if fs::write(&probe, b"").is_ok() {
        let _ = fs::remove_file(&probe);
        return dir.join(name);
    }
    let fallback = std::env::temp_dir().join("tdlvv-lite");
    let _ = fs::create_dir_all(&fallback);
    fallback.join(name)
}

// 返回 Some(listener) 表示拿到单实例锁；None 表示已有实例在运行。
fn acquire_instance_lock() -> Option<TcpListener> {
    TcpListener::bind(("127.0.0.1", SINGLE_INSTANCE_PORT)).ok()
}

fn request_show(data_path: &PathBuf) {
    let stamp = format!("{}:{}", std::process::id(), now_ms());
    let _ = fs::write(show_request_path(data_path), stamp);
}

fn default_board() -> Value {
    json!({
        "rev": 1,
        "boardId": rid(),
        "boardName": "我的任务",
        "kind": "local",
        "createdAt": now_ms(),
        "members": [{
            "id": "me", "name": "我", "role": "owner", "online": true,
            "JoinedAt": now_ms(), "lastSeen": now_ms()
        }],
        "tasks": [],
        "templates": [],
        "pending": [],
        "notices": [],
        "leftMembers": []
    })
}

fn load_board(path: &PathBuf) -> Value {
    if path.exists() {
        if let Ok(s) = fs::read_to_string(path) {
            if let Ok(v) = serde_json::from_str::<Value>(&s) {
                return v;
            }
        }
    }
    default_board()
}

fn default_prefs() -> Value {
    json!({
        "theme": "system",
        "fontSize": "m",
        "fontScale": 1.0,
        "lang": "zh",
        "pin": false,
        "notifyDue": true
    })
}

fn load_prefs(path: &PathBuf) -> Value {
    if path.exists() {
        if let Ok(s) = fs::read_to_string(path) {
            if let Ok(v) = serde_json::from_str::<Value>(&s) {
                let mut p = default_prefs();
                if let (Some(pm), Some(vm)) = (p.as_object_mut(), v.as_object()) {
                    for (k, val) in vm { pm.insert(k.clone(), val.clone()); }
                }
                return p;
            }
        }
    }
    default_prefs()
}

fn save_prefs(state: &AppState) -> Result<(), String> {
    let prefs = state.prefs.lock().map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(&*prefs).map_err(|e| e.to_string())?;
    if let Some(parent) = state.data_path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let path = state.data_path.with_file_name("tdlvv-lite-prefs.json");
    fs::write(path, text).map_err(|e| e.to_string())?;
    Ok(())
}

fn save_board(state: &AppState) -> Result<(), String> {
    let board = state.board.lock().map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(&*board).map_err(|e| e.to_string())?;
    if let Some(parent) = state.data_path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(&state.data_path, text).map_err(|e| e.to_string())?;
    Ok(())
}

fn build_view(state: &AppState) -> Value {
    let board = state.board.lock().unwrap().clone();
    let prefs = state.prefs.lock().unwrap().clone();
    let name = board["boardName"].as_str().unwrap_or("我的任务");
    json!({
        "named": true,
        "myName": "我",
        "theme": prefs["theme"].as_str().unwrap_or("system"),
        "fontSize": prefs["fontSize"].as_str().unwrap_or("m"),
        "fontScale": prefs["fontScale"].as_f64().unwrap_or(1.0),
        "lang": prefs["lang"].as_str().unwrap_or("zh"),
        "pin": prefs["pin"].as_bool().unwrap_or(false),
        "autoStart": prefs["autoStart"].as_bool().unwrap_or(false),
        "notifyDue": prefs["notifyDue"].as_bool().unwrap_or(true),
        "shot": true,
        "firstRun": state.first_run,
        "windowShown": WINDOW_SHOWN.load(Ordering::Relaxed),
        "platform": "win32",
        "taskFilesRoot": install_root(state).to_string_lossy().to_string(),
        "version": env!("CARGO_PKG_VERSION"),
        "board": {
            "id": "local",
            "kind": "local",
            "name": name,
            "role": "owner",
            "meId": "me",
            "online": true,
            "state": board
        }
    })
}

fn push_state(app: &AppHandle, state: &AppState) {
    let _ = app.emit("state", build_view(state));
}

// Tauri/tao 在 transparent + decorations:false 的窗口上仍可能保留 Windows 标准边框样式，
// 表现为窗口四周 1px 深灰线 + 系统立体阴影。这里在窗口创建后直接去掉这些非客户区样式。
#[cfg(windows)]
fn strip_native_border(win: &WebviewWindow) {
    use std::ffi::c_void;

    type Hwnd = *mut c_void;
    type LongPtr = isize;

    unsafe extern "system" {
        fn GetWindowLongPtrW(hWnd: Hwnd, nIndex: i32) -> LongPtr;
        fn SetWindowLongPtrW(hWnd: Hwnd, nIndex: i32, dwNewLong: LongPtr) -> LongPtr;
        fn SetWindowPos(
            hWnd: Hwnd,
            hWndInsertAfter: Hwnd,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            uFlags: u32,
        ) -> i32;
    }

    const GWL_STYLE: i32 = -16;
    const GWL_EXSTYLE: i32 = -20;
    const WS_POPUP: isize = 0x8000_0000;
    // 一次性去掉所有非客户区样式，避免残留 8px 内缩和 1px 系统边框。
    const WS_NONCLIENT: isize = 0x00CF_0000;
    const WS_EX_WINDOWEDGE: isize = 0x0000_0100;
    const WS_EX_CLIENTEDGE: isize = 0x0000_0200;
    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_NOMOVE: u32 = 0x0002;
    const SWP_NOZORDER: u32 = 0x0004;
    const SWP_FRAMECHANGED: u32 = 0x0020;

    let hwnd = match win.hwnd() {
        Ok(h) => h.0 as Hwnd,
        Err(_) => return,
    };
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        let exstyle = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let new_style = (style & !WS_NONCLIENT) | WS_POPUP;
        let new_exstyle = exstyle & !(WS_EX_WINDOWEDGE | WS_EX_CLIENTEDGE);
        SetWindowLongPtrW(hwnd, GWL_STYLE, new_style);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_exstyle);
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_FRAMECHANGED,
        );
    }
}

#[cfg(not(windows))]
fn strip_native_border(_win: &WebviewWindow) {}

fn window_bounds_file(data_path: &PathBuf) -> PathBuf {
    data_path.with_file_name("tdlvv-lite-bounds.json")
}

fn load_window_bounds(data_path: &PathBuf) -> Option<(i32, i32, u32, u32)> {
    let text = fs::read_to_string(window_bounds_file(data_path)).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    Some((
        v.get("x")?.as_i64()? as i32,
        v.get("y")?.as_i64()? as i32,
        v.get("w")?.as_u64()? as u32,
        v.get("h")?.as_u64()? as u32,
    ))
}

fn write_window_bounds(data_path: &PathBuf, x: i32, y: i32, w: u32, h: u32) {
    let v = json!({ "x": x, "y": y, "w": w, "h": h });
    if let Ok(text) = serde_json::to_string(&v) {
        let _ = fs::write(window_bounds_file(data_path), text);
    }
}

// 由渲染层在 resize 事件里把新尺寸传进来写盘。绝不在窗口事件回调里
// 调用 outer_position()/outer_size()：那些方法会切回主线程等待，死锁。
#[tauri::command]
fn save_bounds(window: WebviewWindow, payload: Value, state: State<'_, AppState>) {
    // 迷你态的尺寸是临时的，不要覆盖展开态记忆。
    if MINI_BOUNDS
        .lock()
        .map(|g| g.active)
        .unwrap_or(false)
    {
        return;
    }
    // macOS 透明无边框窗口里 window.screenX/screenY 不可靠（实测返回 0 和屏幕底部），
    // 不能拿它当绝对坐标。直接向窗口对象查询真实位置与尺寸。
    let num = |k: &str| payload.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0);
    let (x, y, w, h) = match (window.outer_position(), window.inner_size()) {
        (Ok(p), Ok(s)) => (p.x, p.y, s.width, s.height),
        _ => (
            num("x") as i32,
            num("y") as i32,
            num("w").max(340.0) as u32,
            num("h").max(460.0) as u32,
        ),
    };
    write_window_bounds(&state.data_path, x, y, w.max(340), h.max(460));
}

fn tasks_mut(board: &mut Value) -> &mut Vec<Value> {
    board["tasks"].as_array_mut().unwrap()
}

#[tauri::command]
fn get_state(state: State<'_, AppState>) -> Value {
    build_view(&state)
}

#[tauri::command]
fn team_action(app: AppHandle, state: State<'_, AppState>, payload: Value) -> Value {
    let typ = payload.get("type").and_then(|v| v.as_str()).unwrap_or("");
    let result = apply_action(&app, &state, typ, &payload);
    match result {
        Ok((created_id, files_saved)) => {
            let _ = save_board(&state);
            push_state(&app, &state);
            json!({ "ok": true, "changed": true, "createdId": created_id, "filesSaved": files_saved })
        }
        Err(e) => json!({ "ok": false, "error": e }),
    }
}

fn apply_action(app: &AppHandle, state: &AppState, typ: &str, p: &Value) -> Result<(String, usize), String> {
    let mut board = state.board.lock().map_err(|e| e.to_string())?;
    let tasks = tasks_mut(&mut board);

    match typ {
        "addTask" => {
            let text = p.get("text").and_then(|v| v.as_str()).unwrap_or("").trim();
            if text.is_empty() { return Ok((String::new(), 0)); }
            let id = rid();
            // 只在该任务确实带附件时才按任务名建文件夹；无附件任务不再创建空文件夹。
            // 先收集有效附件（空文件/超大文件直接跳过），据此判断是否需要建文件夹。
            let mut valid_files: Vec<(String, Vec<u8>)> = Vec::new();
            if let Some(arr) = p.get("files").and_then(|v| v.as_array()) {
                for f in arr {
                    let name = f.get("name").and_then(|v| v.as_str()).unwrap_or("任务文件").to_string();
                    let bytes: Vec<u8> = f.get("data").and_then(|v| v.as_array())
                        .map(|a| a.iter().filter_map(|v| v.as_u64().map(|x| x as u8)).collect())
                        .unwrap_or_default();
                    if bytes.is_empty() || bytes.len() > 200 * 1024 * 1024 { continue; }
                    valid_files.push((name, bytes));
                }
            }
            let mut saved = 0usize;
            let mut metas = Vec::new();
            let mut folder = String::new();
            let mut folder_path_display = String::new();
            if !valid_files.is_empty() {
                let root = install_root(state);
                let base: String = safe_file_name(text).chars().take(80).collect();
                let base = if base.is_empty() { "任务".to_string() } else { base };
                folder = unique_name(&root, &base);
                let folder_path = root.join(&folder);
                if fs::create_dir_all(&folder_path).is_ok() {
                    folder_path_display = folder_path.to_string_lossy().to_string();
                    for (name, bytes) in &valid_files {
                        let stored_name = unique_name(&folder_path, name);
                        if fs::write(folder_path.join(&stored_name), bytes).is_err() { continue; }
                        metas.push(file_meta(state, &folder, name, &stored_name, bytes.len(), 1));
                        saved += 1;
                    }
                } else {
                    // 建文件夹失败则退回无附件状态，避免留下指向不存在目录的元数据
                    folder.clear();
                }
            }
            let due_at = p.get("dueAt").and_then(|v| v.as_i64()).unwrap_or(0);
            let remind_hours = p.get("remindHours").and_then(|v| v.as_i64()).unwrap_or(0).clamp(0, 48);
            let mut t = Map::new();
            t.insert("id".into(), json!(id));
            t.insert("text".into(), json!(text));
            t.insert("done".into(), json!(false));
            t.insert("doneAt".into(), json!(0));
            t.insert("closed".into(), json!(false));
            t.insert("pinned".into(), json!(false));
            t.insert("createdAt".into(), json!(now_ms()));
            t.insert("dueAt".into(), json!(due_at));
            t.insert("remindHours".into(), json!(remind_hours));
            t.insert("remindAt".into(), json!(if due_at > 0 && remind_hours > 0 {
                due_at - remind_hours * 3600_000
            } else { 0 }));
            t.insert("creatorId".into(), json!("me"));
            t.insert("folder".into(), json!(folder));
            t.insert("folderPath".into(), json!(folder_path_display));
            t.insert("files".into(), json!(metas));
            t.insert("file".into(), metas.first().cloned().unwrap_or(Value::Null));
            t.insert("personalDoneBy".into(), json!({}));
            t.insert("assigneeIds".into(), json!([]));
            t.insert("fields".into(), json!({}));
            t.insert("linkType".into(), json!(p.get("linkType").and_then(|v| v.as_str()).unwrap_or("")));
            t.insert("linkTarget".into(), json!(p.get("linkTarget").and_then(|v| v.as_str()).unwrap_or("")));
            tasks.insert(0, Value::Object(t));
            board["rev"] = json!(board["rev"].as_i64().unwrap_or(1) + 1);
            drop(board);
            let _ = app;
            Ok((id, saved))
        }
        "toggleTask" => {
            let id = p.get("id").and_then(|v| v.as_str()).unwrap_or("");
            if let Some(t) = tasks.iter_mut().find(|t| t["id"].as_str() == Some(id)) {
                let done = !t["done"].as_bool().unwrap_or(false);
                t["done"] = json!(done);
                t["doneAt"] = json!(if done { now_ms() } else { 0 });
                let due_at = t.get("dueAt").and_then(|v| v.as_i64()).unwrap_or(0);
                let hours = t.get("remindHours").and_then(|v| v.as_i64()).unwrap_or(0).clamp(0, 48);
                t["remindAt"] = json!(if done || due_at <= 0 || hours <= 0 { 0 } else { due_at - hours * 3600_000 });
                board["rev"] = json!(board["rev"].as_i64().unwrap_or(1) + 1);
            }
            Ok((String::new(), 0))
        }
        "editTask" => {
            let id = p.get("id").and_then(|v| v.as_str()).unwrap_or("");
            if let Some(t) = tasks.iter_mut().find(|t| t["id"].as_str() == Some(id)) {
                if let Some(text) = p.get("text").and_then(|v| v.as_str()) {
                    if !text.trim().is_empty() { t["text"] = json!(text.trim()); }
                }
                if let Some(due) = p.get("dueAt") {
                    t["dueAt"] = due.clone();
                }
                if let Some(h) = p.get("remindHours") {
                    t["remindHours"] = json!(h.as_i64().unwrap_or(0).clamp(0, 48));
                }
                let due_at = t.get("dueAt").and_then(|v| v.as_i64()).unwrap_or(0);
                let hours = t.get("remindHours").and_then(|v| v.as_i64()).unwrap_or(0).clamp(0, 48);
                t["remindAt"] = json!(if due_at > 0 && hours > 0 { due_at - hours * 3600_000 } else { 0 });
                if let Some(link) = p.get("linkTarget") {
                    t["linkTarget"] = link.clone();
                }
                if let Some(link_type) = p.get("linkType") {
                    t["linkType"] = link_type.clone();
                }
                board["rev"] = json!(board["rev"].as_i64().unwrap_or(1) + 1);
            }
            Ok((String::new(), 0))
        }
        "deleteTask" => {
            let id = p.get("id").and_then(|v| v.as_str()).unwrap_or("");
            // 手动删除任务时，一并删掉安装目录下该任务的同名文件夹和里面的原始文件。
            let root = install_root(state);
            let mut dirs: Vec<PathBuf> = Vec::new();
            if let Some(t) = tasks.iter().find(|t| t["id"].as_str() == Some(id)) {
                if let Some(folder) = t["folder"].as_str().filter(|s| !s.is_empty()) {
                    let candidate = root.join(safe_file_name(folder));
                    if candidate.starts_with(&root) { dirs.push(candidate); }
                }
                // 兼容旧版把附件放在 task-files/<taskId> 的任务
                if !id.is_empty() {
                    let legacy = task_files_dir(state).join(safe_file_name(id));
                    if legacy.exists() { dirs.push(legacy); }
                }
            }
            let before = tasks.len();
            tasks.retain(|t| t["id"].as_str() != Some(id));
            if tasks.len() != before {
                board["rev"] = json!(board["rev"].as_i64().unwrap_or(1) + 1);
            }
            for dir in dirs {
                // 文件夹清理失败不能影响任务本身的删除
                let _ = fs::remove_dir_all(dir);
            }
            Ok((String::new(), 0))
        }
        "pinTask" => {
            let id = p.get("id").and_then(|v| v.as_str()).unwrap_or("");
            if let Some(t) = tasks.iter_mut().find(|t| t["id"].as_str() == Some(id)) {
                let on = p.get("on").and_then(|v| v.as_bool()).unwrap_or(!t["pinned"].as_bool().unwrap_or(false));
                t["pinned"] = json!(on);
                t["pinnedAt"] = json!(if on { now_ms() } else { 0 });
                board["rev"] = json!(board["rev"].as_i64().unwrap_or(1) + 1);
            }
            Ok((String::new(), 0))
        }
        _ => Ok((String::new(), 0)),
    }
}

fn font_scale(size: &str) -> f64 {
    match size { "s" => 0.9, "l" => 1.15, _ => 1.0 }
}

#[tauri::command]
fn set_theme(app: AppHandle, state: State<'_, AppState>, theme: String) {
    if let Ok(mut p) = state.prefs.lock() { p["theme"] = json!(theme); }
    let _ = save_prefs(&state);
    push_state(&app, &state);
}

#[tauri::command]
fn set_font(app: AppHandle, state: State<'_, AppState>, size: String) {
    let scale = font_scale(&size);
    if let Ok(mut p) = state.prefs.lock() {
        p["fontSize"] = json!(size);
        p["fontScale"] = json!(scale);
    }
    // 与 Electron 版 setZoomFactor 等价：真正缩放 WebView 内容，字号选择才生效。
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.set_zoom(scale);
    }
    let _ = save_prefs(&state);
    push_state(&app, &state);
}

#[tauri::command]
fn set_lang(app: AppHandle, state: State<'_, AppState>, lang: String) {
    if let Ok(mut p) = state.prefs.lock() { p["lang"] = json!(lang); }
    let _ = save_prefs(&state);
    push_state(&app, &state);
}

#[tauri::command]
fn set_notify(app: AppHandle, state: State<'_, AppState>, on: bool) {
    if let Ok(mut p) = state.prefs.lock() { p["notifyDue"] = json!(on); }
    let _ = save_prefs(&state);
    push_state(&app, &state);
}

// 到点提醒：用系统原生通知，不引入插件依赖，安装包体积不变。
#[tauri::command]
fn notify_due(title: String, body: String) -> Value {
    let xml_escape = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            .replace('\'', "&apos;")
    };
    let t = xml_escape(&title);
    let b = xml_escape(&body);

    #[cfg(target_os = "windows")]
    {
        // 把 TDLVV 图标解到临时目录，通知用 appLogoOverride 覆盖系统的 PowerShell 图标
        let icon_path = std::env::temp_dir().join("tdlvv-lite-toast-icon.png");
        let _ = fs::write(&icon_path, include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/icons/toast-icon.png")));
        let icon_url = format!(
            "file:///{}",
            icon_path.to_string_lossy().replace('\\', "/").replace(' ', "%20")
        );
        // PowerShell 里单引号字符串用两个单引号表示一个单引号
        let script = format!(
            "$ErrorActionPreference='Stop';[Windows.UI.Notifications.ToastNotificationManager,Windows.UI.Notifications,ContentType=WindowsRuntime]|Out-Null;[Windows.UI.Notifications.ToastNotification,Windows.UI.Notifications,ContentType=WindowsRuntime]|Out-Null;[Windows.Data.Xml.Dom.XmlDocument,Windows.Data.Xml.Dom,ContentType=WindowsRuntime]|Out-Null;$x=New-Object Windows.Data.Xml.Dom.XmlDocument;$x.LoadXml('<toast><visual><binding template=\"ToastGeneric\"><image placement=\"appLogoOverride\" hint-crop=\"circle\" src=\"{i}\"/><text>{t}</text><text>{b}</text></binding></visual></toast>');$n=New-Object Windows.UI.Notifications.ToastNotification($x);[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('Microsoft.Windows.Shell.RunDialog').Show($n)",
            i = icon_url.replace('\'', "''"),
            t = t.replace('\'', "''"),
            b = b.replace('\'', "''")
        );
        match std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &script])
            .spawn()
        {
            Ok(_) => json!({ "ok": true }),
            Err(e) => json!({ "ok": false, "error": e.to_string() }),
        }
    }

    #[cfg(target_os = "macos")]
    {
        let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
        let script = format!("display notification \"{}\" with title \"{}\"", esc(&body), esc(&title));
        match std::process::Command::new("osascript").arg("-e").arg(script).spawn() {
            Ok(_) => json!({ "ok": true }),
            Err(e) => json!({ "ok": false, "error": e.to_string() }),
        }
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        match std::process::Command::new("notify-send").arg(&title).arg(&body).spawn() {
            Ok(_) => json!({ "ok": true }),
            Err(e) => json!({ "ok": false, "error": e.to_string() }),
        }
    }
}

/* ---------------- 更新检查（复用系统 curl，零新增依赖） ---------------- */
const UPDATE_API: &str = "https://api.github.com/repos/Vergilius-111/TDLVV_Lite/releases/latest";

fn version_parts(v: &str) -> Vec<i64> {
    v.trim_start_matches(|c| c == 'v' || c == 'V')
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<i64>().ok())
        .collect()
}
fn version_newer(latest: &str, current: &str) -> bool {
    let a = version_parts(latest);
    let b = version_parts(current);
    let n = a.len().max(b.len());
    for i in 0..n {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if x != y { return x > y; }
    }
    false
}
fn release_notes(body: &str, latest: &str) -> Vec<String> {
    let ver = latest.trim_start_matches(|c| c == 'v' || c == 'V');
    let normalized = body.replace('\r', "");
    let lines: Vec<&str> = normalized.split('\n').collect();
    let mut start = 0;
    for (i, line) in lines.iter().enumerate() {
        let s = line.trim_start();
        if s.starts_with("###") && s.contains(ver) { start = i + 1; break; }
    }
    let mut out = Vec::new();
    for line in lines.iter().skip(start) {
        let s = line.trim();
        if s.starts_with("###") { break; }
        if s.is_empty() || s.starts_with('|') || s.starts_with("本次安装包") { continue; }
        if let Some(rest) = s.strip_prefix("- ").or_else(|| s.strip_prefix("* ")) {
            out.push(rest.trim().to_string());
        } else if out.is_empty() && !s.starts_with("**") {
            out.push(s.to_string());
        }
        if out.len() >= 6 { break; }
    }
    out
}
fn pick_release_asset(release: &Value) -> Value {
    let assets: Vec<&Value> = release.get("assets")
        .and_then(|v| v.as_array())
        .map(|a| a.iter().collect())
        .unwrap_or_default();
    let mut picked: Option<&Value> = None;
    // 只认极简版安装包：不能因为仓库里有团队版 setup.exe 就误下载成团队版
    let is_mac = cfg!(target_os = "macos");
    for pass in 0..3 {
        for a in &assets {
            let name = a.get("name").and_then(|v| v.as_str()).unwrap_or("").to_lowercase();
            let ok = if is_mac {
                match pass {
                    0 | 1 => name.contains("tauri") && name.contains("lite") && (name.ends_with(".zip") || name.ends_with(".dmg")),
                    _ => name.contains("lite") && (name.ends_with(".zip") || name.ends_with(".dmg")),
                }
            } else {
                // Windows 绝不选 mac 的 zip：某版只发 mac 包时宁可提示"暂无发布包"，也不能下载错平台
                match pass {
                    0 | 1 => name.contains("tauri") && name.contains("lite") && name.ends_with(".exe"),
                    _ => name.contains("lite") && name.ends_with(".exe"),
                }
            };
            if ok { picked = Some(*a); break; }
        }
        if picked.is_some() { break; }
    }
    match picked {
        Some(a) => json!({
            "name": a.get("name").and_then(|v| v.as_str()).unwrap_or("更新包"),
            "size": a.get("size").and_then(|v| v.as_i64()).unwrap_or(0),
            "url": a.get("browser_download_url").and_then(|v| v.as_str()).unwrap_or("")
        }),
        None => Value::Null,
    }
}
fn curl_cmd() -> &'static str {
    if cfg!(target_os = "windows") { "curl.exe" } else { "curl" }
}

#[tauri::command]
fn update_check() -> Value {
    let current = env!("CARGO_PKG_VERSION").to_string();
    let out = match std::process::Command::new(curl_cmd())
        .args([
            "-sS", "-L", "--max-time", "12",
            "-H", "User-Agent: TDLVV-Updater",
            "-H", "Accept: application/vnd.github+json",
            UPDATE_API,
        ])
        .output()
    {
        Ok(v) => v,
        Err(e) => return json!({ "ok": false, "error": e.to_string(), "current": current }),
    };
    if !out.status.success() {
        return json!({ "ok": false, "error": format!("下载版本信息失败（curl {}）", out.status), "current": current });
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let release: Value = match serde_json::from_str(text.as_ref()) {
        Ok(v) => v,
        Err(e) => return json!({ "ok": false, "error": e.to_string(), "current": current }),
    };
    let latest = release.get("tag_name").and_then(|v| v.as_str())
        .or_else(|| release.get("name").and_then(|v| v.as_str()))
        .unwrap_or("").trim().to_string();
    if latest.is_empty() {
        return json!({ "ok": false, "error": "仓库没有发布版本", "current": current });
    }
    let notes = release_notes(release.get("body").and_then(|v| v.as_str()).unwrap_or(""), &latest);
    json!({
        "ok": true,
        "current": current,
        "latest": latest,
        "available": version_newer(&latest, &current),
        "url": release.get("html_url").and_then(|v| v.as_str()).unwrap_or(""),
        "notes": notes,
        "asset": pick_release_asset(&release)
    })
}

#[tauri::command]
fn update_download(url: String, name: String, total: u64) -> Value {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return json!({ "ok": false, "error": "下载地址无效" });
    }
    let clean: String = name.chars().map(|c| match c {
        '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
        _ => c,
    }).collect();
    // 按当前平台校验安装包类型，绝不把 mac 的 zip 改名成 .exe 下载
    let lower = clean.to_lowercase();
    let platform_ok = if cfg!(target_os = "windows") {
        lower.ends_with(".exe")
    } else {
        lower.ends_with(".zip") || lower.ends_with(".dmg")
    };
    if !platform_ok {
        return json!({ "ok": false, "error": format!("安装包与当前系统不匹配：{}", clean) });
    }
    let name = clean;
    let dir = std::env::var("USERPROFILE")
        .map(|p| PathBuf::from(p).join("Downloads"))
        .unwrap_or_else(|_| std::env::temp_dir());
    let _ = fs::create_dir_all(&dir);
    let dest = dir.join(&name);
    let dest_str = dest.to_string_lossy().to_string();
    if let Ok(mut st) = UPDATE_STATE.lock() {
        *st = Some(UpdateState {
            active: true, done: false, path: dest_str.clone(),
            asset_name: name.clone(),
            received: 0, total, error: String::new(),
        });
    }
    let url_thread = url.clone();
    let dest_thread = dest_str.clone();
    thread::spawn(move || {
        let mut child = match std::process::Command::new(curl_cmd())
            .args(["-L", "--fail", "--silent", "--show-error", "--output", dest_thread.as_str(), url_thread.as_str()])
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                if let Ok(mut st) = UPDATE_STATE.lock() {
                    if let Some(s) = st.as_mut() { s.active = false; s.error = e.to_string(); }
                }
                return;
            }
        };
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    let actual = fs::metadata(&dest_thread).map(|m| m.len()).unwrap_or(0);
                    if let Ok(mut st) = UPDATE_STATE.lock() {
                        if let Some(s) = st.as_mut() {
                            s.active = false;
                            s.received = actual;
                            if status.success() && actual > 0 {
                                s.done = true;
                            } else {
                                s.error = format!("curl 状态 {}", status);
                            }
                        }
                    }
                    break;
                }
                Ok(None) => {
                    let received = fs::metadata(&dest_thread).map(|m| m.len()).unwrap_or(0);
                    if let Ok(mut st) = UPDATE_STATE.lock() {
                        if let Some(s) = st.as_mut() { s.received = received; }
                    }
                    thread::sleep(Duration::from_millis(500));
                }
                Err(e) => {
                    if let Ok(mut st) = UPDATE_STATE.lock() {
                        if let Some(s) = st.as_mut() { s.active = false; s.error = e.to_string(); }
                    }
                    break;
                }
            }
        }
    });
    json!({ "ok": true, "path": dest_str })
}

#[tauri::command]
fn update_status() -> Value {
    match UPDATE_STATE.lock() {
        Ok(st) => match st.as_ref() {
            Some(s) => json!({
                "active": s.active, "done": s.done, "path": s.path,
                "asset_name": s.asset_name,
                "received": s.received, "total": s.total, "error": s.error
            }),
            None => json!({ "active": false, "done": false, "path": "", "received": 0, "total": 0, "error": "" }),
        },
        Err(e) => json!({ "active": false, "done": false, "error": e.to_string() }),
    }
}

// 开机自启：Windows 写 HKCU\...\Run 注册表项，macOS 写 ~/Library/LaunchAgents plist。
// 零依赖，沿用项目里 Win32 FFI 的写法；返回值带 ok/error 供前端提示。
#[cfg(windows)]
fn apply_autostart(on: bool) -> Result<(), String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    // HKEY_CURRENT_USER，指针宽度用 isize 承载；0x80000001 在 64 位需符号扩展。
    const HKEY_CURRENT_USER: isize = 0x80000001u32 as i32 as isize;
    const KEY_SET_VALUE: u32 = 0x0002;
    const REG_SZ: u32 = 1;
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegOpenKeyExW(h_key: isize, sub_key: *const u16, options: u32, access: u32, result: *mut isize) -> i32;
        fn RegSetValueExW(h_key: isize, name: *const u16, reserved: u32, typ: u32, data: *const u8, len: u32) -> i32;
        fn RegDeleteValueW(h_key: isize, name: *const u16) -> i32;
        fn RegCloseKey(h_key: isize) -> i32;
    }
    let sub: Vec<u16> = OsStr::new("Software\\Microsoft\\Windows\\CurrentVersion\\Run")
        .encode_wide().chain(Some(0)).collect();
    let entry: Vec<u16> = OsStr::new("TDLVV Lite").encode_wide().chain(Some(0)).collect();
    unsafe {
        let mut hkey: isize = 0;
        let rc = RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_SET_VALUE, &mut hkey);
        if rc != 0 { return Err(format!("打开启动项失败（{}）", rc)); }
        let result = if on {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let cmd = format!("\"{}\"", exe.to_string_lossy());
            let wide: Vec<u16> = OsStr::new(&cmd).encode_wide().chain(Some(0)).collect();
            let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
            RegSetValueExW(hkey, entry.as_ptr(), 0, REG_SZ, bytes.as_ptr(), bytes.len() as u32)
        } else {
            let rc = RegDeleteValueW(hkey, entry.as_ptr());
            if rc == 2 { 0 } else { rc } // ERROR_FILE_NOT_FOUND 视为成功
        };
        RegCloseKey(hkey);
        if result == 0 { Ok(()) } else { Err(format!("写入启动项失败（{}）", result)) }
    }
}

#[cfg(target_os = "macos")]
fn apply_autostart(on: bool) -> Result<(), String> {
    let home = std::env::var("HOME").map_err(|e| e.to_string())?;
    let plist = PathBuf::from(home).join("Library/LaunchAgents/com.tdlvv.lite.plist");
    if on {
        if let Some(parent) = plist.parent() { fs::create_dir_all(parent).map_err(|e| e.to_string())?; }
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let xml = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
<plist version=\"1.0\"><dict>\n\
<key>Label</key><string>com.tdlvv.lite</string>\n\
<key>ProgramArguments</key><array><string>{}</string></array>\n\
<key>RunAtLoad</key><true/>\n\
</dict></plist>\n", exe.to_string_lossy());
        fs::write(&plist, xml).map_err(|e| e.to_string())
    } else if plist.exists() {
        fs::remove_file(&plist).map_err(|e| e.to_string())
    } else {
        Ok(())
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn apply_autostart(_on: bool) -> Result<(), String> { Ok(()) }

#[tauri::command]
fn set_autostart(app: AppHandle, state: State<'_, AppState>, on: bool) -> Value {
    // 先写系统启动项，成功才更新偏好，避免勾选了却没真正生效。
    match apply_autostart(on) {
        Ok(()) => {
            if let Ok(mut p) = state.prefs.lock() { p["autoStart"] = json!(on); }
            let _ = save_prefs(&state);
            push_state(&app, &state);
            json!({ "ok": true })
        }
        Err(e) => json!({ "ok": false, "error": e }),
    }
}

// Windows 上数据文件就写在安装根目录；macOS 安装包只读，写在“.Application Support”。
fn install_root(state: &AppState) -> PathBuf {
    state.data_path.parent().unwrap_or_else(|| Path::new(".")).to_path_buf()
}

fn task_files_dir(state: &AppState) -> PathBuf {
    install_root(state).join("task-files")
}

fn safe_file_name(name: &str) -> String {
    let s: String = name.chars().map(|c| match c {
        '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
        _ => c,
    }).collect();
    let s = s.trim().trim_matches('.').to_string();
    if s.is_empty() { "task-file".to_string() } else { s }
}

// 目录/文件名冲突时加 -2、-3 后缀，保证原始文件名不丢。
fn unique_name(dir: &Path, base: &str) -> String {
    let clean = safe_file_name(base);
    if !dir.join(&clean).exists() { return clean; }
    let (stem, ext) = match clean.rfind('.') {
        Some(i) if i > 0 => (clean[..i].to_string(), clean[i..].to_string()),
        _ => (clean.clone(), String::new()),
    };
    for i in 2..10000 {
        let candidate = format!("{}-{}{}", stem, i, ext);
        if !dir.join(&candidate).exists() { return candidate; }
    }
    format!("{}-{}", clean, rid())
}

fn file_meta(state: &AppState, folder: &str, name: &str, stored_name: &str, size: usize, version: u64) -> Value {
    let root = install_root(state);
    let path = root.join(folder).join(stored_name);
    json!({
        "id": rid(),
        "name": name,
        "displayName": name,
        "fileName": stored_name,
        "size": size,
        "version": version,
        "folder": folder,
        "path": path.to_string_lossy().to_string(),
        "storedRel": format!("{}/{}", folder, stored_name),
        "root": root.to_string_lossy().to_string(),
        "createdAt": now_ms()
    })
}

// 用系统默认程序打开原始文件 / 文件夹，零新增依赖。
fn open_with_default(path: &PathBuf) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        type Hwnd = *mut std::ffi::c_void;
        unsafe extern "system" {
            fn ShellExecuteW(hwnd: Hwnd, operation: *const u16, file: *const u16, params: *const u16, dir: *const u16, show: i32) -> *mut std::ffi::c_void;
        }
        let op: Vec<u16> = OsStr::new("open").encode_wide().chain(Some(0)).collect();
        let target: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let r = unsafe {
            ShellExecuteW(std::ptr::null_mut(), op.as_ptr(), target.as_ptr(), std::ptr::null(), std::ptr::null(), 5)
        };
        if (r as isize) > 32 { Ok(()) } else { Err("系统无法打开这个文件".to_string()) }
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg(path).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        std::process::Command::new("xdg-open").arg(path).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
}

#[tauri::command]
fn files_info(state: State<'_, AppState>) -> Value {
    let root = install_root(&state);
    let mut count = 0usize;
    if let Ok(entries) = fs::read_dir(&root) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if e.path().is_dir() && name != "task-files" {
                if let Ok(inner) = fs::read_dir(e.path()) {
                    for f in inner.flatten() { if f.path().is_file() { count += 1; } }
                }
            }
        }
    }
    json!({ "ok": true, "root": root.to_string_lossy().to_string(), "files": count })
}

#[tauri::command]
fn attach_file(payload: Value, app: AppHandle, state: State<'_, AppState>) -> Value {
    let task_id = payload.get("taskId").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let name = payload.get("name").and_then(|v| v.as_str()).unwrap_or("任务文件").to_string();
    let bytes: Vec<u8> = match payload.get("data") {
        Some(Value::Array(a)) => a.iter().filter_map(|v| v.as_u64().map(|x| x as u8)).collect(),
        _ => Vec::new(),
    };
    if bytes.is_empty() { return json!({ "ok": false, "error": "文件是空的" }); }
    if bytes.len() > 200 * 1024 * 1024 { return json!({ "ok": false, "error": "文件不能超过 200MB" }); }

    let mut board = match state.board.lock() { Ok(b) => b, Err(e) => return json!({ "ok": false, "error": e.to_string() }) };
    let file_id = payload.get("fileId").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or("").to_string();
    let id = if file_id.is_empty() { rid() } else { file_id.clone() };
    let task = board["tasks"].as_array().and_then(|a| a.iter().find(|t| t["id"].as_str() == Some(task_id.as_str())));
    let task = match task { Some(t) => t.clone(), None => return json!({ "ok": false, "error": "任务不存在" }) };
    let root = install_root(&state);
    let mut folder = task["folder"].as_str().unwrap_or("").to_string();
    if folder.is_empty() {
        let text = task["text"].as_str().unwrap_or("任务");
        let base: String = safe_file_name(text).chars().take(80).collect();
        folder = unique_name(&root, &base);
    }
    let folder_path = root.join(&folder);
    if let Err(e) = fs::create_dir_all(&folder_path) { return json!({ "ok": false, "error": e.to_string() }); }
    let existing = task["files"].as_array().and_then(|a| a.iter().find(|f| f["id"].as_str() == Some(id.as_str()))).cloned();
    let stored_name = existing.as_ref().and_then(|f| f["fileName"].as_str()).map(|s| s.to_string())
        .unwrap_or_else(|| unique_name(&folder_path, &name));
    if let Err(e) = fs::write(folder_path.join(&stored_name), &bytes) {
        return json!({ "ok": false, "error": e.to_string() });
    }
    let version = task["files"].as_array().map(|a| a.len() as u64 + 1).unwrap_or(1);
    let mut meta = file_meta(&state, &folder, &name, &stored_name, bytes.len(), version);
    meta["id"] = json!(id);
    if let Some(task) = board["tasks"].as_array_mut().and_then(|a| a.iter_mut().find(|t| t["id"].as_str() == Some(task_id.as_str()))) {
        task["folder"] = json!(folder);
        task["folderPath"] = json!(folder_path.to_string_lossy().to_string());
        if !task["files"].is_array() { task["files"] = json!([]); }
        if let Some(arr) = task["files"].as_array_mut() {
            arr.retain(|f| f["id"].as_str() != Some(id.as_str()));
            arr.push(meta.clone());
        }
        let first_file = arr_first(&task["files"]);
        task["file"] = first_file;
        board["rev"] = json!(board["rev"].as_i64().unwrap_or(1) + 1);
    }
    drop(board);
    let _ = save_board(&state);
    push_state(&app, &state);
    json!({ "ok": true, "file": meta })
}

fn arr_first(v: &Value) -> Value {
    v.as_array().and_then(|a| a.first().cloned()).unwrap_or(Value::Null)
}

// 兼容旧版元数据：优先绝对路径，其次新/旧两种相对路径，最后按任务文件夹名搜索。
fn resolve_task_file(state: &AppState, task: &Value, meta: &Value) -> Option<PathBuf> {
    let root = install_root(state);
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(p) = meta["path"].as_str() { candidates.push(PathBuf::from(p)); }
    if let Some(rel) = meta["storedRel"].as_str() {
        candidates.push(root.join(rel));
        candidates.push(task_files_dir(state).join(rel));
        let tail = Path::new(rel).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let folder = task["folder"].as_str().unwrap_or("");
        if !folder.is_empty() {
            candidates.push(root.join(folder).join(&tail));
            candidates.push(root.join(folder).join(meta["name"].as_str().unwrap_or("")));
        }
        candidates.push(task_files_dir(state).join(task["id"].as_str().unwrap_or("")).join(&tail));
    }
    if let Some(folder) = task["folder"].as_str() {
        candidates.push(root.join(folder).join(meta["fileName"].as_str().unwrap_or("")));
    }
    for p in candidates { if p.is_file() { return Some(p); } }
    let file_name = meta["fileName"].as_str().or_else(|| meta["name"].as_str()).unwrap_or("");
    if !file_name.is_empty() {
        if let Ok(entries) = fs::read_dir(&root) {
            for e in entries.flatten() {
                let p = e.path().join(file_name);
                if p.is_file() { return Some(p); }
            }
        }
    }
    None
}

#[tauri::command]
fn open_task_file(payload: Value, state: State<'_, AppState>) -> Value {
    let task_id = payload.get("taskId").and_then(|v| v.as_str()).unwrap_or("");
    let file_id = payload.get("fileId").and_then(|v| v.as_str()).unwrap_or("");
    let board = match state.board.lock() { Ok(b) => b, Err(e) => return json!({ "ok": false, "error": e.to_string() }) };
    let task = board["tasks"].as_array().and_then(|a| a.iter().find(|t| t["id"].as_str() == Some(task_id))).cloned();
    let task = match task { Some(t) => t, None => return json!({ "ok": false, "error": "任务不存在" }) };
    let all: Vec<Value> = if let Some(a) = task["files"].as_array() { a.clone() }
        else { task["file"].as_object().map(|_| vec![task["file"].clone()]).unwrap_or_default() };
    let meta = if file_id.is_empty() { all.first().cloned() }
        else { all.into_iter().find(|f| f["id"].as_str() == Some(file_id)) };
    drop(board);
    let meta = match meta { Some(m) => m, None => return json!({ "ok": false, "error": "这条任务还没有文件" }) };
    let path = match resolve_task_file(&state, &task, &meta) {
        Some(p) => p,
        None => return json!({ "ok": false, "error": "文件不存在，可能被移走了" }),
    };
    match open_with_default(&path) {
        Ok(()) => json!({ "ok": true, "path": path.to_string_lossy().to_string() }),
        Err(e) => json!({ "ok": false, "error": e }),
    }
}

#[tauri::command]
fn open_task_folder(payload: Value, state: State<'_, AppState>) -> Value {
    let task_id = payload.get("taskId").and_then(|v| v.as_str()).unwrap_or("");
    let board = match state.board.lock() { Ok(b) => b, Err(e) => return json!({ "ok": false, "error": e.to_string() }) };
    let task = board["tasks"].as_array().and_then(|a| a.iter().find(|t| t["id"].as_str() == Some(task_id))).cloned();
    drop(board);
    let task = match task { Some(t) => t, None => return json!({ "ok": false, "error": "任务不存在" }) };
    let root = install_root(&state);
    let folder = task["folder"].as_str().unwrap_or("");
    // 无附件任务没有任务文件夹，不再凭空创建空文件夹。
    if folder.is_empty() {
        return json!({ "ok": false, "error": "这条任务没有附件，没有对应的文件夹" });
    }
    let path = root.join(folder);
    if !path.exists() {
        return json!({ "ok": false, "error": "任务文件夹不存在" });
    }
    match open_with_default(&path) {
        Ok(()) => json!({ "ok": true, "path": path.to_string_lossy().to_string() }),
        Err(e) => json!({ "ok": false, "error": e }),
    }
}

// macOS 的透明 WKWebView 从极小尺寸恢复后偶尔不再重绘，界面看起来是空的。
// 用 1px 尺寸抖动触发 WebView 重新布局，不需要引入任何原生依赖。
#[cfg(target_os = "macos")]
fn nudge_webview(win: &WebviewWindow, w: u32, h: u32) {
    let _ = win.set_size(tauri::PhysicalSize::new(w, h.saturating_sub(1)));
    let _ = win.set_size(tauri::PhysicalSize::new(w, h));
}
#[cfg(not(target_os = "macos"))]
fn nudge_webview(_win: &WebviewWindow, _w: u32, _h: u32) {}

// 统一唤起入口：还原迷你态尺寸、显示、聚焦，并通知前端切回展开面板。
fn show_main(app: &AppHandle) {
    WINDOW_SHOWN.store(true, Ordering::Relaxed);
    if let Some(win) = app.get_webview_window("main") {
        let mini_base = MINI_BOUNDS.lock().ok().and_then(|g| if g.active { g.base } else { None });
        let mut restored: Option<(u32, u32)> = None;
        if let Some((x, y, w, h)) = mini_base {
            if let Ok(mut g) = MINI_BOUNDS.lock() { g.active = false; g.base = None; }
            let _ = win.set_size(tauri::PhysicalSize::new(w, h));
            let _ = win.set_position(tauri::PhysicalPosition::new(x, y));
            restored = Some((w, h));
        }
        let _ = win.show();
        let _ = win.set_focus();
        #[cfg(target_os = "macos")]
        let _ = app.show();
        if let Some((w, h)) = restored {
            nudge_webview(&win, w, h);
        }
        let _ = app.emit("tdlvv-show", ());
    }
}

#[tauri::command]
fn win_close(app: AppHandle, window: WebviewWindow) {
    WINDOW_SHOWN.store(false, Ordering::Relaxed);
    let _ = window.hide();
}

#[tauri::command]
fn win_drag(window: WebviewWindow) {
    let _ = window.start_dragging();
}

#[tauri::command]
fn win_pin(app: AppHandle, window: WebviewWindow, state: State<'_, AppState>, on: bool) {
    let _ = window.set_always_on_top(on);
    if let Ok(mut p) = state.prefs.lock() { p["pin"] = json!(on); }
    let _ = save_prefs(&state);
    push_state(&app, &state);
}

#[tauri::command]
fn win_mini(window: WebviewWindow, payload: Value) {
    let on = payload.get("on").and_then(|v| v.as_bool()).unwrap_or(false);
    let h = payload
        .get("height")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0)
        .round()
        .max(36.0)
        .min(720.0) as u32;
    // app.js 传来的 topOffset 含 1px 补偿，和 Electron 端一致先减掉。
    let top_offset = payload
        .get("topOffset")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let mut guard = match MINI_BOUNDS.lock() {
        Ok(g) => g,
        Err(_) => return,
    };
    if on {
        if !guard.active {
            // 必须读窗口的真实坐标：前端 window.screenX/screenY 在 macOS 透明窗口上
            // 会返回 0 / 屏幕底部，用它 base 会把窗口挪出屏幕，看起来就是“界面没了”。
            let num = |k: &str| payload.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0);
            let (x, y, w, bh) = match (window.outer_position(), window.inner_size()) {
                (Ok(p), Ok(s)) => (p.x, p.y, s.width, s.height),
                _ => (
                    num("x") as i32,
                    num("y") as i32,
                    num("w").max(340.0) as u32,
                    num("h").max(460.0) as u32,
                ),
            };
            guard.base = Some((x, y, w, bh));
            guard.active = true;
        }
        if let Some((x, y, w, _)) = guard.base {
            let offset = ((top_offset - 1.0).max(0.0)).round() as i32;
            let _ = window.set_size(tauri::PhysicalSize::new(w, h));
            let _ = window.set_position(tauri::PhysicalPosition::new(x, y + offset));
        }
    } else if guard.active {
        guard.active = false;
        if let Some((x, y, w, h0)) = guard.base.take() {
            let _ = window.set_size(tauri::PhysicalSize::new(w, h0));
            let _ = window.set_position(tauri::PhysicalPosition::new(x, y));
        }
    }
}

#[tauri::command]
fn win_show(app: AppHandle) {
    show_main(&app);
}

#[tauri::command]
fn win_quit(app: AppHandle) {
    app.exit(0);
}

#[tauri::command]
fn open_url(url: String) -> Value {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return json!({ "ok": false, "error": "只支持 http/https 链接" });
    }
    #[cfg(windows)]
    let launched = std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", &url])
        .spawn();
    #[cfg(target_os = "macos")]
    let launched = std::process::Command::new("open").arg(&url).spawn();
    #[cfg(not(any(windows, target_os = "macos")))]
    let launched = std::process::Command::new("xdg-open").arg(&url).spawn();
    match launched {
        Ok(_) => json!({ "ok": true }),
        Err(e) => json!({ "ok": false, "error": e.to_string() }),
    }
}

#[tauri::command]
fn open_path(path: String) -> Value {
    #[cfg(windows)]
    let launched = std::process::Command::new("explorer.exe").arg(&path).spawn();
    #[cfg(target_os = "macos")]
    let launched = std::process::Command::new("open").arg(&path).spawn();
    #[cfg(not(any(windows, target_os = "macos")))]
    let launched = std::process::Command::new("xdg-open").arg(&path).spawn();
    match launched {
        Ok(_) => json!({ "ok": true }),
        Err(e) => json!({ "ok": false, "error": e.to_string() }),
    }
}

#[tauri::command]
fn dummy() -> Value { json!({ "ok": true }) }

// 读系统剪贴板文本，作为「拖文本到窗口」的兜底：
// 微信/QQ 拖文本消息时给 WebView 的 dataTransfer 常是私有格式，getData('text/plain') 读不到，
// 但这类拖放几乎总会把同一段文本写进系统剪贴板。用 Win32 API 直接读，零依赖。
#[tauri::command]
fn read_clipboard_text() -> Value {
    #[cfg(windows)]
    {
        type HGLOBAL = *mut std::ffi::c_void;
        unsafe extern "system" {
            fn OpenClipboard(hWndNewOwner: *mut std::ffi::c_void) -> i32;
            fn CloseClipboard() -> i32;
            fn GetClipboardData(uFormat: u32) -> HGLOBAL;
            fn GlobalLock(hMem: HGLOBAL) -> *mut std::ffi::c_void;
            fn GlobalUnlock(hMem: HGLOBAL) -> i32;
        }
        const CF_UNICODETEXT: u32 = 13;
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return json!({ "ok": false, "text": "" });
            }
            let h = GetClipboardData(CF_UNICODETEXT);
            if h.is_null() {
                CloseClipboard();
                return json!({ "ok": false, "text": "" });
            }
            let p = GlobalLock(h) as *const u16;
            let mut out = String::new();
            if !p.is_null() {
                let mut len = 0usize;
                while *p.add(len) != 0 && len < 2_000_000 { len += 1; }
                let wide = std::slice::from_raw_parts(p, len);
                out = String::from_utf16_lossy(wide);
                GlobalUnlock(h);
            }
            CloseClipboard();
            json!({ "ok": true, "text": out })
        }
    }
    #[cfg(not(windows))]
    { json!({ "ok": false, "text": "" }) }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let exe_path = std::env::current_exe().unwrap_or_default();
    let exe_dir = exe_path.parent().unwrap_or(std::path::Path::new(".")).to_path_buf();
    #[cfg(target_os = "macos")]
    let data_path = std::env::var("HOME")
        .map(|h| PathBuf::from(h).join("Library/Application Support/TDLVV Lite"))
        .unwrap_or_else(|_| exe_dir.join("data"))
        .join("tdlvv-lite-state.json");
    #[cfg(not(target_os = "macos"))]
    let data_path = exe_dir.join("tdlvv-lite-state.json");
    // 全新安装，或覆盖安装后 uninstall.exe 比 state 新（说明刚装/升级过），都直接弹主面板。
    let installed_at = data_path.parent()
        .and_then(|d| fs::metadata(d.join("uninstall.exe")).ok())
        .and_then(|m| m.modified().ok());
    let state_at = fs::metadata(&data_path).ok().and_then(|m| m.modified().ok());
    let first_run = !data_path.exists()
        || matches!((installed_at, state_at), (Some(i), Some(s)) if i > s);
    // 第二次点击桌面图标：写唤起请求后退出，由已运行的实例打开主面板。
    let _instance_lock = match acquire_instance_lock() {
        Some(listener) => listener,
        None => {
            request_show(&data_path);
            std::process::exit(0);
        }
    };
    let board = load_board(&data_path);
    let prefs = load_prefs(&data_path);
    // 同步开机自启：旧版本只把开关写进偏好，没写系统启动项；升级后这里补写一次，
    // 让用户勾选的状态与系统实际行为一致（不需要手动关一次再开）。
    if prefs["autoStart"].as_bool().unwrap_or(false) {
        let _ = apply_autostart(true);
    }

    tauri::Builder::default()
        .manage(AppState { board: Mutex::new(board), prefs: Mutex::new(prefs), data_path, first_run })
        .setup(|app| {
            let handle = app.handle().clone();
            if let Some(win) = app.get_webview_window("main") {
                strip_native_border(&win);
                // WebView 缩放不会自动持久化，启动时按保存的字号档位恢复。
                let font_size = app.state::<AppState>().prefs.lock()
                    .map(|p| p["fontSize"].as_str().unwrap_or("m").to_string())
                    .unwrap_or_else(|_| "m".to_string());
                let _ = win.set_zoom(font_scale(&font_size));
                let data_path = app.state::<AppState>().data_path.clone();
                if let Some((x, y, w, h)) = load_window_bounds(&data_path) {
                    let _ = win.set_position(tauri::PhysicalPosition::new(x, y));
                    let _ = win.set_size(tauri::PhysicalSize::new(w, h));
                }
                // 宽高/位置保存由渲染层 resize 事件调用 save_bounds 完成。
                // 不要在这里监听窗口事件并反向查询窗口，会在主线程死锁。
            }
            // 新安装/首次运行：安装器点“完成”后直接看到主面板，而不是只有托盘图标。
            let is_first = app.state::<AppState>().first_run;
            if is_first {
                show_main(&handle);
            }
            // 轮询“唤起请求”：桌面图标重复点击时由老实例打开主面板。
            let poll_handle = handle.clone();
            let poll_path = show_request_path(&app.state::<AppState>().data_path);
            thread::spawn(move || loop {
                thread::sleep(Duration::from_millis(400));
                if fs::read_to_string(&poll_path).map(|s| !s.is_empty()).unwrap_or(false) {
                    let _ = fs::write(&poll_path, b"");
                    // 窗口 API 只能在主线程调用；后台线程直接操作 WebView 会崩溃。
                    let h = poll_handle.clone();
                    let main_h = h.clone();
                    let _ = h.run_on_main_thread(move || show_main(&main_h));
                }
            });
            let show_item = MenuItem::new(&handle, "显示面板", true, None::<&str>)?;
            let quit_item = MenuItem::new(&handle, "退出", true, None::<&str>)?;
            let menu = MenuBuilder::new(&handle)
                .item(&show_item)
                .separator()
                .item(&quit_item)
                .build()?;
            let show_id = show_item.id().clone();
            let quit_id = quit_item.id().clone();
            let icon = app.default_window_icon().cloned().unwrap();
            let _tray = TrayIconBuilder::new()
                .icon(icon)
                .tooltip("TDLVV 极简版")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(move |app, event| {
                    if event.id() == &show_id {
                        show_main(app);
                    } else if event.id() == &quit_id {
                        app.exit(0);
                    }
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        if let Some(win) = app.get_webview_window("main") {
                            // 迷你条形态下窗口仍是 visible，只是变矮了。
                            // 旧逻辑把它当成“可见 → 隐藏”，所以点图标反而把界面藏掉。
                            // 正确行为：迷你态或已隐藏 → 展开；只有展开态可见时才隐藏。
                            let mini = MINI_BOUNDS
                                .lock()
                                .map(|g| g.active)
                                .unwrap_or(false);
                            if mini || !win.is_visible().unwrap_or(false) {
                                show_main(app);
                            } else {
                                WINDOW_SHOWN.store(false, Ordering::Relaxed);
                                let _ = win.hide();
                            }
                        }
                    }
                })
                .build(app)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_state, team_action,
            set_theme, set_font, set_lang, set_notify, notify_due, set_autostart,
            update_check, update_download, update_status,
            open_url, open_path,
            attach_file, files_info, open_task_file, open_task_folder,
            win_close, win_pin, win_mini, win_drag, win_show, win_quit, save_bounds,
            read_clipboard_text, dummy
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

