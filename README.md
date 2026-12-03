# TDLVV Lite（Tauri 极简版）

常驻桌面的极简任务清单：鼠标离开后自动收成桌面上的一条迷你条，移回去又展开成完整清单。基于 **Tauri 2**，不含 Electron / Chromium。Windows 用系统 WebView2（约 1~2 MB 安装包）；macOS 用系统 WKWebView（universal zip 约几 MB）。都不把浏览器运行时打进安装包。

> 本仓库只放 **极简版**。多人协作、团队同步、设备码、局域网发现、cloudflared 内网穿透等功能在团队版仓库 [Vergilius-111/TDLVV](https://github.com/Vergilius-111/TDLVV)，两者数据和安装包互不通用。

[下载最新版](https://github.com/Vergilius-111/TDLVV_Lite/releases/latest) · 当前版本 **v0.1.6** · Windows 10/11 x64 · macOS 11+（Apple Silicon / Intel 通用包）

## 安装

到 [Releases](https://github.com/Vergilius-111/TDLVV_Lite/releases/latest) 下载对应平台的包：Windows 运行 `TDLVV-Lite-Tauri-v0.1.6-setup.exe`；macOS 下载 `TDLVV-Lite-Tauri-v0.1.6-mac-universal.zip`，解压后把 `TDLVV Lite Tauri.app` 拖进「应用程序」。安装完成点「完成」会直接打开主面板；重复点击桌面图标只会唤起已有窗口，不会开多个后台。程序默认常驻托盘，点托盘图标 →「显示面板」即可呼出；托盘右键可退出。macOS 应用未签名且未公证，首次打开请在 Finder 右键 →「打开」。

Windows 把任务数据和附件写在 **exe 所在目录**；macOS 写在 `~/Library/Application Support/TDLVV Lite/`：

- `tdlvv-lite-state.json`：任务与完成状态
- `tdlvv-lite-prefs.json`：主题、字号、语言、到点提醒等偏好
- `tdlvv-lite-bounds.json`：窗口位置与大小记忆
- `任务同名文件夹/`：每个带附件的任务对应一个文件夹，里面存原始文件；老版本的 `task-files/` 仍可读取。

因此 Windows 建议安装在**当前用户可写**的目录（例如 `D:\TDLVV-Lite`）；如果装到 `C:\Program Files`，请以管理员身份运行，或把安装目录改为可写。卸载时请先在设置里「导出备份」，卸载程序不会自动删除上面的数据文件。

## 功能

- **迷你条 / 展开态**：鼠标离开数秒自动收起；迷你态最多显示若干条未完成任务，无任务时显示「（暂无待办）」；可手动点右上角按钮立即收起。
- **任务**：底部输入框回车发布；单击勾选完成，双击任务在编辑框里改文字、链接/文件路径和截止提醒。
- **链接 / 文件**：任务可挂网址（点图标用系统默认浏览器打开）或本地文件（点图标用资源管理器打开）。添加附件支持三种方式：点底部 💻 按钮选择（可多选）、把文件拖进窗口、在输入框 `Ctrl+V` 粘贴文件；一条任务可挂多个附件。把微信 / QQ 的**文本消息**直接拖进窗口，会立即建成一条新任务（拖的内容带文件时，文件一并作为附件）。只有带附件的任务才会在安装根目录（macOS 为 Application Support）按任务名建立文件夹，原始文件按原名存进去；无附件的任务不建文件夹。任务上的 💻 图标用系统默认程序打开这个原始文件，编辑器里还能一键打开任务文件夹。
- **截止与提醒**：点「⏰ 截止 / 提醒」打开日历，翻月选日期、滚轮选时/分，可设提前 1~48 小时提醒；只有设置过的任务才会显示 ⏰ 图标。到点弹系统通知（Windows 用 TDLVV 图标，macOS 用系统通知中心），去重后不会因重启重复弹。
- **个人设置**：跟随系统 / 浅色 / 深色主题，小 / 中 / 大字号（立即生效并在重启后保持），中文 / English，到点提醒开关，导出 / 导入备份。
- **检查更新**：从本仓库的 GitHub Releases 拉取最新版本和更新要点，可后台下载安装包并显示进度，完成后可一键打开安装包。安装包会下载到 `Downloads`，不占安装目录。
- **窗口**：拖动顶部区域移动，拉伸边缘改大小；收起/展开后位置和尺寸都会记住；开机自启目前只保存偏好，暂不写入系统启动项。

## 从源码构建

前置条件：Node.js 18+、Rust stable、Tauri 2 系统依赖。Windows 还需 MSVC 工具链与 VS Build Tools（C++ 生成工具 + Windows SDK）；macOS 需 Xcode Command Line Tools。

```bash
cd lite-tauri
npm install
npm run build -- --target x86_64-pc-windows-msvc
```

产物位置：

- 裸 exe：`src-tauri/target/release/tdlvv-lite-tauri.exe`
- NSIS 安装包：`src-tauri/target/release/bundle/nsis/TDLVV Lite Tauri_0.1.6_x64-setup.exe`

macOS 通用包用仓库里的 `.github/workflows/macos-build.yml`：在 GitHub 页面手动触发「Build macOS universal」，它会在 macOS 机器上分别编译 arm64 / x64，用 `lipo` 合成通用 app 并产出 zip，再从 Actions 页面下载。本地构建命令为 `npm run tauri build -- --bundles app`。

前端源码在 `src/`（`app.js`、`style.css`、`index.html`、`i18n.js`、`tauri-api.js`），Rust 后端在 `src-tauri/src/lib.rs`。`tauri-api.js` 是对 Electron `window.api` 的兼容层，前端沿用原极简版写法；新增系统能力时优先在 Rust 里加零依赖命令，再做一层适配。

## 更新发布约定

应用内「检查更新」读取的是本仓库的 `releases/latest`。发布新版本时需要：

1. 同步改 `src-tauri/tauri.conf.json`、`package.json`、`README.md` 的版本号；
2. 打 tag 并创建 GitHub Release，标签格式 `vX.Y.Z`；
3. 上传名为 `TDLVV-Lite-Tauri-vX.Y.Z-setup.exe` 的安装包作为 Release 资产（名字必须含 `tauri`、`lite`、以 `.exe` 结尾，否则更新器不会选中）；
4. 只 push 代码、不建 Release，应用内更新检查会提示「仓库暂无极简版发布包」。

## v0.1.6 更新要点

- 任务文件夹不再空建：只有带附件的任务才会按任务名创建文件夹并存入原始文件，无附件的任务不再产生空文件夹；不含附件的任务也不再显示任务文件夹路径。
- 同步合并 v0.1.4 / v0.1.5 的 macOS 修复：迷你条尺寸按物理像素换算、窗口坐标改用后端真实边界、托盘左键正确展开迷你态。

## v0.1.5 更新要点

- 修复 macOS 收缩后窗口被挪到屏幕外的问题：托盘与迷你条不再使用不可靠的 `window.screenX/screenY`，改由后端直接读取窗口真实坐标。
- 窗口尺寸保存同样改用后端真实边界，避免下次启动从错误位置恢复。

## v0.1.4 更新要点

- 修复 macOS 收缩成迷你条后内容被裁掉、看起来「界面没了」的问题：迷你态尺寸在 Retina 屏上按物理像素换算，并放开窗口最小高度限制。
- 修复托盘左键逻辑：迷你条形态下点图标现在是展开主面板，而不是把窗口隐藏；隐藏态点图标仍可唤出。
- 从极小尺寸恢复时主动触发一次 WebView 重排，避免内容区残留空白。

## v0.1.3 更新要点

- 界面图标统一为 Emoji：窗口按钮（➖📌🔧❌）、任务删除 🗑️、已完成 ✔️、发布 ➕、链接 🌐 / 文件 💻 等；英文模式补齐此前未翻译的文案。
- 微调界面间距：「已完成」栏不再显示箭头，截止时间日历翻月改回 ‹ / ›，日历底部两行按钮拉开间距；发布加号与链接/文件图标大小统一。
- 拖微信 / QQ 文本消息进窗口直接建成任务（带文件则一并作为附件）；Windows 与 macOS 均支持。
