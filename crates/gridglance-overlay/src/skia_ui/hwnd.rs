//! Native Win32 layered HWNDs for Skia overlay panels.

use crate::win_click;

#[cfg(windows)]
use std::sync::atomic::{AtomicI32, AtomicIsize, Ordering};
#[cfg(windows)]
use std::sync::{Mutex, Once};

#[derive(Clone, Debug)]
pub struct PanelHwnd {
    pub hwnd: isize,
}

#[cfg(windows)]
static REGISTER: Once = Once::new();

/// Accumulated WM_MOUSEWHEEL delta (WHEEL_DELTA units) while Ctrl is held.
#[cfg(windows)]
static CTRL_WHEEL_ACCUM: AtomicI32 = AtomicI32::new(0);

/// Standings HWND. Only that panel is hit-testable; `0` means it is not open.
#[cfg(windows)]
static STANDINGS_HWND: AtomicIsize = AtomicIsize::new(0);
/// Button-down client point for the Standings window, cleared on release.
#[cfg(windows)]
static STANDINGS_PRESS: Mutex<Option<(i32, i32)>> = Mutex::new(None);
/// Client Y of the last Standings click. `i32::MIN` means none is waiting.
#[cfg(windows)]
static STANDINGS_CLICK_Y: AtomicI32 = AtomicI32::new(i32::MIN);

#[cfg(windows)]
const CLICK_SLOP_PX: i32 = 6;

#[cfg(windows)]
const CLASS_NAME: &str = "GridGlanceSkiaPanel";

#[cfg(windows)]
unsafe extern "system" fn wnd_proc(
    hwnd: windows::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyState, ReleaseCapture, SetCapture, VK_CONTROL,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        DefWindowProcW, HTTRANSPARENT, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEWHEEL, WM_NCHITTEST,
    };
    // Default: never activate; click-through is controlled via WS_EX_TRANSPARENT.
    if msg == WM_NCHITTEST {
        // When not transparent, allow client hits for edit drag (host polls cursor).
        return windows::Win32::Foundation::LRESULT(1); // HTCLIENT
    }
    if (msg == WM_LBUTTONDOWN || msg == WM_LBUTTONUP) && is_standings_hwnd(hwnd) {
        let (x, y) = lparam_xy(lparam);
        let mut press = STANDINGS_PRESS.lock().unwrap_or_else(|e| e.into_inner());
        if msg == WM_LBUTTONDOWN {
            *press = Some((x, y));
            drop(press);
            let _ = SetCapture(hwnd);
        } else {
            let origin = press.take();
            drop(press);
            let _ = ReleaseCapture();
            if let Some((px, py)) = origin {
                if (x - px).abs() <= CLICK_SLOP_PX && (y - py).abs() <= CLICK_SLOP_PX {
                    STANDINGS_CLICK_Y.store(y, Ordering::Relaxed);
                }
            }
        }
        return windows::Win32::Foundation::LRESULT(0);
    }
    if msg == WM_MOUSEWHEEL {
        // Ctrl+wheel → pit-edit zoom (consumed so the page behind doesn't scroll).
        let ctrl_down = GetKeyState(VK_CONTROL.0 as i32) < 0;
        if ctrl_down {
            let delta = ((wparam.0 >> 16) as i16) as i32;
            CTRL_WHEEL_ACCUM.fetch_add(delta, Ordering::Relaxed);
            return windows::Win32::Foundation::LRESULT(0);
        }
    }
    let _ = (wparam, HTTRANSPARENT);
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

/// Take and clear accumulated Ctrl+wheel delta (WHEEL_DELTA units; typically ±120).
#[cfg(windows)]
pub fn take_ctrl_wheel_delta() -> i32 {
    CTRL_WHEEL_ACCUM.swap(0, Ordering::Relaxed)
}

#[cfg(not(windows))]
pub fn take_ctrl_wheel_delta() -> i32 {
    0
}

/// Standings stays hit-testable so a row click can change the iRacing camera.
/// Every other panel keeps the caller's click-through flag.
pub fn panel_click_through(key: &str, passthrough: bool) -> bool {
    key != "standings" && passthrough
}

/// Take the client Y of a Standings click (pointer barely moved). `None` if none.
#[cfg(windows)]
pub fn take_standings_click_y() -> Option<i32> {
    let y = STANDINGS_CLICK_Y.swap(i32::MIN, Ordering::Relaxed);
    if y == i32::MIN {
        None
    } else {
        Some(y)
    }
}

#[cfg(not(windows))]
pub fn take_standings_click_y() -> Option<i32> {
    None
}

