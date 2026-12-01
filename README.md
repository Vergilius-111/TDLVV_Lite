# TDLVV Lite（Tauri 极简版）

常驻桌面的极简任务清单：鼠标离开后自动收成桌面上的一条迷你条，移回去又展开成完整清单。基于 **Tauri 2 + WebView2**，不含 Electron / Chromium，安装包约 1~2 MB、安装后约 10 MB（WebView2 为 Windows 系统共享组件，不计入本项目占用）。

> 本仓库只放 **极简版**。多人协作、团队同步、设备码、局域网发现、cloudflared 内网穿透等功能在团队版仓库 [Vergilius-111/TDLVV](https://github.com/Vergilius-111/TDLVV)，两者数据和安装包互不通用。

[下载最新版](https://github.com/Vergilius-111/TDLVV_Lite/releases/latest) · 当前版本 **v0.1.0** · 仅支持 Windows 10/11 x64

## 安装

到 [Releases](https://github.com/Vergilius-111/TDLVV_Lite/releases/latest) 下载 `TDLVV-Lite-Tauri-v0.1.0-setup.exe` 并运行。安装完默认在后台运行，任务栏不留窗口，点右下角托盘图标 →「显示面板」即可呼出；托盘右键可退出。

启动程序会把任务数据和附件写在 **exe 所在目录**：

- `tdlvv-lite-state.json`：任务与完成状态
- `tdlvv-lite-prefs.json`：主题、字号、语言、到点提醒等偏好
- `tdlvv-lite-bounds.json`：窗口位置与大小记忆
- `task-files/`：任务附件

因此建议安装在**当前用户可写**的目录（例如 `D:\TDLVV-Lite`）；如果装到 `C:\Program Files`，请以管理员身份运行，或把安装目录改为可写。卸载时请先在设置里「导出备份」，卸载程序不会自动删除上面的数据文件。

## 功能

- **迷你条 / 展开态**：鼠标离开数秒自动收起；迷你态最多显示若干条未完成任务，无任务时显示「（暂无待办）」；可手动点右上角按钮立即收起。
- **任务**：底部输入框回车发布；单击勾选完成，双击任务在编辑框里改文字、链接/文件路径和截止提醒。
- **链接 / 文件**：任务可挂网址（点图标用系统默认浏览器打开）或本地文件（点图标用资源管理器打开）。添加附件支持三种方式：点底部 💻 按钮选择（可多选）、把文件拖进窗口、在输入框 `Ctrl+V` 粘贴文件；一条任务可挂多个附件。
- **截止与提醒**：点「⏰ 截止 / 提醒」打开日历，翻月选日期、滚轮选时/分，可设提前 1~48 小时提醒；只有设置过的任务才会显示 ⏰ 图标。到点弹 Windows 系统通知（TDLVV 图标），去重后不会因重启重复弹。
- **个人设置**：跟随系统 / 浅色 / 深色主题，小 / 中 / 大字号（立即生效并在重启后保持），中文 / English，到点提醒开关，导出 / 导入备份。
- **检查更新**：从本仓库的 GitHub Releases 拉取最新版本和更新要点，可后台下载安装包并显示进度，完成后可一键打开安装包。安装包会下载到 `Downloads`，不占安装目录。
- **窗口**：拖动顶部区域移动，拉伸边缘改大小；收起/展开后位置和尺寸都会记住；开机自启目前只保存偏好，暂不写入系统启动项。

## 从源码构建

前置条件：Node.js 18+、Rust stable（MSVC 工具链）、Visual Studio Build Tools（C++ 生成工具 + Windows SDK）、Tauri 2 系统依赖。

```bash
cd lite-tauri
npm install
npm run build -- --target x86_64-pc-windows-msvc
```

产物位置：

- 裸 exe：`src-tauri/target/release/tdlvv-lite-tauri.exe`
- NSIS 安装包：`src-tauri/target/release/bundle/nsis/TDLVV-Lite-Tauri_0.1.0_x64-setup.exe`

前端源码在 `src/`（`app.js`、`style.css`、`index.html`、`i18n.js`、`tauri-api.js`），Rust 后端在 `src-tauri/src/lib.rs`。`tauri-api.js` 是对 Electron `window.api` 的兼容层，前端沿用原极简版写法；新增系统能力时优先在 Rust 里加零依赖命令，再做一层适配。

## 更新发布约定

应用内「检查更新」读取的是本仓库的 `releases/latest`。发布新版本时需要：

1. 同步改 `src-tauri/tauri.conf.json`、`package.json`、`README.md` 的版本号；
2. 打 tag 并创建 GitHub Release，标签格式 `vX.Y.Z`；
3. 上传名为 `TDLVV-Lite-Tauri-vX.Y.Z-setup.exe` 的安装包作为 Release 资产（名字必须含 `tauri`、`lite`、以 `.exe` 结尾，否则更新器不会选中）；
4. 只 push 代码、不建 Release，应用内更新检查会提示「仓库暂无极简版发布包」。
