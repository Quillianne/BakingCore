//! Windows: a window that stays on top and follows the game's.

#![allow(unsafe_code)]

use std::time::{Duration, Instant};

use tao::{
    event_loop::EventLoop,
    platform::windows::{WindowBuilderExtWindows, WindowExtWindows},
    window::{Window, WindowBuilder},
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT},
        Graphics::Gdi::ClientToScreen,
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
                TH32CS_SNAPPROCESS,
            },
            Threading::GetCurrentProcessId,
        },
        UI::{
            Shell::{QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState},
            WindowsAndMessaging::{
                EnumWindows, GetClientRect, GetForegroundWindow, GetWindowThreadProcessId,
                HWND_TOPMOST, IsIconic, IsWindow, IsWindowVisible, SWP_NOACTIVATE, SWP_NOMOVE,
                SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow, SetWindowPos,
            },
        },
    },
    core::BOOL,
};

use crate::place::{Area, Game, Target};

/// The name is read in the system's list, without opening the process.
const PROGRAM: &str = "RocketLeague.exe";
const SEARCH_EVERY: Duration = Duration::from_secs(1);

pub fn prepare() {}

pub fn set_up<T>(_: &mut EventLoop<T>) {}

pub fn builder() -> WindowBuilder {
    super::common_builder()
        .with_decorations(false)
        .with_undecorated_shadow(false)
        .with_always_on_top(true)
        .with_focusable(false)
        .with_skip_taskbar(true)
}

pub struct Desktop {
    game: Option<HWND>,
    next_search: Instant,
}

impl Desktop {
    pub fn new() -> Self {
        Self {
            game: None,
            next_search: Instant::now(),
        }
    }

    pub fn adopt(&self, _: &Window) {}

    pub fn game(&mut self, _editing: bool) -> Game {
        let now = Instant::now();
        if self.game.is_some_and(|game| !exists(game)) {
            self.game = None;
        }
        if self.game.is_none() && now >= self.next_search {
            self.next_search = now + SEARCH_EVERY;
            self.game = find_game();
        }
        let Some(game) = self.game else {
            return Game::Missing;
        };
        let front = foreground();
        // SAFETY: takes any handle, even one that is no longer valid.
        let minimized = unsafe { IsIconic(game).as_bool() };
        if minimized || (front != game && !is_ours(front)) {
            return Game::Behind;
        }
        match area_of(game) {
            Some(area) => Game::Front {
                area,
                exclusive: is_exclusive(),
            },
            None => Game::Behind,
        }
    }

    pub fn place(&mut self, window: &Window, target: Target) {
        let area = match target {
            Target::Area(area) => area,
            Target::Screen => match window.primary_monitor() {
                Some(monitor) => Area {
                    x: monitor.position().x,
                    y: monitor.position().y,
                    width: monitor.size().width,
                    height: monitor.size().height,
                },
                None => return,
            },
        };
        let window = HWND(window.hwnd() as _);
        // Going to a screen with another scale changes the size, hence the second time.
        for _ in 0..2 {
            if area_of(window) == Some(area) {
                return;
            }
            // Our windows have no frame, so their inside is all there is.
            let (x, y) = (area.x, area.y);
            let (width, height) = (area.width as i32, area.height as i32);
            let flags = SWP_NOZORDER | SWP_NOACTIVATE;
            // SAFETY: the window is ours and lives during the call.
            if let Err(error) = unsafe { SetWindowPos(window, None, x, y, width, height, flags) } {
                eprintln!("the window cannot be placed: {error}");
                return;
            }
        }
    }

    pub fn set_visible(&self, window: &Window, visible: bool) {
        window.set_visible(visible);
    }

    /// Puts one of our windows above the others.
    pub fn raise(&self, window: &Window) {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        let window = HWND(window.hwnd() as _);
        // SAFETY: the window is ours and lives during the call.
        if let Err(error) = unsafe { SetWindowPos(window, Some(HWND_TOPMOST), 0, 0, 0, 0, flags) } {
            eprintln!("the window cannot be raised: {error}");
        }
    }