#[cfg(windows)]
fn is_standings_hwnd(hwnd: windows::Win32::Foundation::HWND) -> bool {
    let standings = STANDINGS_HWND.load(Ordering::Relaxed);
    standings != 0 && standings == hwnd.0 as isize
}

#[cfg(windows)]
fn lparam_xy(lp: windows::Win32::Foundation::LPARAM) -> (i32, i32) {
    let packed = lp.0 as u32;
    let x = packed as i16 as i32;
    let y = (packed >> 16) as i16 as i32;
    (x, y)
}

#[cfg(windows)]
fn ensure_class() {
    REGISTER.call_once(|| {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Graphics::Gdi::{GetStockObject, BLACK_BRUSH, HBRUSH};
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows::Win32::UI::WindowsAndMessaging::{
            LoadCursorW, RegisterClassExW, CS_HREDRAW, CS_VREDRAW, IDC_ARROW, WNDCLASSEXW,
        };

        unsafe {
            let hinstance = GetModuleHandleW(None).unwrap_or_default();
            let class: Vec<u16> = OsStr::new(CLASS_NAME)
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance.into(),
                hIcon: Default::default(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
                lpszMenuName: PCWSTR::null(),
                lpszClassName: PCWSTR(class.as_ptr()),
                hIconSm: Default::default(),
            };
            let _ = RegisterClassExW(&wc);
        }
    });
}

#[cfg(windows)]
pub fn create_panel(key: &str, x: i32, y: i32, w: i32, h: i32) -> Option<PanelHwnd> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW,
        SW_SHOWNOACTIVATE, WINDOW_EX_STYLE, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        WS_EX_TOPMOST, WS_POPUP,
    };

    ensure_class();
    let title = win_click::panel_title(key);
    let class: Vec<u16> = OsStr::new(CLASS_NAME)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let title_w: Vec<u16> = OsStr::new(&title)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let hinstance = GetModuleHandleW(None).ok()?;
        let ex = WINDOW_EX_STYLE(
            WS_EX_LAYERED.0 | WS_EX_TOPMOST.0 | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0,
        );
        let hwnd = CreateWindowExW(
            ex,
            PCWSTR(class.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            WS_POPUP,
            x,
            y,
            w.max(1),
            h.max(1),
            None,
            None,
            Some(hinstance.into()),
            None,
        )
        .ok()?;
        if hwnd == HWND::default() || hwnd.0.is_null() {
            return None;
        }
        if key == "standings" {
            STANDINGS_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
        }
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            x,
            y,
            w.max(1),
            h.max(1),
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        crate::layered::ensure_layered(hwnd.0 as isize);
        Some(PanelHwnd {
            hwnd: hwnd.0 as isize,
        })
    }
}

#[cfg(not(windows))]
pub fn create_panel(_key: &str, _x: i32, _y: i32, _w: i32, _h: i32) -> Option<PanelHwnd> {
    Some(PanelHwnd { hwnd: 0 })
}

#[cfg(windows)]
pub fn set_bounds(hwnd: isize, x: i32, y: i32, w: i32, h: i32) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOCOPYBITS,
    };
    unsafe {
        let _ = SetWindowPos(
            HWND(hwnd as *mut _),
            Some(HWND_TOPMOST),
            x,
            y,
            w.max(1),
            h.max(1),
            SWP_NOACTIVATE | SWP_NOCOPYBITS,
        );
    }
}

#[cfg(not(windows))]
pub fn set_bounds(_hwnd: isize, _x: i32, _y: i32, _w: i32, _h: i32) {}

#[cfg(windows)]
pub fn destroy(hwnd: isize) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;
    if STANDINGS_HWND.load(Ordering::Relaxed) == hwnd {
        STANDINGS_HWND.store(0, Ordering::Relaxed);
        *STANDINGS_PRESS.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    unsafe {
        let _ = DestroyWindow(HWND(hwnd as *mut _));
    }
}

#[cfg(not(windows))]
pub fn destroy(_hwnd: isize) {}

pub fn set_click_through(hwnd: isize, enabled: bool) {
    win_click::set_click_through(hwnd, enabled);
}

#[cfg(windows)]
pub fn cursor_pos() -> Option<(i32, i32)> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    unsafe {
        let mut pt = POINT::default();
        GetCursorPos(&mut pt).ok()?;
        Some((pt.x, pt.y))
    }
}

#[cfg(not(windows))]
pub fn cursor_pos() -> Option<(i32, i32)> {
    None
}

#[cfg(windows)]
fn key_down(vk: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    unsafe { GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000 != 0 }
}

