use eframe::egui::{ColorImage, Context, IconData, TextureHandle, TextureOptions};
use image::{ImageFormat, RgbaImage, imageops};
use std::sync::OnceLock;

pub struct Artwork {
    pub ribbon: TextureHandle,
    pub splash: TextureHandle,
}

impl Artwork {
    pub fn load(ctx: &Context) -> Self {
        let mono = decode(include_bytes!(concat!(
            env!("OUT_DIR"),
            "/brand-splash.png"
        )));
        let (left, top, right, bottom) = mono
            .enumerate_pixels()
            .filter(|(_, _, pixel)| pixel[3] >= 128)
            .fold((mono.width(), mono.height(), 0, 0), |bounds, (x, y, _)| {
                (
                    bounds.0.min(x),
                    bounds.1.min(y),
                    bounds.2.max(x),
                    bounds.3.max(y),
                )
            });
        let mark =
            imageops::crop_imm(&mono, left, top, right - left + 1, bottom - top + 1).to_image();
        Self {
            ribbon: texture(ctx, "Copperline icon", colored()),
            splash: texture(ctx, "Copperline splash", &mark),
        }
    }
}

pub fn window_icon() -> IconData {
    let icon = imageops::resize(colored(), 64, 64, imageops::FilterType::Lanczos3);
    IconData {
        width: icon.width(),
        height: icon.height(),
        rgba: icon.into_raw(),
    }
}

#[cfg(windows)]
pub fn set_taskbar_icon(window: &impl raw_window_handle::HasWindowHandle) {
    use raw_window_handle::RawWindowHandle;
    use windows_sys::Win32::{
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::{
            ICON_BIG, IMAGE_ICON, LR_DEFAULTSIZE, LR_SHARED, LoadImageW, SendMessageW, WM_SETICON,
        },
    };
    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    // Windows owns the shared icon for the life of this process. Resource ID 1 is set in build.rs.
    unsafe {
        let module = GetModuleHandleW(std::ptr::null());
        let icon = LoadImageW(
            module,
            std::ptr::without_provenance(1),
            IMAGE_ICON,
            0,
            0,
            LR_DEFAULTSIZE | LR_SHARED,
        );
        if !icon.is_null() {
            SendMessageW(
                handle.hwnd.get() as _,
                WM_SETICON,
                ICON_BIG as usize,
                icon as isize,
            );
        }
    }
}

fn colored() -> &'static RgbaImage {
    static COLOR: OnceLock<RgbaImage> = OnceLock::new();
    COLOR.get_or_init(|| decode(include_bytes!(concat!(env!("OUT_DIR"), "/brand-icon.png"))))
}

fn decode(png: &[u8]) -> RgbaImage {
    image::load_from_memory_with_format(png, ImageFormat::Png)
        .expect("bundled Copperline artwork must be a valid PNG")
        .into_rgba8()
}

fn texture(ctx: &Context, name: &str, pixels: &RgbaImage) -> TextureHandle {
    ctx.load_texture(
        name,
        ColorImage::from_rgba_unmultiplied(
            [pixels.width() as usize, pixels.height() as usize],
            pixels.as_raw(),
        ),
        TextureOptions::LINEAR,
    )
}
