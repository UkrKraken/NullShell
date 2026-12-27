//! Offline illustration of the actual display list, without Win32 calls.
//! Usage: cargo run --quiet --example preview [-- light] > preview.svg
use nullshell::{
    config::{Config, Theme},
    preview::{Display, Preview},
    scene::{Hit, Scene, Shape, View},
};
use nullshell_core::WindowId;

fn main() {
    let theme = if std::env::args().nth(1).as_deref() == Some("light") {
        Theme::Light
    } else {
        Theme::Dark
    };
    let mut preview = Preview::new(Display::example(), true, Config::default());
    preview.select(WindowId(1));
    let scene = Scene::build(
        View {
            preview: &preview,
            theme,
            monitor: 0,
            monitors: 1,
            hover: Some(Hit::Tile(WindowId(1))),
        },
        768.,
        576.,
    );
    println!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="1536" height="1232" viewBox="0 0 768 616">
<title>NullShell · Макет этапа 1</title>"#
    );
    for shape in scene.shapes {
        match shape {
            Shape::Box {
                area: a,
                radius,
                color,
            } => println!(
                r##"<rect x="{}" y="{}" width="{}" height="{}" rx="{radius}" fill="#{color:06x}"/>"##,
                a.x, a.y, a.w, a.h
            ),
            Shape::Label {
                area: a,
                text,
                size,
                color,
                center,
            } => {
                let (x, anchor) = if center {
                    (a.x + a.w / 2., "middle")
                } else {
                    (a.x, "start")
                };
                let y = a.y + a.h / 2. + size * 0.35;
                let weight = if size >= 20. { 600 } else { 400 };
                let text = text
                    .replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;");
                println!(
                    r##"<text x="{x}" y="{y}" font-family="Segoe UI, Noto Sans, sans-serif" font-weight="{weight}" font-size="{size}" text-anchor="{anchor}" fill="#{color:06x}">{text}</text>"##
                );
            }
        }
    }
    println!(
        r##"<rect y="576" width="768" height="40" fill="#30334c"/>
<text x="384" y="601" text-anchor="middle" font-family="sans-serif" font-size="14" fill="#e6e9f2">МАКЕТ  ·  ЭТАП 1  ·  БЕЗ ЗАПУСКА WINDOWS</text>
</svg>"##
    );
}
