# Macro Win7 Preview — Windows 7 SP1 x64 独立邮件客户端试验版

本目录为 `KevinLaucn/macro-docker` 中完全解耦隔离的 **Windows 7 Service Pack 1 x64** 邮件客户端试验实现。

## 1. 兼容性评估结论与技术选型（关口 1 架构依据）

1. **原生宿主与 VC Runtime 边界**：
   - Rust 自 `1.78.0` 起标准库静态导入 Windows 8/10 专属符号 `ProcessPrng` (`bcryptprimitives.dll`) 与 `WaitOnAddress` (`api-ms-win-core-synch-l1-2-0.dll`)，在 Windows 7 SP1 上会在加载期直接报错退出。
   - 本模块独立锁定 **`Rust 1.77.2`**（官方最后一个 Tier-1 支持 Windows 7 SP1 的版本），并在 `.cargo/config.toml` 中开启 **`+crt-static`** 与 **`/SUBSYSTEM:WINDOWS,6.01`**，消除裸机 Win7 SP1 缺失 `vcruntime140.dll` 或未安装 `KB2999226 (UCRT)` 补丁的问题。
   - 高版本 DPI API 全部禁用静态导入，仅通过 `GetProcAddress` 动态调用 Win7 原生 `SetProcessDPIAware`。
2. **WebView2 109 与前端兼容边界**：
   - Microsoft Edge WebView2 对 Windows 7 SP1 的最终支持分支为 **`109.0.1518.x`**（对应官方 NuGet SDK `Microsoft.Web.WebView2` `1.0.1518.46`，`WebView2Loader.dll` SHA256 锁定为 `cdd25193bb80a1128f9cd9867e901f9a9d746d8e49a82a326babd0abce07da05`，PE 子系统版本 `5.2`，仅导入 `KERNEL32.dll`）。
   - 经静态扫描确认，共享主前端 `apps/web` 要求 `chrome >= 111`（Tailwind CSS v4 产物含 `color-mix(in oklab, ...)` 与 `@property`，业务代码调用 Chrome 110+ 的 `Array.prototype.toSorted()` / `toReversed()`），无法直接在 Chromium 109 中完整运行。
   - 因此按隔离要求在本模块 `ui/` 内提供面向 Chromium 109 严格验证的**简体中文精简邮件工作台**（ES2020 + 标准 CSS3，并通过 `scripts/check_win7_compat.py` 强制门禁校验）。
3. **TLS 与沙箱红线**：
   - 原生网络层采用 `ureq + rustls + webpki-roots`（现代 TLS 1.2/1.3 栈，不依赖 Win7 旧版 Schannel），**严格开启服务端证书链与主机名校验**；
   - WebView2 保持默认 Chromium 沙箱开启，邮件 HTML 正文置于 `<iframe sandbox="">` 无脚本沙箱中渲染。

## 2. 硬隔离清单

| 维度 | Win7 试验版取值 | 与现有客户端隔离方式 |
| --- | --- | --- |
| 应用名称 | `Macro Win7 Preview` | 独立窗口标题、开始菜单目录与桌面快捷方式 |
| 应用 ID | `com.macro.app.win7.preview` | 独立 AppUserModelID 与注册表键，不触碰 `com.macro.app.prod` |
| 安装目录 | `%LOCALAPPDATA%\Programs\MacroWin7Preview` | 独立目录与独立卸载程序 `Uninstall-MacroWin7Preview.exe` |
| 单实例锁 | `Local\com.macro.app.win7.preview.single_instance` | 可与现有客户端同时运行、独立安装与卸载 |
| 数据与缓存目录 | `D:\MacroData-Win7\<Windows 用户 SID>` | 受保护 DACL `D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;<SID>)` 仅当前用户与 SYSTEM 可访问；D 盘不可用时弹出中文错误退出，绝不静默切换目录 |
| 浏览器配置/Cookie | `D:\MacroData-Win7\<SID>\webview2-profile` | 独立 WebView2 `userDataFolder`，不共享 Cookie 或 IndexedDB |
| 登录授权与协议 | 浏览器回环回调优先；可选 `macro-win7-preview://` | 绝不注册现有 `macro://`；内置生产域名拦截，禁止连接生产后端 |
| 自动更新 | `false`（永久关闭） | 无后台更新检查，独立 CI 仅产出 Actions Artifact，不上传正式 Release |

