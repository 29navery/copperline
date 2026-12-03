use image::{
    ExtendedColorType,
    codecs::ico::{IcoEncoder, IcoFrame},
    imageops,
};
use std::{env, fs, path::PathBuf};

fn main() {
    const COLOR: &str = "assets/brand/copperline-icon-v2.png";
    println!("cargo:rerun-if-changed={COLOR}");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
    let artwork = image::open(COLOR)
        .expect("Copperline icon PNG")
        .into_rgba8();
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
