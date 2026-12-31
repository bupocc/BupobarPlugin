#[derive(Clone, Copy)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}
impl Color {
    pub const fn rgb(v: u32) -> Self {
        Self {
            r: (v >> 16) as u8,
            g: (v >> 8) as u8,
            b: v as u8,
        }
    }
}
pub fn luminance(c: Color) -> f32 {
    fn linear(byte: u8) -> f32 {
        let n = byte as f32 / 255.;
        if n <= 0.04045 {
            n / 12.92
        } else {
            ((n + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
}
pub struct Theme {
    pub scale: f32,
    pub palette: Palette,
}
pub struct Palette {
    pub surface: Color,
    pub surface_card: Color,
    pub surface_card_alt: Color,
    pub accent: Color,
    pub on_accent: Color,
    pub accent_container: Color,
    pub on_accent_container: Color,
    pub on_surface: Color,
    pub on_surface_dim: Color,
    pub on_surface_muted: Color,
    pub danger_soft: Color,
    pub danger: Color,
    border: Color,
}
impl Palette {
    pub fn window_border(&self, _: Color) -> Color {
        self.border
    }
}
pub fn current() -> Theme {
    let values = crate::capture::option("theme");
    let mut i = 0;
    let mut c = |fallback| {
        let rgb = serde_json::from_value::<[u8; 3]>(values[i].clone()).ok();
        i += 1;
        rgb.map_or_else(|| Color::rgb(fallback), |[r, g, b]| Color { r, g, b })
    };
    Theme {
        scale: (crate::capture::option("scale").as_f64().unwrap_or(1.) as f32).clamp(0.5, 3.),
        palette: Palette {
            surface: c(0xf8f9fc),
            surface_card: c(0xffffff),
            surface_card_alt: c(0xe9edf5),
            accent: c(0x155bc1),
            on_accent: c(0xffffff),
            accent_container: c(0xd8e7ff),
            on_accent_container: c(0x0f4189),
            on_surface: c(0x162434),
            on_surface_dim: c(0x8792a3),
            on_surface_muted: c(0x506078),
            danger_soft: c(0xffe3e4),
            danger: c(0xa11b2b),
            border: c(0xd1d7e1),
        },
    }
}
