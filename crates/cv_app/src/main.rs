use pxui::{geom::{Rect, Rgba}, Fill, FontData, FrameIn, Label, Node, Point, Size, TextSpan, ThemeHandle, Ui, UiDesc};
use pxui_host::{Events, Graphics, Platform, Window};
use std::time::Instant;

fn main() {
    let shot = std::env::var("CV_SHOT").ok();
    let fonts = [
        FontData(include_bytes!("../../../assets/fonts/SchibstedGrotesk-Regular.ttf")),
        FontData(include_bytes!("../../../assets/fonts/SchibstedGrotesk-Medium.ttf")),
        FontData(include_bytes!("../../../assets/fonts/SchibstedGrotesk-SemiBold.ttf")),
        FontData(include_bytes!("../../../assets/fonts/SchibstedGrotesk-Bold.ttf")),
        FontData(include_bytes!("../../../assets/fonts/SplineSansMono-Regular.ttf")),
        FontData(include_bytes!("../../../assets/fonts/SplineSansMono-Medium.ttf")),
        FontData(include_bytes!("../../../assets/fonts/SplineSansMono-SemiBold.ttf")),
    ];
    let mut window = Window::open_with("codeviewer", 1200, 800, true, shot.is_some(), true).expect("window");
    let mut ui = Ui::new(&UiDesc::DEFAULT.fonts(&fonts)).expect("ui");
    let mut tokens = pxui::theme::Tokens::DEFAULT;
    tokens.panel = Rgba::rgb(248, 247, 244);
    tokens.foreground = Rgba::rgb(17, 18, 22);
    let mut theme = ThemeHandle::from_tokens(tokens);
    theme.animate_swap(false);
    ui.set_theme(&theme).expect("theme");
    let mut graphics = Graphics::open(&mut window, &mut ui).expect("graphics");
    let mut platform = Platform::default();
    let mut encoded = Events::default();
    let mut events = Vec::new();
    let mut frames = 0;
    loop {
        events.clear();
        if !platform.pump(&mut window, &mut events).expect("pump") { break; }
        let (w, h) = window.size();
        let wire = encoded.encode(&events);
        let input = FrameIn::new(w as f32, h as f32).scale(window.scale() as f32).time(window.time()).events(wire);
        let t0 = Instant::now();
        ui.frame(&input, &mut |ui: &mut Ui| {
            ui.column(Node::column().w(Size::Grow).h(Size::Grow), |ui| {
                ui.label("pxui spike", Label::BODY.size(25.0).weight(700));
                ui.label("medium 13.5 label", Label::BODY.size(13.5).weight(500));
                ui.label("mono 12.5 fn main() { let x = 0; }", Label::BODY.font(4).size(12.5));
                let node = ui.node("canvas", Node::DEFAULT.w(Size::Grow).h(Size::Grow));
                ui.canvas(&node, |p, r| {
                    let t = Instant::now();
                    p.fill(Rect::new(r.x + 10.0, r.y + 10.0, 300.0, 200.0), Fill::new(Rgba::rgb(98, 150, 224)));
                    for (i, wt) in [400u16, 500, 600, 700].iter().enumerate() {
                        p.text(Point::new(r.x + 20.0, r.y + 20.0 + i as f32 * 22.0), Label::BODY.size(15.0).weight(*wt), 0.0, "Schibsted Grotesk weight test");
                        p.text(Point::new(r.x + 340.0, r.y + 20.0 + i as f32 * 22.0), Label::BODY.font(4).size(13.0).weight(*wt), 0.0, "Spline Sans Mono fn weight()");
                    }
                    let line = "    pub fn layout(&mut self, index: &Index) -> Vec<Rect> { // comment";
                    let spans = [TextSpan::new(4, 7).color(Rgba::rgb(150, 43, 92)), TextSpan::new(8, 10).color(Rgba::rgb(150, 43, 92)), TextSpan::new(11, 17).color(Rgba::rgb(126, 81, 9))];
                    let mut n = 0;
                    for size in [4.0f32, 5.0, 6.0, 7.5, 9.0, 10.0, 12.5] {
                        for row in 0..30 {
                            let y = r.y + 230.0 + n as f32;
                            let _ = p.text_spans(Point::new(r.x + 20.0, y), Label::BODY.font(4).size(size), 0.0, line, &spans);
                            let mut x = r.x + 620.0;
                            for ch in line.chars() {
                                if ch != ' ' { p.icon((x, y), 4, size, ch, Rgba::rgb(17, 18, 22)); }
                                x += size * 0.6;
                            }
                            n += (size * 1.28) as i32;
                            let _ = row;
                        }
                    }
                    eprintln!("canvas {:?}", t.elapsed());
                });
            });
        }).expect("frame");
        let build = t0.elapsed();
        platform.apply(&mut window, &ui).expect("apply");
        if let Some(path) = &shot {
            frames += 1;
            if frames == 3 {
                let (w, h, px) = graphics.screenshot(&mut window, &ui).expect("screenshot");
                std::fs::write(path, cv_core::png::encode(w, h, &px)).expect("write");
                eprintln!("shot {w}x{h} build {build:?}");
                break;
            }
            continue;
        }
        let t1 = Instant::now();
        graphics.draw(&mut window, &ui, None).expect("draw");
        eprintln!("build {build:?} draw {:?}", t1.elapsed());
        window.wait(ui.repaint_at());
    }
}
