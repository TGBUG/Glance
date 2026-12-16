# Glance · DeepSeek 专用版

这是一个基于 [Harukaon/Glance](https://github.com/Harukaon/Glance) 的深度特化 fork：**只使用 DeepSeek 官方 API** 完成截图 OCR、截图翻译和文本翻译。

> 与原版的区别：有道 OCR、必应、Google、微软、腾讯、Yandex、词霸等翻译引擎已全部移除；自定义 OpenAI-compatible 地址也已移除，请求端点固定为 `api.deepseek.com`。
> 更新检查指向 [TGBUG/Glance](https://github.com/TGBUG/Glance)，避免把上游通用版本当成更新重新装回来。

## 功能

- 截图翻译：DeepSeek OCR（`rich_layout_recognition`）识别文字与坐标 → DeepSeek Chat 翻译 → 本地字体渲染回原图
- 截图复制：DeepSeek OCR（`text_recognition`）识别文字后复制到剪贴板
- 文本框翻译：所有文本都交给 DeepSeek Chat 翻译
- 截图 OCR 与 Chat 翻译共用设置里的同一个 DeepSeek API Key
- 模型默认 `deepseek-flash`，可在设置中改为 `deepseek-v4-pro`；只接受以 `deepseek` 开头的模型名
- 翻译提示词可自定义（指定源语言 / 自动检测源语言两套）
- 翻译请求关闭思考模式，减少等待时间和不必要的 Token
- 全局快捷键、截图历史、系统托盘常驻等原版功能继续保留
- 网络代理设置会应用到 DeepSeek 请求和 GitHub 更新检查（Windows 优先读取系统代理；macOS / Linux 的系统代理模式使用 `HTTPS_PROXY` / `ALL_PROXY` 环境代理）

## 使用方法

| 操作 | 说明 |
|------|------|
| `Ctrl+Shift+X` | 全局快捷键，启动截图翻译（可在设置中修改） |
| 鼠标左键拖拽 | 框选要翻译的区域 |
| `Esc` / 鼠标右键 | 取消截图 |
| `Ctrl+Shift+C` | 全局快捷键，截图复制（可在设置中修改） |
| 点击托盘图标 | 显示主窗口 |
| 右键托盘图标 | 显示菜单（显示窗口 / 截图翻译 / 退出） |

关闭主窗口不会退出程序，Glance 会常驻系统托盘。

## 配置 DeepSeek

1. 打开主窗口右上角的设置。
2. 在「DeepSeek API Key」填入开放平台的 API Key。
3. 模型默认是 `deepseek-flash`；需要更强模型时可以改成 `deepseek-v4-pro`。
4. 截图翻译、截图复制和文本框翻译都会使用这个 Key。

### 会调用哪些 DeepSeek 接口

- 文本框翻译：`POST /chat/completions`
- 截图翻译：`POST /v1/tools/ocr` + `POST /chat/completions`
- 截图复制：`POST /v1/tools/ocr`

截图翻译会同时产生 OCR（按页计费）和 Chat（按 Token 计费）用量；截图复制只产生 OCR 用量。它们都出现在同一个 DeepSeek API Key 的用量里。

此版本不再提供自定义 API 地址。若从通用 fork 升级，旧设置里的 `llmConfig` 会被读取并迁移为 `deepseek`（保留 API Key、模型和提示词）。旧版默认模型 `gpt-4o-mini` 会自动替换为 `deepseek-flash`；其他非 DeepSeek 模型需要手动修改。

## 截图翻译实现说明

1. 把裁剪后的选区以 PNG 发送到 DeepSeek OCR 的 `/v1/tools/ocr`。
2. OCR 返回带 `<｜ref｜>` / `<｜box｜>` 标记的文本和归一化坐标。
3. 解析出文字块，交给 DeepSeek Chat 批量翻译。
4. 使用随应用打包的 Noto Sans CJK 字体，把译文画回原图对应位置。

截图复制模式只执行第 1 步和 OCR 文本提取，不调用 Chat 翻译。

## 技术栈

- **后端**：Rust + Tauri 2
- **前端**：原生 HTML / CSS / JavaScript
- **OCR / 翻译**：DeepSeek 官方 OCR 与 Chat Completions API
- **文字渲染**：fontdue + 内置 Noto Sans CJK SC 字体
- **截图**：Windows BitBlt（`screenshots` crate）
- **选区窗口**：winit + softbuffer 原生渲染（Windows / Linux），macOS 使用 WebView 选区窗口

## 项目结构

```
src-tauri/
├── src/
│   ├── main.rs              # 应用入口，托盘 & 窗口管理
│   ├── commands.rs          # Tauri 命令（截图、翻译、设置）
│   ├── deepseek_chat.rs     # DeepSeek Chat 翻译客户端
│   ├── deepseek_ocr.rs      # DeepSeek OCR 客户端
│   ├── deepseek_capture.rs  # 截图 OCR → 翻译 → 渲染流水线
│   ├── ocr_layout.rs        # OCR 布局标记解析
│   ├── text_render.rs       # 译文叠加渲染
│   ├── network.rs           # 代理设置与 HTTP 客户端
│   ├── config.rs            # 配置持久化
│   ├── models.rs            # 数据类型与设置结构
│   └── ...
├── icons/
└── Cargo.toml
ui/
├── index.html
├── capture.html
├── overlay.html
├── styles.css
└── app.js
assets/
└── fonts/NotoSansCJKsc-Regular.otf   # 截图译文渲染字体（OFL）
```

## 开发

需要 Rust 工具链和 Tauri CLI。仓库根目录的 `rust-toolchain.toml` 固定了 Rust `1.99.1`：依赖的 `screenshots 0.8.10` 在 Rust 1.100 的 never-type fallback 变更下无法编译（`E0277`，`!: ReadAll`）。

```bash
cargo install tauri-cli --version "^2" --locked
```

Linux 还需要安装 Tauri 的系统依赖（例如 `libwebkit2gtk-4.1-dev`、`libayatana-appindicator3-dev`、`librsvg2-dev`、`libxdo-dev`）。

开发运行：

```bash
cargo tauri dev
```

打包：

```bash
cargo tauri build
```

产物在 `src-tauri/target/release/bundle/` 下。

## Windows 便携版

在 GitHub Release 下载 `Glance-windows-x64-portable.zip`，解压后直接运行 `Glance.exe`，无需安装。Windows 10/11 通常已经内置 Microsoft Edge WebView2 Runtime；若程序无法启动，请安装 [Evergreen WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) 后重试。

## macOS 安装说明

由于 Glance 尚未启用付费开发者证书签名（不走 App Store），在 macOS 上首次下载安装后会触发系统安全拦截。

### 处理“已损坏，无法打开”报错
如果您通过浏览器下载后提示“已损坏，无法打开”，这通常是因为 macOS Gatekeeper 对未签名应用的严格隔离。请在终端执行以下命令：

```bash
sudo xattr -cr /Applications/Glance.app
```

### 首次运行提示“无法验证开发者”
1. 将 `Glance.app` 拖入 `Applications`（应用程序）文件夹。
2. **不要直接双击打开**，而是在访达（Finder）中**右键点击** `Glance.app`，选择“打开”。
3. 在弹出的对话框中再次选择“打开”。
4. 如果依然无法运行，请前往 **系统设置 > 隐私与安全性**，点击下方的“仍要打开”。

### 更新后截图全黑

Glance 目前使用临时签名，macOS 可能会把更新后的版本识别为一个新应用，导致旧版本的屏幕录制授权不再生效。请前往 **系统设置 > 隐私与安全性 > 屏幕与系统音频录制**（旧版 macOS 为“屏幕录制”），将 Glance 的开关关闭后重新开启，再完全退出并重新打开 Glance。

如果设置中没有 Glance，先运行一次截图功能触发授权提示；仍无法恢复时，可在终端执行 `tccutil reset ScreenCapture com.harukaon.glance`，重新打开 Glance 并再次授权。

## 许可证

MIT。截图译文渲染使用随仓库分发的 Noto Sans CJK SC 字体，详见 `assets/fonts/OFL-NotoSansCJK.txt`。

## 友链

- [Linux.do](https://linux.do) — 一个真实、自由、纯粹的技术社区