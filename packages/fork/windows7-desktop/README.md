# Macro (Windows 7 SP1 x64) 正式桌面客户端

本目录（`packages/fork/windows7-desktop/`）承载面向 **Windows 7 SP1 x64** 的正式 Macro 桌面客户端兼容构建、原生宿主包装器、WebView2 109 前端适配与简体中文 NSIS 安装程序。

验收状态：兼容层静态测试通过，尚未完成本次上游整合后的原生安装包构建及 Win7 SP1 x64 实机验收；不得作为已验证正式版本发布。退役条件独立记录于 `.fork/retirements.yml`，不随 Windows 11 回退模块一起删除。

- **正式客户端基线（`origin/main`）**：`f10f206963b6a03edfbacb2a4050d71f1720dd4c`
- **对照试验分支基线（`codex/win7-client-poc`）**：`c13d7ff9b2d5e4e346980e6a136ff5661cc4d93b`

## 1. 架构设计与正式客户端 100% 复用

1. **直接复用正式前端（`apps/web`）**：
   - 通过 `vite.win7.config.mts` 直接包装 `apps/web/vite.base.ts`，保持与正式 Windows 客户端完全一致的简体中文首次启动引导、标准账号登录（`https://chat.chnprints.com`）、收件箱、邮件线程、回复、回复全部、转发、Lexical 富文本编辑器、附件上传/下载、草稿、离线缓存与发件队列。
   - 已移除 `Preview` / `试验版` 标识、测试后端地址输入框及自检工作台。
   - 构建目标设为 `chrome109` 与 LightningCSS `chrome: 109 << 16`，并在构建期首屏降级 `#boot-shell` 内联样式，同时注入 `polyfills/win7-webview109-init.js` 补齐 ES2023/ES2024 语言方法（`toSorted`、`toReversed`、`toSpliced`、`with`、`Object.groupBy`、`Map.groupBy`、`Promise.withResolvers`、`URL.canParse`、`URL.parse`、`Array.fromAsync`、Set 集合运算等）以及 Chromium 109 运行时 CSSOM `oklch()` / `oklab()` / `color-mix()` 动态色彩解析。

2. **直接复用正式原生宿主与插件（`apps/web/tauri/src-tauri`）**：
   - 采用与 `apps/web/tauri/desktop-cef` 相同的独立 Cargo Workspace 包装模式（`src-tauri-win7/`），以 `default-features = false` 直接链接正式 `app_lib`、`graphql_cache_plugin`（Turso SQLite 离线缓存）、`tauri-plugin-http`、`tauri-plugin-websocket`、`navigation_plugin` 等核心插件。
   - **PE64 与 CRT 兼容**：启用静态 VC/UCRT 链接（`+crt-static` + `/NODEFAULTLIB:msvcrt.lib`），设置链接器 `/SUBSYSTEM:WINDOWS,6.01`，并通过 `src-tauri-win7/c_shims/win7_shims.c`（`_WIN32_WINNT=0x0601`）以 `/WHOLEARCHIVE:win7_shims.lib` 提供正式客户端在 Rust 1.94 下引入的全部 10 个非 Win7 API 兼容转发桩（`ProcessPrng` → `RtlGenRandom`、`GetSystemTimePreciseAsFileTime` → `GetSystemTimeAsFileTime`、`WaitOnAddress` / `WakeByAddress*` → Win7 Keyed Hash + `SRWLOCK`/`CONDITION_VARIABLE`、`CoIncrementMTAUsage` → `CoInitializeEx`、`EventSetInformation`、WinRT 与 WebAuthn 安全降级桩）。
   - **安全红线**：保留完整 `rustls` TLS 证书与主机名严格校验，保留 WebView2 渲染沙箱，严禁 `--no-sandbox` 或 `--ignore-certificate-errors`。

