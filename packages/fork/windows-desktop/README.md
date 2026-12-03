# Windows 10 x64 Desktop Client Experiment

本目录为私有 Fork 中 Windows 10 x64 桌面客户端的**解耦试构建模块**。

## 1. 架构与解耦设计

- **独立入口**：仅通过本目录下的 `build.ps1`（Windows 原生）或 `build.sh` 执行构建。原有 `just build`、macOS/Linux/Android/iOS 发布链路完全不感知此模块。
- **配置隔离**：专属覆盖配置位于 `tauri.windows.conf.json`，显式关闭官方自动更新通道（`desktop-update.enabled = false`），不改写上游 `tauri.conf.json`，不覆盖全局 `.env`。
- **依赖隔离**：复用共享应用库与 Turso SQLite 缓存层，不引入未锁定的 Windows 专属依赖变更。
- **产物隔离**：构建缓存存放于 `packages/fork/windows-desktop/target/`，最终产物存放于 `packages/fork/windows-desktop/dist/`，绝不污染官方目标目录。
- **CI 隔离**：使用独立的 `.github/workflows/windows-desktop-experiment.yml` 工作流，由本模块变更或手动 `workflow_dispatch` 触发；仅上传 Actions 产物，运行验收通过后才可单独发布 Release。

Windows 11 优先使用上游 `apps/web/tauri/src-tauri/tauri.windows.conf.json` 和 `desktop_windows.yml`；本模块继续作为独立回退实现。官方工作流依赖专属 runner，尚未完成自托管登录、邮件、附件、缓存离线及安装卸载验收，暂不退役。Win7 使用另一个独立模块及数据目录。

## 2. 构建与运行命令

### 在 Windows 10 x64 本机构建

运行前确保已安装 Rust（带有 `x86_64-pc-windows-msvc` target）、Bun/Node 以及 Visual Studio C++ 构建工具：

```powershell
# 在仓储根目录或本目录下执行：
powershell -ExecutionPolicy Bypass -File packages/fork/windows-desktop/build.ps1
```

产物生成位置：
`packages/fork/windows-desktop/dist/Macro.exe`

### 跨平台编译（macOS / Linux）

依赖 Bun、`cargo-xwin`、`xwin` 以及 Tauri NSIS 打包所需工具：

```bash
bash packages/fork/windows-desktop/build.sh
```

脚本必须同时生成本次构建的 EXE 与 NSIS 安装包才会成功；打包失败立即退出，不回退到裸 Cargo 编译，也不复用旧安装包。回归检查：`python3 -m unittest discover -s packages/fork/windows-desktop -p 'test_*.py'`。

## 3. 原生能力与缓存保留说明

- **原生缓存机制**：前端通过 Tauri IPC 调用 `graphql_cache_plugin`，底层通过 `cache-turso`（Turso SQLite）持久化存储。在 Windows 下若 `D:\` 存在且可写，优先落盘至 `D:\MacroData\com.macro.app.prod\graphql-cache\cache.turso`（也可通过环境变量 `MACRO_GRAPHQL_CACHE_DIR` 显式覆盖），若 D 盘不可用则自动回退至 `%APPDATA%\com.macro.app.prod\graphql-cache\cache.turso`。
- **离线与断网**：应用启动时直接读取本地 SQLite 缓存，展示已同步邮件列表与标题；重新联网后沿用既有增量同步管道。
- **登录与 Deep Link**：注册 `macro://` 协议回调，保持自托管网关与 OAuth 认证回调一致。

## 4. 四项验收标准

- **A. 构建验收**：产出实际 `Macro.exe`（PE32+ executable, x86-64 GUI），附带 SHA256 校验。
- **B. Windows 10 启动验收**：在 Windows 10 21H2/22H2 x64 系统上启动，WebView2 正常渲染邮件主界面，无白屏与控制台闪烁。
- **C. 数据验收**：原生 SQLite 缓存初始化成功，邮件数据持久化写盘，重启后本地缓存数据完整读取。
- **D. 解耦验收**：默认构建流程不包含此模块，零上游核心代码漂移，门禁 100% 通过。

## 5. 官方 Windows 支持就绪后的退役步骤

当官方上游提供经检验可用的 Windows 实现时，执行以下步骤退役本模块：

1. 删除 `packages/fork/windows-desktop/` 目录；
2. 删除 `.github/workflows/windows-desktop-experiment.yml`；
3. 从 `.fork/customizations.yml` 中移除 `WINDOWS-DESKTOP-EXPERIMENT-001` 条目；
4. 从 `.fork/retirements.yml` 中核销对应退役记录；
5. 执行 `just fork-gate` 验证门禁全绿。
