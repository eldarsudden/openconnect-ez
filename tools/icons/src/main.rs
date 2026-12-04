use std::{fs, path::Path};
use resvg::{tiny_skia, usvg};

fn render(svg: &str, size: u32, dest: &Path) {
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).unwrap();
    let mut pixmap = tiny_skia::Pixmap::new(size, size).unwrap();
    resvg::render(&tree, tiny_skia::Transform::from_scale(size as f32 / tree.size().width(), size as f32 / tree.size().height()), &mut pixmap.as_mut());
    pixmap.save_png(dest).unwrap();
}

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let assets = root.join("assets");
    let mdi = fs::read_to_string(assets.join("mdi-vpn.svg")).unwrap();
    for (state, color) in [("idle", "#000000"), ("working", "#C47E00"), ("connected", "#20A45B"), ("error", "#D53B3B")] {
        let symbol = if state == "connected" { "mdi-link-variant.svg" } else { "mdi-link-variant-off.svg" };
        let tray = fs::read_to_string(assets.join(symbol)).unwrap();
        render(&tray.replace("<path ", &format!("<path fill=\"{color}\" ")), 44, &assets.join(format!("tray-{state}.png")));
    }
    for (symbol, output) in [("trash-can-outline", "delete-profile"), ("link-variant", "connect-profile"), ("link-variant-off", "disconnect-profile"), ("content-save-outline", "save-profile"), ("plus", "add-profile"), ("cog-outline", "settings"), ("send", "send-response"), ("keyboard", "use-vpn-password"), ("broom", "clear-output")] {
        let svg = fs::read_to_string(assets.join(format!("mdi-{symbol}.svg"))).unwrap();
        render(&svg.replace("<path ", "<path fill=\"#FFFFFF\" "), 48, &assets.join(format!("{output}.png")));
    }
    let path = mdi.split("<path").nth(1).unwrap().split("/>").next().unwrap();
    let app = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024"><defs><linearGradient id="b" x2="0.7" y2="1"><stop stop-color="#1A78DA"/><stop offset="1" stop-color="#113F90"/></linearGradient></defs><rect x="48" y="48" width="928" height="928" rx="208" fill="url(#b)"/><g transform="translate(128 128) scale(32)"><path fill="#FFFFFF" {path}/></g></svg>"##);
    let iconset = root.join("target/icon-assets/AppIcon.iconset");
    render(&app, 512, &assets.join("app-icon.png"));
    fs::create_dir_all(&iconset).unwrap();
    for size in [16, 32, 128, 256, 512] {
        render(&app, size, &iconset.join(format!("icon_{size}x{size}.png")));
        render(&app, size * 2, &iconset.join(format!("icon_{size}x{size}@2x.png")));
    }
}
