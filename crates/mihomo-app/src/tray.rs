#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    ShowWindow,
    OpenLogs,
    OpenStats,
    OpenSettings,
    ToggleSysProxy,
    QuitApp,
}

#[cfg(windows)]
mod win_impl {
    use super::TrayCommand;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::sync::atomic::{AtomicIsize, Ordering};
    use std::sync::{Arc, OnceLock};
    use tokio::sync::mpsc;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
        DeleteObject,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{
        NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
        DestroyIcon, DestroyMenu, DispatchMessageW, GetCursorPos, GetMessageW, HICON, ICON_BIG,
        ICON_SMALL, ICONINFO, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW, MF_SEPARATOR, MF_STRING,
        MSG, PostMessageW, PostQuitMessage, RegisterClassW, SW_HIDE, SW_RESTORE, SW_SHOW,
        SendMessageW, SetForegroundWindow, ShowWindow, TPM_NONOTIFY, TPM_RETURNCMD,
        TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY,
        WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_RBUTTONUP, WM_SETICON, WM_USER, WNDCLASSW,
    };

    const WM_TRAYICON: u32 = WM_USER + 101;
    const TRAY_UID: u32 = 0x4D46_0001;

    const CMD_SHOW: usize = 1001;
    const CMD_LOGS: usize = 1002;
    const CMD_STATS: usize = 1003;
    const CMD_SETTINGS: usize = 1004;
    const CMD_SYS_PROXY: usize = 1005;
    const CMD_QUIT: usize = 1099;

    struct TrayShared {
        main_hwnd: AtomicIsize,
        tray_hwnd: AtomicIsize,
        tx: mpsc::UnboundedSender<TrayCommand>,
    }

    static SHARED: OnceLock<Arc<TrayShared>> = OnceLock::new();

    #[derive(Clone)]
    pub struct TrayHandle {
        shared: Arc<TrayShared>,
    }

    impl TrayHandle {
        pub fn start() -> (Self, mpsc::UnboundedReceiver<TrayCommand>) {
            let (tx, rx) = mpsc::unbounded_channel();
            let shared = Arc::new(TrayShared {
                main_hwnd: AtomicIsize::new(0),
                tray_hwnd: AtomicIsize::new(0),
                tx,
            });
            let _ = SHARED.set(Arc::clone(&shared));

            let shared_thread = Arc::clone(&shared);
            std::thread::Builder::new()
                .name("mihomo-flow-tray".to_string())
                .spawn(move || {
                    run_tray_loop(shared_thread);
                })
                .ok();

            (Self { shared }, rx)
        }

        pub fn set_main_hwnd(&self, hwnd: isize) {
            self.shared.main_hwnd.store(hwnd, Ordering::SeqCst);
        }

        pub fn hide_main_window(&self) {
            let hwnd = self.shared.main_hwnd.load(Ordering::SeqCst);
            if hwnd != 0 {
                unsafe {
                    ShowWindow(hwnd as HWND, SW_HIDE);
                }
            }
        }

        pub fn show_main_window(&self) {
            let hwnd = self.shared.main_hwnd.load(Ordering::SeqCst);
            if hwnd != 0 {
                unsafe {
                    ShowWindow(hwnd as HWND, SW_SHOW);
                    ShowWindow(hwnd as HWND, SW_RESTORE);
                    SetForegroundWindow(hwnd as HWND);
                }
            }
        }

