//! Drive the already-running HoloMahjong client's own matchmaking and result
//! UI with synthetic mouse clicks.
//!
//! Full-auto does not book tickets through the platform API or touch the
//! client's code: the client's own Rank Match screen starts and cancels
//! matchmaking, shows the cancellation dialog, and transitions into battle.
//! This module supplies fixed client-relative click coordinates derived from
//! the shipped UI prefabs (1920x1080 canvas, scaled to the client area):
//!
//! - Home -> Rank Match button,
//! - Rank Match room tabs and 4-player mode cards,
//! - the score screen's OK / rewards screen's rightmost End button,
//! - the matchmaking-failed dialog's positive button,
//! - the searching overlay's cancel `X`.

use crate::config::{HoloRoom, RiichiGameType};
use anyhow::Result;

/// Home screen `ランクマッチ` button center.
const HOME_RANK_MATCH: (f64, f64) = (0.11, 0.74);

/// `RankMatchLobbyWindow` footer room-tab row (centered 280px cells) and
/// top row of 4-player mode cards in its 2x2 grid.
const ROOM_TAB_Y: f64 = 948.0 / 1080.0;
const MODE_CARD_Y: f64 = 418.0 / 1080.0;

/// `JiejuResultView`: both the score screen's right-aligned OK/Next button and
/// the rewards screen's rightmost End button occupy this same slot.
const RESULT_RIGHT_BUTTON: (f64, f64) =
    ((1840.0 - 190.0) / 1920.0, (1080.0 - 40.0 - 45.0) / 1080.0);

/// `CommonDialog_S` positive button: centered at the bottom of a 1500x620
/// dialog (the matchmaking-failed dialog).
const DIALOG_POSITIVE: (f64, f64) = (0.5, 753.0 / 1080.0);

/// `MatchingReserveOverlayWindow` close button: the 400x154 expanded content
/// panel sits 130px above the SafeArea bottom (y=50), and its LayoutArea puts
/// the 37.8x40 close button at (775+341.0976, 294) in the 1920x1080 canvas.
const QUEUE_CANCEL: (f64, f64) = (1116.0976 / 1920.0, 786.0 / 1080.0);

/// Normalized client-area centre of a room tab in the Rank Match footer.
pub fn room_tab_point(room: HoloRoom) -> (f64, f64) {
    let logical_x = match room {
        HoloRoom::Bronze => 320.0,
        HoloRoom::Silver => 640.0,
        HoloRoom::Gold => 960.0,
        HoloRoom::Platinum => 1280.0,
        HoloRoom::Radiant => 1600.0,
    };
    (logical_x / 1920.0, ROOM_TAB_Y)
}

/// Normalized client-area centre of a 4-player mode card in the Rank Match
/// window's grid: top-left is East only, top-right is Hanchan.
pub fn mode_card_point(game_type: RiichiGameType) -> (f64, f64) {
    let logical_x = match game_type {
        RiichiGameType::EastOnly => 1086.0,
        RiichiGameType::Hanchan => 1546.0,
    };
    (logical_x / 1920.0, MODE_CARD_Y)
}

pub fn home_rank_match_point() -> (f64, f64) {
    HOME_RANK_MATCH
}

pub fn result_right_button_point() -> (f64, f64) {
    RESULT_RIGHT_BUTTON
}

pub fn dialog_positive_point() -> (f64, f64) {
    DIALOG_POSITIVE
}

pub fn queue_cancel_point() -> (f64, f64) {
    QUEUE_CANCEL
}

#[cfg(not(windows))]
pub fn is_running() -> bool {
    false
}

#[cfg(windows)]
pub fn is_running() -> bool {
    windows_impl::find_holo_process().is_some()
}

#[cfg(not(windows))]
fn click_point(_frac_x: f64, _frac_y: f64) -> Result<bool> {
    Ok(false)
}

#[cfg(windows)]
fn click_point(frac_x: f64, frac_y: f64) -> Result<bool> {
    windows_impl::click_client(frac_x, frac_y)
}