    /// Windows can change the size later, once the window is shown on a screen
    /// with another scale. The bottom of the scene would then be out of the screen.
    pub fn keep(&mut self, window: &Window, target: Target) {
        self.place(window, target);
    }

    pub fn set_editing(&mut self, window: &Window, on: bool) {
        if let Err(error) = window.set_ignore_cursor_events(!on) {
            eprintln!("clicks cannot be let through: {error}");
        }
        let had_focus = is_ours(foreground());
        window.set_focusable(on);
        if on {
            window.set_focus();
        } else if let Some(game) = self.game.filter(|_| had_focus) {
            // SAFETY: takes any handle. Windows accepts since we had the focus.
            let _ = unsafe { SetForegroundWindow(game) };
        }
    }
}

fn exists(window: HWND) -> bool {
    // SAFETY: made to be called with a handle that may be invalid.
    unsafe { IsWindow(Some(window)).as_bool() }
}

/// The window that has the user's attention. It may be invalid.
fn foreground() -> HWND {
    // SAFETY: has no condition.
    unsafe { GetForegroundWindow() }
}

fn is_ours(window: HWND) -> bool {
    // SAFETY: has no condition.
    !window.is_invalid() && process_of(window) == unsafe { GetCurrentProcessId() }
}

fn process_of(window: HWND) -> u32 {
    let mut process = 0;
    // SAFETY: writes to a variable that lives long enough.
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    process
}

/// The inside of a window, without its frame.
fn area_of(window: HWND) -> Option<Area> {
    let mut inside = RECT::default();
    let mut corner = POINT::default();
    // SAFETY: both write to variables that live long enough.
    unsafe {
        GetClientRect(window, &mut inside).ok()?;
        ClientToScreen(window, &mut corner).ok().ok()?;
    }
    (inside.right > 0 && inside.bottom > 0).then_some(Area {
        x: corner.x,
        y: corner.y,
        width: inside.right as u32,
        height: inside.bottom as u32,
    })
}

/// A program has the screen for itself, and nothing can be shown above it.
fn is_exclusive() -> bool {
    // SAFETY: has no condition.
    unsafe { SHQueryUserNotificationState() }
        .is_ok_and(|state| state == QUNS_RUNNING_D3D_FULL_SCREEN)
}

/// The largest visible window of the game: it may also open small ones.
fn find_game() -> Option<HWND> {
    let processes = processes_named(PROGRAM);
    if processes.is_empty() {
        return None;
    }
    all_windows()
        .into_iter()
        // SAFETY: takes any handle.
        .filter(|window| unsafe { IsWindowVisible(*window).as_bool() })
        .filter(|window| processes.contains(&process_of(*window)))
        .max_by_key(|window| {
            area_of(*window).map_or(0, |area| u64::from(area.width) * u64::from(area.height))
        })
}

fn all_windows() -> Vec<HWND> {
    unsafe extern "system" fn add(window: HWND, list: LPARAM) -> BOOL {
        // SAFETY: `list` is the vector given below, which outlives the call.
        unsafe { (*(list.0 as *mut Vec<HWND>)).push(window) };
        true.into()
    }
    let mut windows: Vec<HWND> = Vec::new();
    // SAFETY: `add` receives the vector while nothing else uses it.
    let _ = unsafe { EnumWindows(Some(add), LPARAM(&raw mut windows as isize)) };
    windows
}

fn processes_named(name: &str) -> Vec<u32> {
    let mut found = Vec::new();
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    // SAFETY: the list is valid until it is closed, and `entry` has its size set.
    unsafe {
        let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return found;
        };
        let mut next = Process32FirstW(list, &mut entry);
        while next.is_ok() {
            let length = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(0);
            let program = String::from_utf16_lossy(&entry.szExeFile[..length]);
            if program.eq_ignore_ascii_case(name) {
                found.push(entry.th32ProcessID);
            }
            next = Process32NextW(list, &mut entry);
        }
        let _ = CloseHandle(list);
    }
    found
}
