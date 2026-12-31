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
    pub accent: Color,
}
pub fn current() -> Theme {
    let accent = serde_json::from_value::<[u8; 3]>(crate::capture::option("theme")[3].clone())
        .map_or(Color::rgb(0x07bc71), |[r, g, b]| Color { r, g, b });
    Theme {
        scale: (crate::capture::option("scale").as_f64().unwrap_or(1.) as f32).clamp(0.5, 3.),
        palette: Palette { accent },
    }
}
pub fn tone(index: usize, default: u32) -> Color {
    serde_json::from_value::<[u8; 3]>(crate::capture::option("theme")[index].clone())
        .map_or(Color::rgb(default), |[r, g, b]| Color { r, g, b })
}
