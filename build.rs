use image::{
    ExtendedColorType, Rgba, RgbaImage,
    codecs::ico::{IcoEncoder, IcoFrame},
    imageops,
};
use std::{env, fs, path::PathBuf};

fn main() {
    const COLOR: &str = "assets/brand/icon.jpg";
    const MONO: &str = "assets/brand/splash.jpg";
    println!("cargo:rerun-if-changed={COLOR}");
    println!("cargo:rerun-if-changed={MONO}");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
    let mut artwork = image::open(COLOR)
        .expect("Copperline icon photo")
        .into_rgba8();
    let mono = image::open(MONO)
        .expect("Copperline splash photo")
        .into_luma8();
    assert_eq!(
        artwork.dimensions(),
        mono.dimensions(),
        "branding photos must align"
    );

    // The photos share the same silhouette. Use the monochrome photo as an alpha mask
    // so the white JPEG background is transparent on the ribbon and splash.
    let mut splash = RgbaImage::new(mono.width(), mono.height());
    for ((color, splash), gray) in artwork
        .pixels_mut()
        .zip(splash.pixels_mut())
        .zip(mono.pixels())
    {
        let alpha = ((240 - i32::from(gray[0])).clamp(0, 224) * 255 + 112) / 224;
        color[3] = alpha as u8;
        *splash = Rgba([0, 0, 0, alpha as u8]);
    }
    artwork
        .save(out.join("brand-icon.png"))
        .expect("write transparent icon");
    splash
        .save(out.join("brand-splash.png"))
        .expect("write transparent splash");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let frames: Vec<_> = [16, 24, 32, 48, 64, 128, 256]
        .into_iter()
        .map(|size| {
            let pixels = imageops::resize(&artwork, size, size, imageops::FilterType::Lanczos3);
            IcoFrame::as_png(&pixels, size, size, ExtendedColorType::Rgba8)
                .expect("encode Windows icon frame")
        })
        .collect();
    let icon = out.join("copperline.ico");
    IcoEncoder::new(fs::File::create(&icon).expect("create Windows icon"))
        .encode_images(&frames)
        .expect("write Windows icon frames");

    let resource = out.join("copperline.rc");
    let icon_path = icon.to_string_lossy().replace('\\', "/");
    fs::write(&resource, format!("1 ICON \"{icon_path}\"\n")).expect("write Windows resource");
    embed_resource::compile_for(&resource, ["copperline"], embed_resource::NONE)
        .manifest_required()
        .expect("embed the Windows executable icon");
}
