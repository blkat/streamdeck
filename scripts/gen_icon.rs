//! Régénère ui/icons/app-icon.png et ui/icons/app.ico depuis ui/icons/app-logo.svg.
//! Dépendances : resvg = "0.47", image = "0.25". Usage : gen_icon <racine du projet> <dossier d’aperçus>
use image::codecs::ico::{IcoEncoder, IcoFrame};
use resvg::{tiny_skia, usvg};

fn render(tree: &usvg::Tree, size: u32) -> image::RgbaImage {
    let s = size as f32 / tree.size().width();
    let mut pm = tiny_skia::Pixmap::new(size, size).unwrap();
    resvg::render(tree, tiny_skia::Transform::from_scale(s, s), &mut pm.as_mut());
    let px: Vec<u8> = pm.pixels().iter().flat_map(|p| { let c = p.demultiply(); [c.red(), c.green(), c.blue(), c.alpha()] }).collect();
    image::RgbaImage::from_raw(size, size, px).unwrap()
}

fn main() {
    let root = std::path::PathBuf::from(std::env::args().nth(1).unwrap());
    let preview = std::path::PathBuf::from(std::env::args().nth(2).unwrap());
    let svg = std::fs::read(root.join("ui/icons/app-logo.svg")).unwrap();
    let tree = usvg::Tree::from_data(&svg, &usvg::Options::default()).unwrap();
    render(&tree, 256).save(root.join("ui/icons/app-icon.png")).unwrap();
    let sizes = [16u32, 20, 24, 32, 40, 48, 64, 128, 256];
    let frames: Vec<IcoFrame> = sizes.iter().map(|&s| {
        let img = render(&tree, s);
        img.save(preview.join(format!("icon_{s}.png"))).unwrap();
        IcoFrame::as_png(img.as_raw(), s, s, image::ExtendedColorType::Rgba8).unwrap()
    }).collect();
    let f = std::fs::File::create(root.join("ui/icons/app.ico")).unwrap();
    IcoEncoder::new(f).encode_images(&frames).unwrap();
    println!("ok: {} tailles", sizes.len());
}