#[cfg(windows)]
pub fn left_button_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_LBUTTON;
    key_down(VK_LBUTTON)
}

#[cfg(not(windows))]
pub fn left_button_down() -> bool {
    false
}

#[cfg(windows)]
pub fn middle_button_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_MBUTTON;
    key_down(VK_MBUTTON)
}

#[cfg(not(windows))]
pub fn middle_button_down() -> bool {
    false
}

#[cfg(windows)]
pub fn right_button_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_RBUTTON;
    key_down(VK_RBUTTON)
}

#[cfg(not(windows))]
pub fn right_button_down() -> bool {
    false
}

#[cfg(windows)]
pub fn shift_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_SHIFT;
    key_down(VK_SHIFT)
}

#[cfg(not(windows))]
pub fn shift_down() -> bool {
    false
}

/// Screen rect `(x, y, w, h)` of a table panel, if it is on screen.
pub type TableRect = (i32, i32, i32, i32);

#[cfg(windows)]
struct TableWheel {
    standings: Option<TableRect>,
    relative: Option<TableRect>,
    standings_delta: i32,
    relative_delta: i32,
}

#[cfg(windows)]
static TABLE_WHEEL: std::sync::Mutex<TableWheel> = std::sync::Mutex::new(TableWheel {
    standings: None,
    relative: None,
    standings_delta: 0,
    relative_delta: 0,
});

#[cfg(windows)]
static TABLE_WHEEL_HOOK: std::sync::Once = std::sync::Once::new();

#[cfg(windows)]
fn rect_contains(r: TableRect, x: i32, y: i32) -> bool {
    x >= r.0 && y >= r.1 && x < r.0.saturating_add(r.2) && y < r.1.saturating_add(r.3)
}

#[cfg(windows)]
unsafe extern "system" fn table_wheel_hook(
    code: i32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::Foundation::LRESULT;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL};
    use windows::Win32::UI::WindowsAndMessaging::{CallNextHookEx, MSLLHOOKSTRUCT, WM_MOUSEWHEEL};
    if code < 0 {
        return CallNextHookEx(None, code, wparam, lparam);
    }
    if wparam.0 as u32 == WM_MOUSEWHEEL && lparam.0 != 0 {
        let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
        let delta = ((info.mouseData >> 16) as u16) as i16 as i32;
        let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
        if !ctrl && delta != 0 {
            let x = info.pt.x;
            let y = info.pt.y;
            if let Ok(mut wheel) = TABLE_WHEEL.lock() {
                let on_standings = wheel.standings.is_some_and(|r| rect_contains(r, x, y));
                let on_relative = wheel.relative.is_some_and(|r| rect_contains(r, x, y));
                if on_standings || on_relative {
                    if on_standings {
                        wheel.standings_delta += delta;
                    } else {
                        wheel.relative_delta += delta;
                    }
                    return LRESULT(1);
                }
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

#[cfg(windows)]
fn ensure_table_wheel_hook() {
    TABLE_WHEEL_HOOK.call_once(|| {
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows::Win32::UI::WindowsAndMessaging::{SetWindowsHookExW, WH_MOUSE_LL};
        unsafe {
            let module = GetModuleHandleW(None)
                .ok()
                .map(|handle| windows::Win32::Foundation::HINSTANCE(handle.0));
            if let Ok(hook) = SetWindowsHookExW(WH_MOUSE_LL, Some(table_wheel_hook), module, 0) {
                // Keep the hook for the process lifetime.
                let _ = hook;
            }
        }
    });
}

/// Publish the on-screen rects the wheel hook should capture. `None` disables
/// that table so the wheel falls through to the sim.
pub fn set_table_wheel_rects(standings: Option<TableRect>, relative: Option<TableRect>) {
    #[cfg(windows)]
    {
        ensure_table_wheel_hook();
        if let Ok(mut wheel) = TABLE_WHEEL.lock() {
            wheel.standings = standings;
            wheel.relative = relative;
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (standings, relative);
    }
}

/// Take wheel notches (positive = wheel up) captured over Standings and Relative.
pub fn take_table_wheel_rows() -> (i32, i32) {
    #[cfg(windows)]
    {
        ensure_table_wheel_hook();
        let Ok(mut wheel) = TABLE_WHEEL.lock() else {
            return (0, 0);
        };
        let standings = wheel.standings_delta / 120;
        let relative = wheel.relative_delta / 120;
        wheel.standings_delta -= standings * 120;
        wheel.relative_delta -= relative * 120;
        (standings, relative)
    }
    #[cfg(not(windows))]
    {
        (0, 0)
    }
}