        pub fn shutdown(&self) {
            let tray = self.shared.tray_hwnd.swap(0, Ordering::SeqCst);
            if tray != 0 {
                unsafe {
                    PostMessageW(tray as HWND, WM_CLOSE, 0, 0);
                }
            }
        }
    }

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn run_tray_loop(shared: Arc<TrayShared>) {
        unsafe {
            let hinstance = GetModuleHandleW(std::ptr::null());
            let class_name = to_wide("MihomoFlowTrayWindowClass");

            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(tray_wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: std::ptr::null_mut(),
                hCursor: std::ptr::null_mut(),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class_name.as_ptr(),
            };
            RegisterClassW(&wc);

            let hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                to_wide("MihomoFlowTray").as_ptr(),
                0,
                0,
                0,
                0,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinstance,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                return;
            }
            shared.tray_hwnd.store(hwnd as isize, Ordering::SeqCst);

            let icon = load_embedded_icon(32).unwrap_or_else(|| create_cute_tray_icon());

            let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
            nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = hwnd;
            nid.uID = TRAY_UID;
            nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            nid.uCallbackMessage = WM_TRAYICON;
            nid.hIcon = icon;

            let tip = to_wide("Mihomo Flow — 代理客户端");
            let copy_len = tip.len().min(nid.szTip.len());
            nid.szTip[..copy_len].copy_from_slice(&tip[..copy_len]);

            Shell_NotifyIconW(NIM_ADD, &nid);

            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            // Always remove tray icon cleanly on exit
            Shell_NotifyIconW(NIM_DELETE, &nid);
            if !icon.is_null() {
                DestroyIcon(icon);
            }
        }
    }

    unsafe extern "system" fn tray_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_TRAYICON => {
                let ev = (lparam & 0xFFFF) as u32;
                match ev {
                    WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
                        if let Some(shared) = SHARED.get() {
                            let main = shared.main_hwnd.load(Ordering::SeqCst);
                            if main != 0 {
                                unsafe {
                                    ShowWindow(main as HWND, SW_SHOW);
                                    ShowWindow(main as HWND, SW_RESTORE);
                                    SetForegroundWindow(main as HWND);
                                }
                            }
                            let _ = shared.tx.send(TrayCommand::ShowWindow);
                        }
                    }
                    WM_RBUTTONUP | WM_CONTEXTMENU => {
                        show_context_menu(hwnd);
                    }
                    _ => {}
                }
                0
            }
            WM_CLOSE => {
                unsafe { windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd) };
                0
            }
            WM_DESTROY => {
                unsafe { PostQuitMessage(0) };
                0
            }
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }

    fn show_context_menu(tray_hwnd: HWND) {
        unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return;
            }
            AppendMenuW(menu, MF_STRING, CMD_SHOW, to_wide("显示 Mihomo Flow").as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            AppendMenuW(menu, MF_STRING, CMD_SYS_PROXY, to_wide("切换系统代理").as_ptr());
            AppendMenuW(menu, MF_STRING, CMD_LOGS, to_wide("查看连接与内核日志").as_ptr());
            AppendMenuW(menu, MF_STRING, CMD_STATS, to_wide("流量统计").as_ptr());
            AppendMenuW(menu, MF_STRING, CMD_SETTINGS, to_wide("设置").as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            AppendMenuW(menu, MF_STRING, CMD_QUIT, to_wide("退出 Mihomo Flow").as_ptr());

            let mut pt: POINT = std::mem::zeroed();
            GetCursorPos(&mut pt);
            SetForegroundWindow(tray_hwnd);

            let cmd = TrackPopupMenu(
                menu,
                TPM_RIGHTBUTTON | TPM_NONOTIFY | TPM_RETURNCMD,
                pt.x,
                pt.y,
                0,
                tray_hwnd,
                std::ptr::null(),
            ) as usize;
            DestroyMenu(menu);

            if let Some(shared) = SHARED.get() {
                let action = match cmd {
                    CMD_SHOW => Some(TrayCommand::ShowWindow),
                    CMD_SYS_PROXY => Some(TrayCommand::ToggleSysProxy),
                    CMD_LOGS => Some(TrayCommand::OpenLogs),
                    CMD_STATS => Some(TrayCommand::OpenStats),
                    CMD_SETTINGS => Some(TrayCommand::OpenSettings),
                    CMD_QUIT => Some(TrayCommand::QuitApp),
                    _ => None,
                };
                if let Some(act) = action {
                    if matches!(
                        act,
                        TrayCommand::ShowWindow
                            | TrayCommand::OpenLogs
                            | TrayCommand::OpenStats
                            | TrayCommand::OpenSettings
                    ) {
                        let main = shared.main_hwnd.load(Ordering::SeqCst);
                        if main != 0 {
                            ShowWindow(main as HWND, SW_SHOW);
                            ShowWindow(main as HWND, SW_RESTORE);
                            SetForegroundWindow(main as HWND);
                        }
                    }
                    let _ = shared.tx.send(act);
                }
            }
        }
    }

    /// Generate a crisp 32x32 Neo-Brutalist strawberry-pink + ink-ring HICON for the Windows system tray.
    unsafe fn create_cute_tray_icon() -> HICON {
        const SIZE: i32 = 32;
        let mut bmi: BITMAPINFO = unsafe { std::mem::zeroed() };
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = SIZE;
        bmi.bmiHeader.biHeight = -SIZE; // top-down
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;

        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let hbm_color = unsafe {
            CreateDIBSection(
                std::ptr::null_mut(),
                &bmi,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            )
        };
        if hbm_color.is_null() || bits.is_null() {
            return std::ptr::null_mut();
        }

        let pixels = unsafe {
            std::slice::from_raw_parts_mut(bits as *mut u32, (SIZE * SIZE) as usize)
        };

        let cx = 15.5f32;
        let cy = 15.5f32;
        for y in 0..SIZE {
            for x in 0..SIZE {
                let dx = x as f32 - cx;
                let dy = y as f32 - cy;
                let dist = (dx * dx + dy * dy).sqrt();

                // BGRA packed u32: 0xAARRGGBB
                let px_color: u32 = if dist > 15.2 {
                    0x0000_0000 // transparent outside badge
                } else if dist > 12.6 {
                    0xFF1A_1A1A // thick Neo-Brutalist ink border
                } else {
                    // Check cute hub dots inside the berry circle
                    let d_center = dist;
                    let d_top = (dx * dx + (dy + 6.5) * (dy + 6.5)).sqrt();
                    let d_bot = (dx * dx + (dy - 6.5) * (dy - 6.5)).sqrt();
                    let d_left = ((dx + 6.5) * (dx + 6.5) + dy * dy).sqrt();
                    let d_right = ((dx - 6.5) * (dx - 6.5) + dy * dy).sqrt();
                    let on_cross = (dx.abs() < 1.2 && dy.abs() < 6.5)
                        || (dy.abs() < 1.2 && dx.abs() < 6.5);

                    if d_center < 2.6
                        || d_top < 2.2
                        || d_bot < 2.2
                        || d_left < 2.2
                        || d_right < 2.2
                        || on_cross
                    {
                        0xFF1A_1A1A // ink hub symbol
                    } else {
                        0xFFFF_8FAB // strawberry berry fill (#FF8FAB)
                    }
                };
                pixels[(y * SIZE + x) as usize] = px_color;
            }
        }

        let hbm_mask = unsafe { CreateBitmap(SIZE, SIZE, 1, 1, std::ptr::null()) };
        let ii = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask,
            hbmColor: hbm_color,
        };
        let icon = unsafe { CreateIconIndirect(&ii) };
        unsafe {
            DeleteObject(hbm_color);
            DeleteObject(hbm_mask);
        }
        icon
    }

    unsafe fn load_embedded_icon(size: i32) -> Option<HICON> {
        let hinstance = unsafe { GetModuleHandleW(std::ptr::null()) };
        // Resource ID 1 matches `1 ICON "../../../assets/app_icon.ico"` in resources/app.rc
        let res_id = 1usize as *const u16;
        let handle = unsafe {
            LoadImageW(
                hinstance,
                res_id,
                IMAGE_ICON,
                size,
                size,
                LR_DEFAULTCOLOR,
            )
        };
        if handle.is_null() {
            None
        } else {
            Some(handle as HICON)
        }
    }

    /// Apply the embedded app icon to the main Win32 window (titlebar, taskbar, Alt+Tab).
    pub fn apply_window_icon(hwnd: isize) {
        if hwnd == 0 {
            return;
        }
        unsafe {
            if let Some(big) = load_embedded_icon(48) {
                SendMessageW(hwnd as HWND, WM_SETICON, ICON_BIG as WPARAM, big as LPARAM);
            }
            if let Some(small) = load_embedded_icon(16) {
                SendMessageW(
                    hwnd as HWND,
                    WM_SETICON,
                    ICON_SMALL as WPARAM,
                    small as LPARAM,
                );
            }
        }
    }
}

#[cfg(not(windows))]
mod win_impl {
    use super::TrayCommand;
    use tokio::sync::mpsc;

    #[derive(Clone)]
    pub struct TrayHandle;

    impl TrayHandle {
        pub fn start() -> (Self, mpsc::UnboundedReceiver<TrayCommand>) {
            let (_tx, rx) = mpsc::unbounded_channel();
            (Self, rx)
        }
        pub fn set_main_hwnd(&self, _hwnd: isize) {}
        pub fn hide_main_window(&self) {}
        pub fn show_main_window(&self) {}
        pub fn shutdown(&self) {}
    }

    pub fn apply_window_icon(_hwnd: isize) {}
}

pub use win_impl::{TrayHandle, apply_window_icon};