3. **完全隔离的安装、协议与用户数据**：
   - **应用标识**：`com.macro.app.win7`（与正式 Win10+ 客户端 `com.macro.app.prod` 独立）
   - **安装目录**：`%LOCALAPPDATA%\Programs\MacroWin7`（主程序 `MacroWin7.exe`，卸载程序 `Uninstall-MacroWin7.exe`）
   - **快捷方式与卸载显示名**：`Macro (Windows 7)`（主窗口标题：`Macro`）
   - **单实例互斥体**：`Local\com.macro.app.win7.single_instance`
   - **浏览器登录回跳**：Google 登录通过 Win7 专用 IPC 进入本机监听器。客户端在 `127.0.0.1` 的临时端口监听，并在启动浏览器前把回跳地址改为 `localhost`。监听在收到本次请求的回跳后关闭，最长等待 5 分钟。
   - **手动登录**：如果浏览器已显示一次性登录码但客户端没有自动登录，在 Win7 登录页展开「使用一次性登录码」，粘贴后会自动兑换。登录码只可使用一次，有效期为 5 分钟。
   - **密码登录**：展开「使用 Macro 邮箱和密码登录」，填写原 Macro 账号的邮箱和已设置的 Macro 密码。登录完成后会加载该账号已有的 Gmail 绑定。
   - **兑换请求**：自动回跳和手动粘贴同时提交同一登录码时，共用一次兑换。兑换使用正式客户端的原生 Cookie 存储。Win7 适配证书链参数，并限制单次请求的等待时间。只有认证服务返回 HTTP 400 才提示登录码无效。
   - **自定义协议**：安装程序仅为当前用户注册 `macro-win7://`。
   - **自动更新**：桌面自更新与 OTA 热更新通道均显式关闭（`desktop-update.enabled = false`、`auto_apply_update` 关闭）。
   - **数据目录与权限**：所有离线缓存（`graphql-cache\cache.turso`）、原生 Cookie、日志与 WebView2 用户配置全部收敛在 `D:\MacroData-Win7\<Windows 用户 SID>\`，并通过 `SetNamedSecurityInfoW` 施加受保护 DACL `D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;<SID>)`（阻断继承，仅允许当前登录用户与 `SYSTEM` 完全控制）。当 `D:\` 不存在或不可写时，弹出明确简体中文错误提示并退出，绝不静默回退到 `C:\`、`%APPDATA%` 或读取 `D:\MacroData`。

## 2. 验证命令

- 仓库静态契约、PE64 导入表扫描器与 WebView2 109 Polyfill 单元测试（无需本地重型编译）：
  `bash packages/fork/windows7-desktop/scripts/build.sh`
- Windows 构建机完整打包与静态兼容门禁：
  `pwsh -File packages/fork/windows7-desktop/scripts/build.ps1`

## 3. 干净 Windows 7 SP1 x64 实机/虚拟机验收清单

GitHub Actions 仅完成 x64 安装包构建、SHA256 固化与 PE64/前端静态兼容门禁检查。最终签收必须在已安装 SHA-2 代码签名支持更新（KB4474419 / KB4490628）、TLS 1.2 系统默认启用更新（KB3140245）及 Microsoft Edge WebView2 Evergreen Runtime `109.0.1518.x` 的干净 Windows 7 SP1 x64 实机或虚拟机上逐项执行：

1. 安装 `Macro-windows7-x64-setup.exe`、启动客户端、核验简体中文首次引导、完成浏览器账号授权回跳登录、退出重启客户端后保持已登录状态。
2. 使用授权验收账号实际执行收信、发信、回复全部与转发，在对端邮箱核对投递内容、收件人与线程归属一致。
3. 上传常见附件发送并从收到的邮件下载打开附件，核对文件字节大小、SHA256 与内容完整无损。
4. 断开网络后仍可正常打开并阅读已缓存邮件线程；离线编辑带附件草稿，退出并重启客户端后草稿正文与附件完整恢复。
5. 离线点击发送进入发件队列，恢复网络连接后自动完成补发，对端仅收到唯一一封邮件（幂等无重复投递）。
6. 在同一台机器或对照环境验证与正式 Windows 客户端并装、同时启动、分别卸载互不影响（注册表、快捷方式、`macro://` 协议与 `D:\MacroData` 零污染）。
