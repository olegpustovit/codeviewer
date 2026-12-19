//! The palette (the prototype's CSS variables and map pigments) and the level-of-detail curve of the map.

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Rgb(pub u8, pub u8, pub u8);

pub const fn hex(v: u32) -> Rgb {
    Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

pub fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t + 0.5) as u8;
    Rgb(f(a.0, b.0), f(a.1, b.1), f(a.2, b.2))
}

pub fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub dark: bool,
    pub bg: Rgb,
    pub panel: Rgb,
    pub text: Rgb,
    pub dim: Rgb,
    pub faint: Rgb,
    pub accent: Rgb,
    /// What the selection uses.
    pub out: Rgb,
    /// What uses the selection.
    pub inn: Rgb,
    pub add: Rgb,
    pub del: Rgb,
    pub warn: Rgb,
    pub kw: Rgb,
    pub string: Rgb,
    pub num: Rgb,
    pub ty: Rgb,
    pub func: Rgb,
    pub comment: Rgb,
    /// A file with no relation to the selection.
    pub muted_tile: Rgb,
    /// Hairlines: the ink at 8 % and 16 % over the background.
    pub line: Rgb,
    pub line2: Rgb,
}

impl Palette {
    pub const fn light() -> Palette {
        Palette {
            dark: false,
            bg: hex(0xf8f7f4),
            panel: hex(0xefede7),
            text: hex(0x111216),
            dim: hex(0x5e626c),
            faint: hex(0x9498a3),
            accent: hex(0xe5482e),
            out: hex(0x1b5bff),
            inn: hex(0xe55228),
            add: hex(0x197a4a),
            del: hex(0xcf2e3a),
            warn: hex(0xb5720c),
            kw: hex(0x962b5c),
            string: hex(0x1c7247),
            num: hex(0xc4461e),
            ty: hex(0x1c52b3),
            func: hex(0x7e5109),
            comment: hex(0x838894),
            muted_tile: hex(0xe7e5df),
            line: hex(0xe6e5e2),
            line2: hex(0xd3d2d0),
        }
    }
    pub const fn dark() -> Palette {
        Palette {
            dark: true,
            bg: hex(0x0c0d11),
            panel: hex(0x161820),
            text: hex(0xf0efea),
            dim: hex(0x9499a8),
            faint: hex(0x686e7d),
            accent: hex(0xff5d42),
            out: hex(0x4c8dff),
            inn: hex(0xff7847),
            add: hex(0x43c47d),
            del: hex(0xf26363),
            warn: hex(0xe3a83b),
            kw: hex(0xe685b1),
            string: hex(0x6cd49e),
            num: hex(0xf58e67),
            ty: hex(0x7db1ff),
            func: hex(0xebc66e),
            comment: hex(0x666c7a),
            muted_tile: hex(0x181b23),
            line: hex(0x1e1f22),
            line2: hex(0x303135),
        }
    }
    pub const fn of(dark: bool) -> Palette {
        if dark {
            Palette::dark()
        } else {
            Palette::light()
        }
    }
    /// The pigment of a district: eight stops around the wheel, interpolated by hue.
    pub fn district(&self, hue: f64) -> Rgb {
        const LIGHT: [[u8; 3]; 8] = [
            [98, 150, 224],
            [138, 126, 220],
            [204, 114, 154],
            [224, 122, 98],
            [222, 164, 76],
            [112, 174, 118],
            [74, 166, 154],
            [86, 158, 198],
        ];
        const DARK: [[u8; 3]; 8] = [
            [82, 134, 218],
            [122, 108, 212],
            [196, 96, 142],
            [214, 106, 82],
            [210, 150, 62],
            [90, 164, 106],
            [62, 158, 146],
            [72, 142, 188],
        ];
        let stops = if self.dark { &DARK } else { &LIGHT };
        let u = (hue - 200.0).rem_euclid(360.0) / 360.0 * 8.0;
        let i = (u.floor() as usize) % 8;
        let (a, b) = (stops[i], stops[(i + 1) % 8]);
        mix(
            Rgb(a[0], a[1], a[2]),
            Rgb(b[0], b[1], b[2]),
            (u - u.floor()) as f32,
        )
    }
}

/// How strongly a file at a given dependency distance is tinted (index = distance, 1 = direct).
pub const DEP_STEPS: [f32; 7] = [0.0, 1.0, 0.48, 0.28, 0.18, 0.12, 0.08];
/// The same for columns of the flow chart.
pub const FLOW_STEPS: [f32; 9] = [0.0, 1.0, 0.96, 0.80, 0.64, 0.50, 0.38, 0.30, 0.24];

/// What the map draws at a zoom, as weights in 0..=1, from the height of one source line in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lod {
    /// Pigment tiles with the density thumbnail (the whole-repository view).
    pub far: f32,
    /// Symbol blocks and line bars on paper.
    pub blocks: f32,
    /// Line bars (fade out as text fades in).
    pub bars: f32,
    /// Source text.
    pub text: f32,
    /// Syntax colour over the ink.
    pub syntax: f32,
    /// Symbol names move from the block to a sticky header.
    pub sticky: f32,
}

impl Lod {
    pub fn at(line_px: f32) -> Lod {
        let far = 1.0 - smoothstep(1.25, 2.9, line_px);
        let text = smoothstep(5.0, 6.5, line_px);
        Lod {
            far,
            blocks: 1.0 - far,
            bars: (1.0 - far) * (1.0 - text),
            text,
            syntax: smoothstep(8.0, 10.5, line_px),
            sticky: smoothstep(8.0, 10.5, line_px),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn districts_take_the_wheel_stops_and_blend_between() {
        let p = Palette::light();
        assert_eq!(p.district(200.0), Rgb(98, 150, 224));
        assert_eq!(p.district(245.0), Rgb(138, 126, 220));
        assert_eq!(p.district(560.0), p.district(200.0));
        let mid = p.district(222.5);
        assert!(mid.0 > 98 && mid.0 < 138);
        assert_ne!(Palette::dark().district(200.0), p.district(200.0));
    }

    #[test]
    fn detail_crossfades_in_the_documented_order() {
        let whole = Lod::at(0.6);
        assert_eq!((whole.far, whole.text), (1.0, 0.0));
        let blocks = Lod::at(4.0);
        assert_eq!((blocks.far, blocks.bars, blocks.text), (0.0, 1.0, 0.0));
        let between = Lod::at(5.75);
        assert!(
            between.text > 0.0
                && between.text < 1.0
                && (between.bars + between.text - 1.0).abs() < 1e-6
        );
        let code = Lod::at(16.0);
        assert_eq!((code.text, code.syntax, code.bars), (1.0, 1.0, 0.0));
        assert_eq!(Lod::at(7.0).syntax, 0.0);
    }

    #[test]
    fn mixing_is_linear_and_clamped() {
        assert_eq!(mix(Rgb(0, 0, 0), Rgb(200, 100, 50), 0.5), Rgb(100, 50, 25));
        assert_eq!(
            mix(Rgb(10, 10, 10), Rgb(200, 100, 50), 2.0),
            Rgb(200, 100, 50)
        );
        assert_eq!(hex(0xff5d42), Rgb(255, 93, 66));
    }
}
