const RAW_HTML: &str = include_str!("../ui/index.html");
const RAW_CSS: &str = include_str!("../ui/styles.css");
const RAW_JS: &str = include_str!("../ui/app.js");

pub fn assemble_shell_html() -> String {
    RAW_HTML
        .replace("/*__INLINE_STYLES__*/", RAW_CSS)
        .replace("//__INLINE_SCRIPT__", RAW_JS)
}

#[cfg(target_os = "windows")]
mod imp {
    use super::assemble_shell_html;
    use crate::config::{parse_deep_link_callback, APP_ID, APP_NAME, WINDOW_CLASS_NAME};
    use crate::ipc::AppController;
    use crate::win32_security::{os_str_to_wide, to_wide, wide_ptr_to_string};
    use serde_json::json;
    use std::cell::RefCell;
    use std::path::PathBuf;
    use std::ptr;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Arc;
    use winapi::ctypes::c_void;
    use winapi::shared::guiddef::REFIID;
    use winapi::shared::minwindef::{BOOL, FALSE, LPARAM, LRESULT, TRUE, UINT, WPARAM};
    use winapi::shared::ntdef::{HRESULT, LPCWSTR, LPWSTR};
    use winapi::shared::windef::{HBRUSH, HWND, RECT};
    use winapi::shared::winerror::{E_NOINTERFACE, S_OK};
    use winapi::um::combaseapi::{CoInitializeEx, CoTaskMemFree, CoUninitialize};
    use winapi::um::libloaderapi::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
    use winapi::um::objbase::COINIT_APARTMENTTHREADED;
    use winapi::um::unknwnbase::{IUnknown, IUnknownVtbl};
    use winapi::um::wingdi::{CreateSolidBrush, RGB};
    use winapi::um::winuser::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClientRect, GetMessageW,
        LoadCursorW, PostMessageW, PostQuitMessage, RegisterClassExW, ShowWindow, TranslateMessage,
        UpdateWindow, COPYDATASTRUCT, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, IDC_ARROW, MSG,
        SW_SHOW, WM_APP, WM_COPYDATA, WM_DESTROY, WM_SIZE, WNDCLASSEXW, WS_CLIPCHILDREN,
        WS_OVERLAPPEDWINDOW,
    };

    const WM_APP_IPC_DISPATCH: UINT = WM_APP + 42;
    pub const COPYDATA_DEEP_LINK_TAG: usize = 0x5737_4D43;

    type CreateEnvWithOptionsFn = unsafe extern "system" fn(
        browser_executable_folder: LPCWSTR,
        user_data_folder: LPCWSTR,
        environment_options: *mut IUnknown,
        environment_created_handler: *mut c_void,
    ) -> HRESULT;

    type GetAvailableVersionFn = unsafe extern "system" fn(
        browser_executable_folder: LPCWSTR,
        version_info: *mut LPWSTR,
    ) -> HRESULT;

    // Minimal frozen WebView2 1.0 COM vtable layouts compatible with WebView2 109 (1.0.1518.46)
    #[repr(C)]
    struct ICoreWebView2EnvironmentVtbl {
        parent: IUnknownVtbl,
        create_core_webview2_controller:
            unsafe extern "system" fn(*mut ICoreWebView2Environment, HWND, *mut c_void) -> HRESULT,
        create_web_resource_response: *const c_void,
        get_browser_version_string:
            unsafe extern "system" fn(*mut ICoreWebView2Environment, *mut LPWSTR) -> HRESULT,
    }
    #[repr(C)]
    struct ICoreWebView2Environment {
        lp_vtbl: *const ICoreWebView2EnvironmentVtbl,
    }

    #[repr(C)]
    struct ICoreWebView2ControllerVtbl {
        parent: IUnknownVtbl,
        get_is_visible: unsafe extern "system" fn(*mut ICoreWebView2Controller, *mut BOOL) -> HRESULT,
        put_is_visible: unsafe extern "system" fn(*mut ICoreWebView2Controller, BOOL) -> HRESULT,
        get_bounds: unsafe extern "system" fn(*mut ICoreWebView2Controller, *mut RECT) -> HRESULT,
        put_bounds: unsafe extern "system" fn(*mut ICoreWebView2Controller, RECT) -> HRESULT,
        _reserved: [*const c_void; 17],
        close: unsafe extern "system" fn(*mut ICoreWebView2Controller) -> HRESULT,
        get_core_webview2:
            unsafe extern "system" fn(*mut ICoreWebView2Controller, *mut *mut ICoreWebView2) -> HRESULT,
    }
    #[repr(C)]
    struct ICoreWebView2Controller {
        lp_vtbl: *const ICoreWebView2ControllerVtbl,
    }

    #[repr(C)]
    struct ICoreWebView2SettingsVtbl {
        parent: IUnknownVtbl,
        get_is_script_enabled: *const c_void,
        put_is_script_enabled: unsafe extern "system" fn(*mut ICoreWebView2Settings, BOOL) -> HRESULT,
        get_is_web_message_enabled: *const c_void,
        put_is_web_message_enabled:
            unsafe extern "system" fn(*mut ICoreWebView2Settings, BOOL) -> HRESULT,
        get_are_default_script_dialogs_enabled: *const c_void,
        put_are_default_script_dialogs_enabled:
            unsafe extern "system" fn(*mut ICoreWebView2Settings, BOOL) -> HRESULT,
        get_is_status_bar_enabled: *const c_void,
        put_is_status_bar_enabled:
            unsafe extern "system" fn(*mut ICoreWebView2Settings, BOOL) -> HRESULT,
        get_are_dev_tools_enabled: *const c_void,
        put_are_dev_tools_enabled:
            unsafe extern "system" fn(*mut ICoreWebView2Settings, BOOL) -> HRESULT,
    }
    #[repr(C)]
    struct ICoreWebView2Settings {
        lp_vtbl: *const ICoreWebView2SettingsVtbl,
    }

    #[repr(C)]
    struct ICoreWebView2Vtbl {
        parent: IUnknownVtbl,
        get_settings:
            unsafe extern "system" fn(*mut ICoreWebView2, *mut *mut ICoreWebView2Settings) -> HRESULT,
        get_source: *const c_void,
        navigate: unsafe extern "system" fn(*mut ICoreWebView2, LPCWSTR) -> HRESULT,
        navigate_to_string: unsafe extern "system" fn(*mut ICoreWebView2, LPCWSTR) -> HRESULT,
        _reserved: [*const c_void; 25],
        post_web_message_as_json: unsafe extern "system" fn(*mut ICoreWebView2, LPCWSTR) -> HRESULT,
        post_web_message_as_string: unsafe extern "system" fn(*mut ICoreWebView2, LPCWSTR) -> HRESULT,
        add_web_message_received:
            unsafe extern "system" fn(*mut ICoreWebView2, *mut c_void, *mut i64) -> HRESULT,
    }
    #[repr(C)]
    struct ICoreWebView2 {
        lp_vtbl: *const ICoreWebView2Vtbl,
    }

    #[repr(C)]
    struct ICoreWebView2WebMessageReceivedEventArgsVtbl {
        parent: IUnknownVtbl,
        get_source: *const c_void,
        get_web_message_as_json: unsafe extern "system" fn(
            *mut ICoreWebView2WebMessageReceivedEventArgs,
            *mut LPWSTR,
        ) -> HRESULT,
        try_get_web_message_as_string: unsafe extern "system" fn(
            *mut ICoreWebView2WebMessageReceivedEventArgs,
            *mut LPWSTR,
        ) -> HRESULT,
    }
    #[repr(C)]
    struct ICoreWebView2WebMessageReceivedEventArgs {
        lp_vtbl: *const ICoreWebView2WebMessageReceivedEventArgsVtbl,
    }

    struct HostWindowState {
        app_ctrl: Arc<AppController>,
        wv_controller: Option<*mut ICoreWebView2Controller>,
        wv_core: Option<*mut ICoreWebView2>,
        outbound_queue: Arc< std::sync::Mutex<Vec<String>> >,
    }

    thread_local! {
        static HOST_STATE: RefCell<Option<HostWindowState>> = const { RefCell::new(None) };
    }

    pub fn run_win32_webview2_shell(
        app_ctrl: Arc<AppController>,
        initial_deep_link: Option<String>,
    ) -> Result<(), String> {
        unsafe {
            set_explicit_app_user_model_id_dynamic(APP_ID);
            let hr = CoInitializeEx(ptr::null_mut(), COINIT_APARTMENTTHREADED);
            if hr < 0 {
                return Err(format!("初始化 Windows COM 组件失败 (HRESULT 0x{:08X})", hr as u32));
            }

            let loader_result = run_inner(app_ctrl, initial_deep_link);
            CoUninitialize();
            loader_result
        }
    }

    unsafe fn set_explicit_app_user_model_id_dynamic(app_id: &str) {
        let shell32 = LoadLibraryW(to_wide("shell32.dll").as_ptr());
        if !shell32.is_null() {
            let fn_ptr = GetProcAddress(
                shell32,
                b"SetCurrentProcessExplicitAppUserModelID\0".as_ptr() as *const i8,
            );
            if !fn_ptr.is_null() {
                let func: unsafe extern "system" fn(LPCWSTR) -> HRESULT =
                    std::mem::transmute(fn_ptr);
                let _ = func(to_wide(app_id).as_ptr());
            }
        }
    }

    unsafe fn run_inner(
        app_ctrl: Arc<AppController>,
        initial_deep_link: Option<String>,
    ) -> Result<(), String> {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."));

        let loader_path = exe_dir.join("WebView2Loader.dll");
        let loader_mod = if loader_path.exists() {
            LoadLibraryW(os_str_to_wide(loader_path.as_os_str()).as_ptr())
        } else {
            LoadLibraryW(to_wide("WebView2Loader.dll").as_ptr())
        };
        if loader_mod.is_null() {
            return Err(format!(
                "未能加载 WebView2Loader.dll（路径：{}）。请使用完整的安装包安装 Macro Win7 Preview。",
                loader_path.display()
            ));
        }

        let get_ver_ptr = GetProcAddress(
            loader_mod,
            b"GetAvailableCoreWebView2BrowserVersionString\0".as_ptr() as *const i8,
        );
        let create_env_ptr = GetProcAddress(
            loader_mod,
            b"CreateCoreWebView2EnvironmentWithOptions\0".as_ptr() as *const i8,
        );
        if get_ver_ptr.is_null() || create_env_ptr.is_null() {
            return Err("WebView2Loader.dll 导出符号不完整，文件可能已损坏。".to_string());
        }

        let get_ver: GetAvailableVersionFn = std::mem::transmute(get_ver_ptr);
        let create_env: CreateEnvWithOptionsFn = std::mem::transmute(create_env_ptr);

        // Prefer bundled Fixed Version Runtime 109 at <AppDir>\WebView2Runtime-109, else system runtime.
        let fixed_runtime_dir = exe_dir.join("WebView2Runtime-109");
        let fixed_wide = fixed_runtime_dir
            .is_dir()
            .then(|| os_str_to_wide(fixed_runtime_dir.as_os_str()));
        let browser_folder_ptr = fixed_wide
            .as_ref()
            .map(|v| v.as_ptr())
            .unwrap_or(ptr::null());

        let mut ver_str_ptr: LPWSTR = ptr::null_mut();
        let ver_hr = get_ver(browser_folder_ptr, &mut ver_str_ptr);
        if ver_hr < 0 || ver_str_ptr.is_null() {
            return Err(
                "未检测到兼容 Windows 7 SP1 的 Microsoft Edge WebView2 Runtime (109.0.1518.x x64)。\n\n\
                 请先安装微软官方针对 Windows 7 的最终支持版 WebView2 Runtime 109，\n\
                 或将离线运行时解压至程序目录下的 WebView2Runtime-109 文件夹后重新启动。"
                    .to_string(),
            );
        }
        let detected_version = wide_ptr_to_string(ver_str_ptr);
        CoTaskMemFree(ver_str_ptr as *mut c_void);
        app_ctrl.set_webview_version(detected_version);

        // Register isolated window class
        let hinstance = GetModuleHandleW(ptr::null());
        let class_name = to_wide(WINDOW_CLASS_NAME);
        let bg_brush: HBRUSH = CreateSolidBrush(RGB(248, 250, 252));
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as UINT,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: ptr::null_mut(),
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            hbrBackground: bg_brush,
            lpszMenuName: ptr::null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: ptr::null_mut(),
        };
        RegisterClassExW(&wc);

        let title = to_wide(APP_NAME);
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1180,
            780,
            ptr::null_mut(),
            ptr::null_mut(),
            hinstance,
            ptr::null_mut(),
        );
        if hwnd.is_null() {
            return Err("创建 Win32 主窗口失败。".to_string());
        }

        if let Some(link) = initial_deep_link {
            if let Some(cb) = parse_deep_link_callback(&link) {
                let _ = app_ctrl.handle_external_auth_callback(&cb.session_code, cb.state.as_deref());
            }
        }

        let outbound_queue = Arc::new(std::sync::Mutex::new(Vec::new()));
        let user_data_wide = os_str_to_wide(app_ctrl.storage.webview_profile_dir.as_os_str());
        HOST_STATE.with(|cell| {
            *cell.borrow_mut() = Some(HostWindowState {
                app_ctrl: Arc::clone(&app_ctrl),
                wv_controller: None,
                wv_core: None,
                outbound_queue,
            });
        });

        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);

        let env_handler = EnvCompletedHandler::into_raw(hwnd);
        let env_hr = create_env(
            browser_folder_ptr,
            user_data_wide.as_ptr(),
            ptr::null_mut(),
            env_handler,
        );
        if env_hr < 0 {
            return Err(format!(
                "创建隔离 WebView2 环境失败 (HRESULT 0x{:08X})。请确认数据目录 {} 可写且未被占用。",
                env_hr as u32,
                app_ctrl.storage.webview_profile_dir.display()
            ));
        }

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        Ok(())
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: UINT,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_SIZE => {
                resize_webview_to_client(hwnd);
                0
            }
            WM_APP_IPC_DISPATCH => {
                flush_outbound_messages();
                0
            }
            WM_COPYDATA => {
                let cds = &*(lparam as *const COPYDATASTRUCT);
                if cds.dwData == COPYDATA_DEEP_LINK_TAG && !cds.lpData.is_null() && cds.cbData > 0 {
                    let slice = std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize);
                    let raw_link = String::from_utf8_lossy(slice).into_owned();
                    if let Some(cb) = parse_deep_link_callback(&raw_link) {
                        HOST_STATE.with(|cell| {
                            let mut borrow = cell.borrow_mut();
                            if let Some(state) = borrow.as_mut() {
                                let event_json = match state
                                    .app_ctrl
                                    .handle_external_auth_callback(&cb.session_code, cb.state.as_deref())
                                {
                                    Ok(res) => json!({ "event": "auth_updated", "ok": true, "data": res }).to_string(),
                                    Err(err) => json!({ "event": "auth_updated", "ok": false, "error": err }).to_string(),
                                };
                                if let Ok(mut q) = state.outbound_queue.lock() {
                                    q.push(event_json);
                                }
                                PostMessageW(hwnd, WM_APP_IPC_DISPATCH, 0, 0);
                            }
                        });
                    }
                }
                1
            }
            WM_DESTROY => {
                HOST_STATE.with(|cell| {
                    if let Some(mut state) = cell.borrow_mut().take() {
                        if let Some(ctrl) = state.wv_controller.take() {
                            let _ = ((*(*ctrl).lp_vtbl).close)(ctrl);
                            let _ = ((*(*ctrl).lp_vtbl).parent.Release)(ctrl as *mut IUnknown);
                        }
                        if let Some(core) = state.wv_core.take() {
                            let _ = ((*(*core).lp_vtbl).parent.Release)(core as *mut IUnknown);
                        }
                    }
                });
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    unsafe fn resize_webview_to_client(hwnd: HWND) {
        let mut rect: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut rect);
        HOST_STATE.with(|cell| {
            if let Some(state) = cell.borrow().as_ref() {
                if let Some(ctrl) = state.wv_controller {
                    let _ = ((*(*ctrl).lp_vtbl).put_bounds)(ctrl, rect);
                }
            }
        });
    }

    unsafe fn flush_outbound_messages() {
        let batch: Vec<( *mut ICoreWebView2, String )> = HOST_STATE.with(|cell| {
            let borrow = cell.borrow();
            let Some(state) = borrow.as_ref() else {
                return Vec::new();
            };
            let Some(core) = state.wv_core else {
                return Vec::new();
            };
            let Ok(mut q) = state.outbound_queue.lock() else {
                return Vec::new();
            };
            q.drain(..).map(|msg| (core, msg)).collect()
        });
        for (core, json_str) in batch {
            let wide = to_wide(&json_str);
            let _ = ((*(*core).lp_vtbl).post_web_message_as_json)(core, wide.as_ptr());
        }
    }

    // --- Minimal COM Callback Implementations (Ref-counted IUnknown + Invoke) ---

    #[repr(C)]
    struct EnvCompletedVtbl {
        parent: IUnknownVtbl,
        invoke: unsafe extern "system" fn(*mut EnvCompletedHandler, HRESULT, *mut ICoreWebView2Environment) -> HRESULT,
    }
    #[repr(C)]
    struct EnvCompletedHandler {
        vtbl: *const EnvCompletedVtbl,
        refs: AtomicU32,
        hwnd: HWND,
    }

    static ENV_VTBL: EnvCompletedVtbl = EnvCompletedVtbl {
        parent: IUnknownVtbl {
            QueryInterface: env_qi,
            AddRef: env_add_ref,
            Release: env_release,
        },
        invoke: env_invoke,
    };

    impl EnvCompletedHandler {
        fn into_raw(hwnd: HWND) -> *mut c_void {
            Box::into_raw(Box::new(Self {
                vtbl: &ENV_VTBL,
                refs: AtomicU32::new(1),
                hwnd,
            })) as *mut c_void
        }
    }

    unsafe extern "system" fn env_qi(this: *mut IUnknown, _riid: REFIID, ppv: *mut *mut c_void) -> HRESULT {
        if ppv.is_null() {
            return E_NOINTERFACE;
        }
        *ppv = this as *mut c_void;
        env_add_ref(this);
        S_OK
    }
    unsafe extern "system" fn env_add_ref(this: *mut IUnknown) -> u32 {
        (*(this as *mut EnvCompletedHandler)).refs.fetch_add(1, Ordering::Relaxed) + 1
    }
    unsafe extern "system" fn env_release(this: *mut IUnknown) -> u32 {
        let prev = (*(this as *mut EnvCompletedHandler)).refs.fetch_sub(1, Ordering::Release);
        if prev == 1 {
            std::sync::atomic::fence(Ordering::Acquire);
            drop(Box::from_raw(this as *mut EnvCompletedHandler));
        }
        prev - 1
    }
    unsafe extern "system" fn env_invoke(
        this: *mut EnvCompletedHandler,
        error_code: HRESULT,
        env: *mut ICoreWebView2Environment,
    ) -> HRESULT {
        if error_code < 0 || env.is_null() {
            return S_OK;
        }
        let hwnd = (*this).hwnd;
        let ctrl_handler = ControllerCompletedHandler::into_raw(hwnd);
        let _ = ((*(*env).lp_vtbl).create_core_webview2_controller)(env, hwnd, ctrl_handler);
        S_OK
    }

    #[repr(C)]
    struct ControllerCompletedVtbl {
        parent: IUnknownVtbl,
        invoke: unsafe extern "system" fn(*mut ControllerCompletedHandler, HRESULT, *mut ICoreWebView2Controller) -> HRESULT,
    }
    #[repr(C)]
    struct ControllerCompletedHandler {
        vtbl: *const ControllerCompletedVtbl,
        refs: AtomicU32,
        hwnd: HWND,
    }

    static CTRL_VTBL: ControllerCompletedVtbl = ControllerCompletedVtbl {
        parent: IUnknownVtbl {
            QueryInterface: ctrl_qi,
            AddRef: ctrl_add_ref,
            Release: ctrl_release,
        },
        invoke: ctrl_invoke,
    };

    impl ControllerCompletedHandler {
        fn into_raw(hwnd: HWND) -> *mut c_void {
            Box::into_raw(Box::new(Self {
                vtbl: &CTRL_VTBL,
                refs: AtomicU32::new(1),
                hwnd,
            })) as *mut c_void
        }
    }

    unsafe extern "system" fn ctrl_qi(this: *mut IUnknown, _riid: REFIID, ppv: *mut *mut c_void) -> HRESULT {
        if ppv.is_null() {
            return E_NOINTERFACE;
        }
        *ppv = this as *mut c_void;
        ctrl_add_ref(this);
        S_OK
    }
    unsafe extern "system" fn ctrl_add_ref(this: *mut IUnknown) -> u32 {
        (*(this as *mut ControllerCompletedHandler)).refs.fetch_add(1, Ordering::Relaxed) + 1
    }
    unsafe extern "system" fn ctrl_release(this: *mut IUnknown) -> u32 {
        let prev = (*(this as *mut ControllerCompletedHandler)).refs.fetch_sub(1, Ordering::Release);
        if prev == 1 {
            std::sync::atomic::fence(Ordering::Acquire);
            drop(Box::from_raw(this as *mut ControllerCompletedHandler));
        }
        prev - 1
    }
    unsafe extern "system" fn ctrl_invoke(
        this: *mut ControllerCompletedHandler,
        error_code: HRESULT,
        controller: *mut ICoreWebView2Controller,
    ) -> HRESULT {
        if error_code < 0 || controller.is_null() {
            return S_OK;
        }
        let hwnd = (*this).hwnd;
        let _ = ((*(*controller).lp_vtbl).parent.AddRef)(controller as *mut IUnknown);

        let mut core: *mut ICoreWebView2 = ptr::null_mut();
        if ((*(*controller).lp_vtbl).get_core_webview2)(controller, &mut core) < 0 || core.is_null() {
            return S_OK;
        }

        let mut settings: *mut ICoreWebView2Settings = ptr::null_mut();
        if ((*(*core).lp_vtbl).get_settings)(core, &mut settings) >= 0 && !settings.is_null() {
            let _ = ((*(*settings).lp_vtbl).put_is_script_enabled)(settings, TRUE);
            let _ = ((*(*settings).lp_vtbl).put_is_web_message_enabled)(settings, TRUE);
            let _ = ((*(*settings).lp_vtbl).put_is_status_bar_enabled)(settings, FALSE);
            let _ = ((*(*settings).lp_vtbl).parent.Release)(settings as *mut IUnknown);
        }

        let mut token: i64 = 0;
        let msg_handler = WebMessageHandler::into_raw(hwnd);
        let _ = ((*(*core).lp_vtbl).add_web_message_received)(core, msg_handler, &mut token);

        let mut rect: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut rect);
        let _ = ((*(*controller).lp_vtbl).put_bounds)(controller, rect);
        let _ = ((*(*controller).lp_vtbl).put_is_visible)(controller, TRUE);

        HOST_STATE.with(|cell| {
            if let Some(state) = cell.borrow_mut().as_mut() {
                state.wv_controller = Some(controller);
                state.wv_core = Some(core);
            }
        });

        let html_wide = to_wide(&assemble_shell_html());
        let _ = ((*(*core).lp_vtbl).navigate_to_string)(core, html_wide.as_ptr());
        S_OK
    }

    #[repr(C)]
    struct WebMessageVtbl {
        parent: IUnknownVtbl,
        invoke: unsafe extern "system" fn(
            *mut WebMessageHandler,
            *mut ICoreWebView2,
            *mut ICoreWebView2WebMessageReceivedEventArgs,
        ) -> HRESULT,
    }
    #[repr(C)]
    struct WebMessageHandler {
        vtbl: *const WebMessageVtbl,
        refs: AtomicU32,
        hwnd: HWND,
    }

    static MSG_VTBL: WebMessageVtbl = WebMessageVtbl {
        parent: IUnknownVtbl {
            QueryInterface: msg_qi,
            AddRef: msg_add_ref,
            Release: msg_release,
        },
        invoke: msg_invoke,
    };

    impl WebMessageHandler {
        fn into_raw(hwnd: HWND) -> *mut c_void {
            Box::into_raw(Box::new(Self {
                vtbl: &MSG_VTBL,
                refs: AtomicU32::new(1),
                hwnd,
            })) as *mut c_void
        }
    }

    unsafe extern "system" fn msg_qi(this: *mut IUnknown, _riid: REFIID, ppv: *mut *mut c_void) -> HRESULT {
        if ppv.is_null() {
            return E_NOINTERFACE;
        }
        *ppv = this as *mut c_void;
        msg_add_ref(this);
        S_OK
    }
    unsafe extern "system" fn msg_add_ref(this: *mut IUnknown) -> u32 {
        (*(this as *mut WebMessageHandler)).refs.fetch_add(1, Ordering::Relaxed) + 1
    }
    unsafe extern "system" fn msg_release(this: *mut IUnknown) -> u32 {
        let prev = (*(this as *mut WebMessageHandler)).refs.fetch_sub(1, Ordering::Release);
        if prev == 1 {
            std::sync::atomic::fence(Ordering::Acquire);
            drop(Box::from_raw(this as *mut WebMessageHandler));
        }
        prev - 1
    }
    unsafe extern "system" fn msg_invoke(
        this: *mut WebMessageHandler,
        _sender: *mut ICoreWebView2,
        args: *mut ICoreWebView2WebMessageReceivedEventArgs,
    ) -> HRESULT {
        if args.is_null() {
            return S_OK;
        }
        let mut raw_ptr: LPWSTR = ptr::null_mut();
        let hr = ((*(*args).lp_vtbl).try_get_web_message_as_string)(args, &mut raw_ptr);
        if hr < 0 || raw_ptr.is_null() {
            return S_OK;
        }
        let incoming = wide_ptr_to_string(raw_ptr);
        CoTaskMemFree(raw_ptr as *mut c_void);

        let hwnd = (*this).hwnd;
        let pair_opt = HOST_STATE.with(|cell| {
            cell.borrow()
                .as_ref()
                .map(|s| (Arc::clone(&s.app_ctrl), Arc::clone(&s.outbound_queue)))
        });
        if let Some((app_ctrl, queue)) = pair_opt {
            let hwnd_usize = hwnd as usize;
            std::thread::spawn(move || {
                let response_json = app_ctrl.handle_raw_message(&incoming);
                if let Ok(mut q) = queue.lock() {
                    q.push(response_json);
                }
                PostMessageW(hwnd_usize as HWND, WM_APP_IPC_DISPATCH, 0, 0);
            });
        }
        S_OK
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use crate::ipc::AppController;
    use std::sync::Arc;

    pub fn run_win32_webview2_shell(
        _app_ctrl: Arc<AppController>,
        _initial_deep_link: Option<String>,
    ) -> Result<(), String> {
        let _ = super::assemble_shell_html();
        Err("Macro Win7 Preview 图形宿主仅在 Windows (Win7 SP1 x64+) 上运行。".to_string())
    }
}

pub use imp::run_win32_webview2_shell;