/// Click the Home screen's Rank Match button. Returns `Ok(false)` when the
/// client is not running.
pub fn click_home_rank_match() -> Result<bool> {
    click_point(HOME_RANK_MATCH.0, HOME_RANK_MATCH.1)
}

/// Select a room tab on the Rank Match screen.
pub fn click_rank_room(room: HoloRoom) -> Result<bool> {
    let (x, y) = room_tab_point(room);
    click_point(x, y)
}

/// Click the configured 4-player mode card to start matchmaking.
pub fn click_rank_mode(game_type: RiichiGameType) -> Result<bool> {
    let (x, y) = mode_card_point(game_type);
    click_point(x, y)
}

/// Click the score screen's OK/Next button.
pub fn click_result_next() -> Result<bool> {
    let (x, y) = RESULT_RIGHT_BUTTON;
    click_point(x, y)
}

/// Click the rewards screen's rightmost End button (return to lobby).
pub fn click_result_end() -> Result<bool> {
    let (x, y) = RESULT_RIGHT_BUTTON;
    click_point(x, y)
}

/// Dismiss the matchmaking-failed / canceled dialog with its positive button.
pub fn click_dialog_positive() -> Result<bool> {
    let (x, y) = DIALOG_POSITIVE;
    click_point(x, y)
}

/// Cancel the client's active matchmaking from the searching overlay.
pub fn click_queue_cancel() -> Result<bool> {
    let (x, y) = QUEUE_CANCEL;
    click_point(x, y)
}

#[cfg(windows)]
mod windows_impl {
    use anyhow::{anyhow, bail, Result};

    const SW_RESTORE: i32 = 9;
    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_NOMOVE: u32 = 0x0002;
    const SWP_SHOWWINDOW: u32 = 0x0040;
    const MOUSEEVENTF_LEFTDOWN: u32 = 0x0002;
    const MOUSEEVENTF_LEFTUP: u32 = 0x0004;

