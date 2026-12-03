use eframe::egui::{Context, Rect, pos2};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::cell::RefCell;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::{
        Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute},
        Gdi::ScreenToClient,
    },
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            DefWindowProcW, GetClientRect, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION,
            HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, IsZoomed, WM_NCDESTROY, WM_NCHITTEST,
            WM_NCLBUTTONDOWN,
        },
    },
};

struct HitAreas {
    bar: Rect,
    controls: Vec<Rect>,
    pixels_per_point: f32,
    fullscreen: bool,
}

thread_local! {
    static HIT_AREAS: RefCell<Option<HitAreas>> = const { RefCell::new(None) };
}

pub fn configure_window(window: &impl HasWindowHandle) {
    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    let hwnd = handle.hwnd.get() as HWND;
    let preference = DWMWCP_ROUND;
    // The main window and its subclass run on the same UI thread.
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            std::ptr::from_ref(&preference).cast(),
            size_of_val(&preference) as u32,
        );
        SetWindowSubclass(hwnd, Some(window_proc), 1, 0);
    }
}

pub fn update_hit_test(ctx: &Context, bar: Rect, controls: Vec<Rect>) {
    HIT_AREAS.with(|areas| {
        *areas.borrow_mut() = Some(HitAreas {
            bar,
            controls,
            pixels_per_point: ctx.pixels_per_point(),
            fullscreen: ctx.input(|input| input.viewport().fullscreen.unwrap_or(false)),
        });
    });
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    subclass: usize,
    _data: usize,
) -> LRESULT {
    match message {
        WM_NCHITTEST => {
            if let Some(hit) = HIT_AREAS.with_borrow(|areas| {
                areas
                    .as_ref()
                    .and_then(|areas| hit_test(hwnd, lparam, areas))
            }) {
                return hit;
            }
        }
        WM_NCLBUTTONDOWN if wparam == HTCAPTION as WPARAM => {
            // Winit posts a dummy mouse move to cancel caption clicks. This caption needs the
            // native move loop to follow the real pointer from the start of the gesture.
            return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
        }
        WM_NCDESTROY => {
            HIT_AREAS.with(|areas| areas.borrow_mut().take());
            unsafe { RemoveWindowSubclass(hwnd, Some(window_proc), subclass) };
        }
        _ => {}
    }
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

fn hit_test(hwnd: HWND, lparam: LPARAM, areas: &HitAreas) -> Option<LRESULT> {
    if areas.fullscreen {
        return None;
    }
    let mut cursor = POINT {
        x: lparam as i16 as i32,
        y: (lparam >> 16) as i16 as i32,
    };
    if unsafe { ScreenToClient(hwnd, &mut cursor) } == 0 {
        return None;
    }
    let point = pos2(cursor.x as f32, cursor.y as f32) / areas.pixels_per_point;
    let mut client = RECT::default();
    if unsafe { IsZoomed(hwnd) == 0 && GetClientRect(hwnd, &mut client) != 0 }
        && let Some(edge) =
            resize_edge(cursor, client, (4.0 * areas.pixels_per_point).ceil() as i32)
    {
        return Some(edge as LRESULT);
    }
    (areas.bar.contains(point) && !areas.controls.iter().any(|control| control.contains(point)))
        .then_some(HTCAPTION as LRESULT)
}

fn resize_edge(cursor: POINT, client: RECT, edge: i32) -> Option<u32> {
    if cursor.x < client.left
        || cursor.x >= client.right
        || cursor.y < client.top
        || cursor.y >= client.bottom
    {
        return None;
    }
    let left = cursor.x < client.left + edge;
    let right = cursor.x >= client.right - edge;
    let top = cursor.y < client.top + edge;
    let bottom = cursor.y >= client.bottom - edge;
    match (left, right, top, bottom) {
        (true, _, true, _) => Some(HTTOPLEFT),
        (_, true, true, _) => Some(HTTOPRIGHT),
        (true, _, _, true) => Some(HTBOTTOMLEFT),
        (_, true, _, true) => Some(HTBOTTOMRIGHT),
        (true, _, _, _) => Some(HTLEFT),
        (_, true, _, _) => Some(HTRIGHT),
        (_, _, true, _) => Some(HTTOP),
        (_, _, _, true) => Some(HTBOTTOM),
        _ => None,
    }
}
