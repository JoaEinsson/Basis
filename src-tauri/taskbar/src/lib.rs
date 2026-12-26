//! Windows-only boundary for the single Basis window. All COM objects and
//! subclass state stay on the window thread. No borrowed pointers in messages.
#![cfg(windows)]
#![deny(unsafe_op_in_unsafe_fn)]

use std::cell::RefCell;
use windows::{
    core::{w, Result},
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
};

#[derive(Clone, Copy)]
pub enum Action {
    Previous,
    Toggle,
    Next,
}
struct Bar {
    hwnd: HWND,
    created: u32,
    send: Box<dyn Fn(Action)>,
    state: Option<(bool, bool)>,
    added: bool,
}
thread_local! { static BAR: RefCell<Option<Bar>> = const { RefCell::new(None) }; }

pub fn install(hwnd: HWND, send: impl Fn(Action) + 'static) -> Result<()> {
    // SAFETY: static message string, no pointer data passed to the subclass.
    let created = unsafe { RegisterWindowMessageW(w!("TaskbarButtonCreated")) };
    if created == 0 {
        return Err(windows::core::Error::from_win32());
    }
    unsafe { SetWindowSubclass(hwnd, Some(subclass), 1, 0).ok()? };
    BAR.with(|b| {
        *b.borrow_mut() = Some(Bar {
            hwnd,
            created,
            send: Box::new(send),
            state: None,
            added: false,
        })
    });
    update(false, false);
    Ok(())
}

pub fn update(available: bool, playing: bool) {
    let target = BAR.with(|b| {
        let mut b = b.borrow_mut();
        let bar = b.as_mut()?;
        if bar.added && bar.state == Some((available, playing)) {
            return None;
        }
        bar.state = Some((available, playing));
        Some((bar.hwnd, bar.added))
    });
    if let Some((hwnd, added)) = target {
        // COM calls can dispatch messages, so no RefCell guard crosses them.
        let result = draw(hwnd, added, available, playing);
        BAR.with(|b| {
            if let Some(bar) = b.borrow_mut().as_mut() {
                bar.added = result.is_ok()
            }
        });
        if let Err(e) = result {
            eprintln!("Taskbar controls unavailable: {e}")
        }
    }
}

unsafe extern "system" fn subclass(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    let mut consumed = false;
    let mut refresh = None;
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        BAR.with(|b| {
            let Ok(mut slot) = b.try_borrow_mut() else {
                return;
            };
            let Some(bar) = slot.as_mut() else { return };
            if hwnd != bar.hwnd {
                return;
            }
            if msg == WM_NCDESTROY {
                // SAFETY: remove exactly this registration before destruction.
                unsafe {
                    let _ = RemoveWindowSubclass(hwnd, Some(subclass), id);
                }
                *slot = None;
            } else if msg == bar.created {
                bar.added = false;
                refresh = bar.state;
            } else if msg == WM_COMMAND && (wp.0 >> 16) as u32 == THBN_CLICKED {
                let action = match wp.0 & 0xffff {
                    1 => Action::Previous,
                    2 => Action::Toggle,
                    3 => Action::Next,
                    _ => return,
                };
                consumed = true;
                (bar.send)(action);
            }
        });
        if let Some((available, playing)) = refresh {
            update(available, playing)
        }
    }));
    if consumed {
        return LRESULT(0);
    }
    // SAFETY: forward untouched parameters on the original callback stack.
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

struct Icon(HICON);
impl Drop for Icon {
    fn drop(&mut self) {
        // SAFETY: each successful CreateIcon transfers one owned handle.
        unsafe {
            let _ = DestroyIcon(self.0);
        }
    }
}
fn icon(id: u32, playing: bool) -> Result<Icon> {
    let mut pixels = [0u32; 16 * 16];
    for y in 2..14usize {
        for x in 1..15usize {
            let u = if id == 1 { 15 - x } else { x };
            let distance = (2 * y as i32 - 15).unsigned_abs() as usize;
            let ink = if id == 2 && playing {
                (3..7).contains(&x) || (9..13).contains(&x)
            } else if id == 2 {
                u >= 4 && u + distance <= 15
            } else {
                (2..=4).contains(&u) || (u >= 5 && 5 * distance + 7 * u <= 100)
            };
            if ink {
                pixels[y * 16 + x] = 0xff31c5b6;
            }
        }
    }
    // SAFETY: 16 rows of a word-aligned 1-bit mask and 16x16 BGRA pixels.
    unsafe {
        CreateIcon(
            None,
            16,
            16,
            1,
            32,
            [0u8; 32].as_ptr(),
            pixels.as_ptr().cast(),
        )
        .map(Icon)
    }
}

fn draw(hwnd: HWND, added: bool, available: bool, playing: bool) -> Result<()> {
    let icons = [icon(1, playing)?, icon(2, playing)?, icon(3, playing)?];
    let labels = ["Previous", if playing { "Pause" } else { "Play" }, "Next"];
    let buttons: [THUMBBUTTON; 3] = std::array::from_fn(|i| {
        let mut button = THUMBBUTTON {
            dwMask: THB_ICON | THB_FLAGS | THB_TOOLTIP,
            iId: i as u32 + 1,
            hIcon: icons[i].0,
            dwFlags: if available {
                THBF_ENABLED
            } else {
                THBF_DISABLED
            },
            ..Default::default()
        };
        for (dst, c) in button.szTip.iter_mut().zip(labels[i].encode_utf16()) {
            *dst = c
        }
        button
    });
    // SAFETY: Tauri initializes COM on this thread. The shell copies the icons
    // synchronously, and the slice and its handles live through both calls.
    unsafe {
        let list: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)?;
        list.HrInit()?;
        if added {
            list.ThumbBarUpdateButtons(hwnd, &buttons)
        } else {
            list.ThumbBarAddButtons(hwnd, &buttons)
                .or_else(|_| list.ThumbBarUpdateButtons(hwnd, &buttons))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};

    #[test]
    fn native_thumbnail_messages_dispatch_once_and_cleanup() {
        let (tx, rx) = std::sync::mpsc::channel();
        // SAFETY: create and destroy our own hidden top-level window on this
        // thread. Only synthetic commands targeting this window are sent.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("STATIC"),
                w!("Basis test"),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                200,
                200,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            install(hwnd, move |a| {
                let _ = tx.send(a);
            })
            .unwrap();
            update(true, true);
            for id in [1, 2, 3, 99] {
                SendMessageW(
                    hwnd,
                    WM_COMMAND,
                    Some(WPARAM(((THBN_CLICKED as usize) << 16) | id)),
                    None,
                );
            }
            SendMessageW(hwnd, WM_COMMAND, Some(WPARAM(2)), None);
            assert!(matches!(rx.try_recv(), Ok(Action::Previous)));
            assert!(matches!(rx.try_recv(), Ok(Action::Toggle)));
            assert!(matches!(rx.try_recv(), Ok(Action::Next)));
            assert!(rx.try_recv().is_err());
            DestroyWindow(hwnd).unwrap();
            assert!(BAR.with(|b| b.borrow().is_none()));
            CoUninitialize();
        }
    }
}