## 3. 本地检查与构建命令

### 跨平台静态兼容门禁与单测（macOS / Linux）

```bash
bash packages/fork/windows7-desktop/scripts/build.sh
```

### Windows 完整构建与 NSIS 安装包生成

```powershell
pwsh -ExecutionPolicy Bypass -File packages/fork/windows7-desktop/scripts/build.ps1
```

产物位于 `packages/fork/windows7-desktop/dist/`：
- `Macro-Win7-Preview-0.1.0-x64-setup.exe`（简体中文 NSIS 安装包）
- `MacroWin7Preview.exe` + `WebView2Loader.dll`
- `build-manifest.json`（锁定版本与构建元数据清单）
- `win7-static-compat-report.json`（PE 导入表、Subsystem 6.1、静态 CRT 与 Chromium 109 扫描报告）
- `verification-summary.json`（静态门禁与 Win7 VM 验收状态）
- `SHA256SUMS.txt`

## 4. Windows 7 SP1 x64 虚拟机两道关口实机验收步骤

> **前置准备**：在干净的 Windows 7 SP1 x64 虚拟机中挂载可读写的 `D:` 分区，并安装微软官方最终版 WebView2 Runtime `109.0.1518.x` x64（或将 Fixed Version Runtime 109 解压至安装目录下的 `WebView2Runtime-109` 文件夹）。

### 关口 1：最小壳、中文引导与持久化恢复验收
1. 运行 `Macro-Win7-Preview-0.1.0-x64-setup.exe`，确认安装界面为简体中文，默认安装路径为 `%LOCALAPPDATA%\Programs\MacroWin7Preview`。
2. 启动 `Macro Win7 Preview`，确认弹出简体中文首次启动引导，核对显示的当前用户 SID 与 `D:\MacroData-Win7\<SID>`。
3. 在 Windows 命令行执行 `icacls "D:\MacroData-Win7\<SID>"`，确认仅 `NT AUTHORITY\SYSTEM` 与当前登录用户拥有 `(OI)(CI)(F)` 权限且继承已阻断。
4. 点击右上角「关口 1 自检」，输入自定义中文探针文本并点击「执行双向通信与写盘自检」，确认 JSON 报告返回 `ipc_roundtrip_ok: true`、`persistence_write_read_ok: true`。
5. 完全退出并重新启动客户端，再次打开「关口 1 自检」，确认启动次数 `+1` 且上次写入的中文探针值完整保留。
6. 卸载或临时移除 `D:` 盘符后启动客户端，确认弹出简体中文错误提示并退出，且 `C:\`、`%APPDATA%`、`D:\MacroData` 未产生任何新目录。

### 关口 2：独立测试后端邮件收发、离线缓存、草稿恢复与并装隔离验收
1. 在「环境与登录」中填入独立测试后端 HTTPS 地址（尝试输入生产域名如 `https://macro.com` 应被中文安全拦截），使用浏览器授权返回（或测试账号登录）完成登录。
2. **收件与附件下载**：点击「刷新同步」拉取收件箱会话，点开带附件邮件查看正文并下载保存附件。
3. **断网读缓存**：断开 VM 网卡，重启客户端，确认顶部显示离线横幅，已缓存的邮件列表与已打开过的邮件正文均可离线正常阅读。
4. **草稿重启恢复**：断网或联网状态下点击「写邮件」，填写收件人、主题、正文并添加本地附件，等待 1 秒后直接结束进程；重新启动客户端进入「本地草稿」，确认草稿与附件完整恢复。
5. **断网发送与重连幂等补发**：保持 VM 断网，点击草稿的「发送邮件」，确认进入「发件队列（离线排队中）」；恢复 VM 网络连接并点击「立即重连同步」（或触发自动联网事件），确认队列状态变为「已成功发送」，且测试收件箱仅收到 **1 封**邮件（无重复投递）。
6. **并装与卸载互不干扰**：在同一台机器同时安装现有客户端与 `Macro Win7 Preview`，同时运行两者，随后运行 `Uninstall-MacroWin7Preview.exe` 卸载试验版，确认现有客户端的程序目录、快捷方式、`macro://` 协议与 `D:\MacroData` 数据毫发无损。
