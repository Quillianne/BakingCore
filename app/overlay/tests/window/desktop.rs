//! The mouse, the keyboard and the colours of the screen.

#[cfg(target_os = "linux")]
pub use linux::Desktop;
#[cfg(windows)]
pub use windows::Desktop;

#[cfg(target_os = "linux")]
mod linux {
    use std::{thread::sleep, time::Duration};

    use x11rb::{
        connection::Connection,
        protocol::{
            xproto::{ConnectionExt as _, ImageFormat, Window},
            xtest::ConnectionExt as _,
        },
        rust_connection::RustConnection,
    };

    const KEY_PRESS: u8 = 2;
    const KEY_RELEASE: u8 = 3;
    const BUTTON_PRESS: u8 = 4;
    const BUTTON_RELEASE: u8 = 5;
    const MOTION: u8 = 6;
    /// Where the keys are on every PC keyboard.
    const ESCAPE: u8 = 9;
    const CONTROL: u8 = 37;
    const SHIFT: u8 = 50;
    const O: u8 = 32;

    pub struct Desktop {
        connection: RustConnection,
        root: Window,
    }

    impl Desktop {
        pub fn new() -> Self {
            let (connection, screen) = x11rb::connect(None).expect("there is an X11 screen");
            let root = connection.setup().roots[screen].root;
            Self { connection, root }
        }

        fn send(&self, kind: u8, detail: u8, x: i32, y: i32) {
            self.connection
                .xtest_fake_input(kind, detail, 0, self.root, x as i16, y as i16, 0)
                .unwrap()
                .check()
                .unwrap();
            sleep(Duration::from_millis(30));
        }

        pub fn click(&self, x: i32, y: i32) {
            self.send(MOTION, 0, x, y);
            self.send(BUTTON_PRESS, 1, 0, 0);
            self.send(BUTTON_RELEASE, 1, 0, 0);
        }

        pub fn press_shortcut(&self) {
            for key in [CONTROL, SHIFT, O] {
                self.send(KEY_PRESS, key, 0, 0);
            }
            for key in [O, SHIFT, CONTROL] {
                self.send(KEY_RELEASE, key, 0, 0);
            }
        }

        pub fn press_escape(&self) {
            self.send(KEY_PRESS, ESCAPE, 0, 0);
            self.send(KEY_RELEASE, ESCAPE, 0, 0);
        }

        pub fn color(&self, x: i32, y: i32) -> [u8; 3] {
            let image = self
                .connection
                .get_image(
                    ImageFormat::Z_PIXMAP,
                    self.root,
                    x as i16,
                    y as i16,
                    1,
                    1,
                    u32::MAX,
                )
                .unwrap()
                .reply()
                .unwrap();
            [image.data[2], image.data[1], image.data[0]]
        }
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod windows {
    use std::{
        thread::sleep,
        time::{Duration, Instant},
    };

    use windows::Win32::{
        Foundation::{HWND, RECT},
        Graphics::Gdi::{GetDC, GetPixel, ReleaseDC},
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            Input::KeyboardAndMouse::{
                INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP,
                MOUSE_EVENT_FLAGS, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEINPUT, SendInput,
                VIRTUAL_KEY, VK_CONTROL, VK_ESCAPE, VK_O, VK_SHIFT,
            },
            WindowsAndMessaging::{
                FindWindowW, GetWindowRect, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SetCursorPos,
                SetWindowPos,
            },
        },
    };
    use windows::core::w;

    pub struct Desktop;

    impl Desktop {
        pub fn new() -> Self {
            // SAFETY: called before anything looks at the screen.
            let _ = unsafe {
                SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
            };
            Self
        }

        fn send(&self, kind: INPUT) {
            // SAFETY: the size is the one of the structure.
            let sent = unsafe { SendInput(&[kind], size_of::<INPUT>() as i32) };
            assert_eq!(sent, 1, "Windows refuses the input");
            sleep(Duration::from_millis(30));
        }

        fn mouse(&self, flags: MOUSE_EVENT_FLAGS) {
            self.send(INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dwFlags: flags,
                        ..Default::default()
                    },
                },
            });
        }

        fn key(&self, key: VIRTUAL_KEY, down: bool) {
            self.send(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: key,
                        dwFlags: if down {
                            Default::default()
                        } else {
                            KEYEVENTF_KEYUP
                        },
                        ..Default::default()
                    },
                },
            });
        }

        pub fn click(&self, x: i32, y: i32) {
            // SAFETY: has no condition.
            unsafe { SetCursorPos(x, y) }.unwrap();
            sleep(Duration::from_millis(30));
            self.mouse(MOUSEEVENTF_LEFTDOWN);
            self.mouse(MOUSEEVENTF_LEFTUP);
        }

        pub fn press_shortcut(&self) {
            for key in [VK_CONTROL, VK_SHIFT, VK_O] {
                self.key(key, true);
            }
            for key in [VK_O, VK_SHIFT, VK_CONTROL] {
                self.key(key, false);
            }
        }

        pub fn press_escape(&self) {
            self.key(VK_ESCAPE, true);
            self.key(VK_ESCAPE, false);
        }

        /// Makes the window of the scene larger, and waits until it is as before.
        pub fn enlarge_overlay(&self, patience: Duration) {
            // SAFETY: only reads the names given here.
            let window = unsafe { FindWindowW(None, w!("BakingCore overlay")) }.unwrap();
            let before = area_of(window);
            let width = (before.right - before.left) * 5 / 4;
            let height = (before.bottom - before.top) * 5 / 4;
            let flags = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
            // SAFETY: takes any handle.
            unsafe { SetWindowPos(window, None, 0, 0, width, height, flags) }.unwrap();
            let start = Instant::now();
            while area_of(window) != before {
                assert!(start.elapsed() < patience, "the window stays too large");
                sleep(Duration::from_millis(50));
            }
        }

        pub fn color(&self, x: i32, y: i32) -> [u8; 3] {
            // SAFETY: the screen is released right after.
            let color = unsafe {
                let screen = GetDC(None);
                let color = GetPixel(screen, x, y).0;
                ReleaseDC(None, screen);
                color
            };
            [color as u8, (color >> 8) as u8, (color >> 16) as u8]
        }
    }

    fn area_of(window: HWND) -> RECT {
        let mut area = RECT::default();
        // SAFETY: writes to a variable that lives long enough.
        unsafe { GetWindowRect(window, &mut area) }.unwrap();
        area
    }
}