    type EnumWindowsProc = unsafe extern "system" fn(isize, isize) -> i32;

    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(lpEnumFunc: EnumWindowsProc, lParam: isize) -> i32;
        fn GetWindowThreadProcessId(hWnd: isize, lpdwProcessId: *mut u32) -> u32;
        fn IsWindowVisible(hWnd: isize) -> i32;
        fn GetClassNameW(hWnd: isize, lpClassName: *mut u16, nMaxCount: i32) -> i32;
        fn GetWindowTextLengthW(hWnd: isize) -> i32;
        fn GetClientRect(hWnd: isize, lpRect: *mut Rect) -> i32;
        fn ClientToScreen(hWnd: isize, lpPoint: *mut Point) -> i32;
        fn IsIconic(hWnd: isize) -> i32;
        fn ShowWindow(hWnd: isize, nCmdShow: i32) -> i32;
        fn SetWindowPos(
            hWnd: isize,
            hWndInsertAfter: isize,
            X: i32,
            Y: i32,
            cx: i32,
            cy: i32,
            uFlags: u32,
        ) -> i32;
        fn SetForegroundWindow(hWnd: isize) -> i32;
        fn GetCursorPos(lpPoint: *mut Point) -> i32;
        fn SetCursorPos(X: i32, Y: i32) -> i32;
        fn mouse_event(dwFlags: u32, dx: u32, dy: u32, dwData: u32, dwExtraInfo: usize);
    }

    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    struct WindowSearch {
        pid: u32,
        unity_window: isize,
        fallback: isize,
    }

    unsafe extern "system" fn find_window_proc(hwnd: isize, lparam: isize) -> i32 {
        let search = &mut *(lparam as *mut WindowSearch);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != search.pid || IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        let mut class = [0u16; 64];
        let n = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
        let class = String::from_utf16_lossy(&class[..n.min(class.len())]);
        if class.to_ascii_lowercase().contains("unity") {
            search.unity_window = hwnd;
            return 0;
        }
        if search.fallback == 0 && GetWindowTextLengthW(hwnd) > 0 {
            search.fallback = hwnd;
        }
        1
    }

    pub fn find_holo_process() -> Option<u32> {
        let system = sysinfo::System::new_all();
        let names = ["HoloMahjong.exe", "HoloMahjong"];
        system
            .processes()
            .values()
            .find(|p| {
                let name = p.name().to_string_lossy();
                names.iter().any(|want| name.eq_ignore_ascii_case(want))
            })
            .map(|p| p.pid().as_u32())
    }

    fn find_game_window(pid: u32) -> Option<isize> {
        let mut search = WindowSearch {
            pid,
            unity_window: 0,
            fallback: 0,
        };
        unsafe {
            EnumWindows(find_window_proc, &mut search as *mut _ as isize);
        }
        if search.unity_window != 0 {
            Some(search.unity_window)
        } else if search.fallback != 0 {
            Some(search.fallback)
        } else {
            None
        }
    }

    pub fn click_client(frac_x: f64, frac_y: f64) -> Result<bool> {
        let Some(pid) = find_holo_process() else {
            return Ok(false);
        };
        let hwnd = find_game_window(pid).ok_or_else(|| {
            anyhow!("HoloMahjong is running (pid {pid}) but its game window was not found")
        })?;
        unsafe {
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            }
            SetWindowPos(
                hwnd,
                0,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );
            SetForegroundWindow(hwnd);

            let mut rect = Rect {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            if GetClientRect(hwnd, &mut rect) == 0 {
                bail!("could not measure the HoloMahjong window");
            }
            let mut origin = Point {
                x: rect.left,
                y: rect.top,
            };
            if ClientToScreen(hwnd, &mut origin) == 0 {
                bail!("could not locate the HoloMahjong window");
            }
            let width = (rect.right - rect.left) as f64;
            let height = (rect.bottom - rect.top) as f64;
            let x = origin.x + (width * frac_x).round() as i32;
            let y = origin.y + (height * frac_y).round() as i32;
            let mut saved = Point { x: 0, y: 0 };
            let had_saved = GetCursorPos(&mut saved) != 0;
            SetCursorPos(x, y);
            std::thread::sleep(std::time::Duration::from_millis(80));
            mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0);
            std::thread::sleep(std::time::Duration::from_millis(60));
            mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0);
            std::thread::sleep(std::time::Duration::from_millis(30));
            if had_saved {
                SetCursorPos(saved.x, saved.y);
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn room_tabs_run_left_to_right_in_rank_order() {
        let xs: Vec<f64> = [
            HoloRoom::Bronze,
            HoloRoom::Silver,
            HoloRoom::Gold,
            HoloRoom::Platinum,
            HoloRoom::Radiant,
        ]
        .into_iter()
        .map(|room| room_tab_point(room).0)
        .collect();
        assert!(xs.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(room_tab_point(HoloRoom::Gold).0, 0.5);
    }

    #[test]
    fn four_player_mode_cards_are_top_left_east_and_top_right_hanchan() {
        let (east_x, east_y) = mode_card_point(RiichiGameType::EastOnly);
        let (hanchan_x, hanchan_y) = mode_card_point(RiichiGameType::Hanchan);
        assert!(east_x < hanchan_x);
        assert_eq!(east_y, hanchan_y);
        assert!(east_x > 0.5 && hanchan_x > east_x);
    }

    #[test]
    fn result_and_dialog_points_are_inside_the_client_area() {
        for (x, y) in [
            home_rank_match_point(),
            result_right_button_point(),
            dialog_positive_point(),
            queue_cancel_point(),
        ] {
            assert!((0.0..1.0).contains(&x), "x={x}");
            assert!((0.0..1.0).contains(&y), "y={y}");
        }
        assert_eq!(
            result_right_button_point(),
            (1650.0 / 1920.0, 995.0 / 1080.0)
        );
    }
}
