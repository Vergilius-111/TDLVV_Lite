use serde_json::{json, Map, Value};
use std::fs;
use std::path::PathBuf;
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
}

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
        "platform": "win32",
        "taskFilesRoot": "",
        "version": "0.1.0",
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
fn save_bounds(payload: Value, state: State<'_, AppState>) {
    // 迷你态的尺寸是临时的，不要覆盖展开态记忆。
    if MINI_BOUNDS
        .lock()
        .map(|g| g.active)
        .unwrap_or(false)
    {
        return;
    }
    let num = |k: &str| payload.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0);
    let w = num("w").max(340.0) as u32;
    let h = num("h").max(460.0) as u32;
    write_window_bounds(&state.data_path, num("x") as i32, num("y") as i32, w, h);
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
        Ok(created_id) => {
            let _ = save_board(&state);
            push_state(&app, &state);
            json!({ "ok": true, "changed": true, "createdId": created_id })
        }
        Err(e) => json!({ "ok": false, "error": e }),
    }
}

fn apply_action(app: &AppHandle, state: &AppState, typ: &str, p: &Value) -> Result<String, String> {
    let mut board = state.board.lock().map_err(|e| e.to_string())?;
    let tasks = tasks_mut(&mut board);

    match typ {
        "addTask" => {
            let text = p.get("text").and_then(|v| v.as_str()).unwrap_or("").trim();
            if text.is_empty() { return Ok(String::new()); }
            let id = rid();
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
            t.insert("files".into(), json!([]));
            t.insert("file".into(), Value::Null);
            t.insert("personalDoneBy".into(), json!({}));
            t.insert("assigneeIds".into(), json!([]));
            t.insert("fields".into(), json!({}));
            t.insert("linkType".into(), json!(p.get("linkType").and_then(|v| v.as_str()).unwrap_or("")));
            t.insert("linkTarget".into(), json!(p.get("linkTarget").and_then(|v| v.as_str()).unwrap_or("")));
            tasks.insert(0, Value::Object(t));
            board["rev"] = json!(board["rev"].as_i64().unwrap_or(1) + 1);
            drop(board);
            let _ = app;
            Ok(id)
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
            Ok(String::new())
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
            Ok(String::new())
        }
        "deleteTask" => {
            let id = p.get("id").and_then(|v| v.as_str()).unwrap_or("");
            let before = tasks.len();
            tasks.retain(|t| t["id"].as_str() != Some(id));
            if tasks.len() != before {
                board["rev"] = json!(board["rev"].as_i64().unwrap_or(1) + 1);
            }
            Ok(String::new())
        }
        "pinTask" => {
            let id = p.get("id").and_then(|v| v.as_str()).unwrap_or("");
            if let Some(t) = tasks.iter_mut().find(|t| t["id"].as_str() == Some(id)) {
                let on = p.get("on").and_then(|v| v.as_bool()).unwrap_or(!t["pinned"].as_bool().unwrap_or(false));
                t["pinned"] = json!(on);
                t["pinnedAt"] = json!(if on { now_ms() } else { 0 });
                board["rev"] = json!(board["rev"].as_i64().unwrap_or(1) + 1);
            }
            Ok(String::new())
        }
        _ => Ok(String::new()),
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
    for pass in 0..4 {
        for a in &assets {
            let name = a.get("name").and_then(|v| v.as_str()).unwrap_or("").to_lowercase();
            let ok = if is_mac {
                match pass {
                    0 | 1 => name.contains("tauri") && name.contains("lite") && (name.ends_with(".zip") || name.ends_with(".dmg")),
                    _ => name.contains("lite") && (name.ends_with(".zip") || name.ends_with(".dmg")),
                }
            } else {
                match pass {
                    0 | 1 => name.contains("tauri") && name.contains("lite") && name.ends_with(".exe"),
                    2 => name.contains("lite") && name.ends_with(".exe"),
                    _ => name.contains("tauri") && name.contains("lite") && name.ends_with(".zip"),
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
    let name = if clean.ends_with(".exe") { clean } else { format!("{}.exe", clean) };
    let dir = std::env::var("USERPROFILE")
        .map(|p| PathBuf::from(p).join("Downloads"))
        .unwrap_or_else(|_| std::env::temp_dir());
    let _ = fs::create_dir_all(&dir);
    let dest = dir.join(&name);
    let dest_str = dest.to_string_lossy().to_string();
    if let Ok(mut st) = UPDATE_STATE.lock() {
        *st = Some(UpdateState {
            active: true, done: false, path: dest_str.clone(),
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
                "received": s.received, "total": s.total, "error": s.error
            }),
            None => json!({ "active": false, "done": false, "path": "", "received": 0, "total": 0, "error": "" }),
        },
        Err(e) => json!({ "active": false, "done": false, "error": e.to_string() }),
    }
}

#[tauri::command]
fn set_autostart(app: AppHandle, state: State<'_, AppState>, on: bool) {
    if let Ok(mut p) = state.prefs.lock() { p["autoStart"] = json!(on); }
    let _ = save_prefs(&state);
    push_state(&app, &state);
}

fn task_files_dir(state: &AppState) -> PathBuf {
    state.data_path.parent().unwrap_or(std::path::Path::new(".")).join("task-files")
}

fn safe_file_name(name: &str) -> String {
    let s: String = name.chars().map(|c| match c {
        '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
        _ => c,
    }).collect();
    let s = s.trim().trim_matches('.').to_string();
    if s.is_empty() { "task-file".to_string() } else { s }
}

#[tauri::command]
fn files_info(state: State<'_, AppState>) -> Value {
    let root = task_files_dir(&state);
    let mut count = 0usize;
    if let Ok(entries) = fs::read_dir(&root) {
        for e in entries.flatten() {
            if e.path().is_dir() {
                if let Ok(inner) = fs::read_dir(e.path()) { count += inner.count(); }
            }
        }
    }
    json!({ "ok": true, "root": root.to_string_lossy().to_string(), "files": count })
}

#[tauri::command]
fn attach_file(payload: Value, app: AppHandle, state: State<'_, AppState>) -> Value {
    let task_id = payload.get("taskId").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let name = payload.get("name").and_then(|v| v.as_str()).unwrap_or("任务文件");
    let bytes: Vec<u8> = match payload.get("data") {
        Some(Value::Array(a)) => a.iter().filter_map(|v| v.as_u64().map(|x| x as u8)).collect(),
        _ => Vec::new(),
    };
    if bytes.is_empty() { return json!({ "ok": false, "error": "文件是空的" }); }
    if bytes.len() > 200 * 1024 * 1024 { return json!({ "ok": false, "error": "文件不能超过 200MB" }); }

    let mut board = match state.board.lock() { Ok(b) => b, Err(e) => return json!({ "ok": false, "error": e.to_string() }) };
    let version = {
        let task = board["tasks"].as_array().and_then(|a| a.iter().find(|t| t["id"].as_str() == Some(task_id.as_str())));
        match task {
            None => return json!({ "ok": false, "error": "任务不存在" }),
            Some(t) => {
                let vb = t["files"].as_array().map(|a| a.len() as u64).unwrap_or(0);
                let v1 = t["file"].get("version").and_then(|v| v.as_u64()).unwrap_or(0);
                vb.max(v1) + 1
            }
        }
    };
    let dir = task_files_dir(&state).join(&task_id);
    if let Err(e) = fs::create_dir_all(&dir) { return json!({ "ok": false, "error": e.to_string() }); }
    let file_name = format!("v{}-{}", version, safe_file_name(name));
    let rel = format!("task-files/{}/{}", task_id, file_name);
    if let Err(e) = fs::write(dir.join(&file_name), &bytes) {
        return json!({ "ok": false, "error": e.to_string() });
    }
    let file_id = payload.get("fileId").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or("");
    let id = if file_id.is_empty() { rid() } else { file_id.to_string() };
    let meta = json!({
        "id": id,
        "name": name,
        "displayName": name,
        "size": bytes.len(),
        "version": version,
        "storedRel": rel,
        "root": task_files_dir(&state).to_string_lossy().to_string(),
        "createdAt": now_ms()
    });
    {
        let task = board["tasks"].as_array_mut().and_then(|a| a.iter_mut().find(|t| t["id"].as_str() == Some(task_id.as_str())));
        if let Some(t) = task {
            if !t["files"].is_array() { t["files"] = json!([]); }
            if let Some(arr) = t["files"].as_array_mut() {
                arr.retain(|f| f["id"].as_str() != Some(id.as_str()));
                arr.push(meta.clone());
            }
            board["rev"] = json!(board["rev"].as_i64().unwrap_or(1) + 1);
        }
    }
    drop(board);
    let _ = save_board(&state);
    push_state(&app, &state);
    json!({ "ok": true, "file": meta })
}

#[tauri::command]
fn open_task_file(payload: Value, state: State<'_, AppState>) -> Value {
    let task_id = payload.get("taskId").and_then(|v| v.as_str()).unwrap_or("");
    let file_id = payload.get("fileId").and_then(|v| v.as_str()).unwrap_or("");
    let board = match state.board.lock() { Ok(b) => b, Err(e) => return json!({ "ok": false, "error": e.to_string() }) };
    let task = board["tasks"].as_array().and_then(|a| a.iter().find(|t| t["id"].as_str() == Some(task_id)));
    let meta = task.and_then(|t| {
        let all: Vec<Value> = if let Some(a) = t["files"].as_array() { a.clone() } else { vec![] };
        all.into_iter().find(|f| f["id"].as_str() == Some(file_id) || file_id.is_empty())
    });
    drop(board);
    let meta = match meta { Some(m) => m, None => return json!({ "ok": false, "error": "这条任务还没有文件" }) };
    let root = meta["root"].as_str().unwrap_or("");
    let rel = meta["storedRel"].as_str().unwrap_or("");
    let path = if root.is_empty() { task_files_dir(&state).join(rel) } else { PathBuf::from(root).join(rel) };
    if !path.exists() { return json!({ "ok": false, "error": "文件不存在" }); }
    match std::process::Command::new("explorer.exe").arg(&path).spawn() {
        Ok(_) => json!({ "ok": true, "path": path.to_string_lossy().to_string() }),
        Err(e) => json!({ "ok": false, "error": e.to_string() }),
    }
}

#[tauri::command]
fn win_close(window: WebviewWindow) {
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
            // 用渲染层传来的当前边界，不调用 outer_position()/outer_size()。
            let num = |k: &str| payload.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0);
            let x = num("x") as i32;
            let y = num("y") as i32;
            let w = num("w").max(340.0) as u32;
            let bh = num("h").max(460.0) as u32;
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
fn win_show(window: WebviewWindow) {
    let _ = window.show();
    let _ = window.set_focus();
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
    let board = load_board(&data_path);
    let prefs = load_prefs(&data_path);

    tauri::Builder::default()
        .manage(AppState { board: Mutex::new(board), prefs: Mutex::new(prefs), data_path })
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
                        if let Some(win) = app.get_webview_window("main") {
                            let _ = win.show();
                            let _ = win.set_focus();
                        }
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
                        if let Some(win) = tray.app_handle().get_webview_window("main") {
                            if win.is_visible().unwrap_or(false) {
                                let _ = win.hide();
                            } else {
                                let _ = win.show();
                                let _ = win.set_focus();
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
            attach_file, files_info, open_task_file,
            win_close, win_pin, win_mini, win_drag, win_show, win_quit, save_bounds,
            dummy
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

