//! Turns a terminal screen into rectangles, and draws them all on the GPU in one call.
use crate::session::Session;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor, Rgb};
use fontdue::{Font, FontSettings};
use std::collections::HashMap;

pub const ATLAS: usize = 2048;
const GROUND: [u8; 3] = [0x0f, 0x13, 0x17];
const INK: [u8; 3] = [0xe8, 0xea, 0xed];
const CURSOR: [u8; 3] = [0x51, 0xd4, 0x8f];
const SELECTED: [u8; 3] = [0x24, 0x4a, 0x3a];
const ANSI: [[u8; 3]; 16] = [
    [0x2a, 0x32, 0x36], [0xf2, 0x5f, 0x55], [0x5f, 0xd6, 0x9a], [0xe2, 0xb8, 0x5e],
    [0x6f, 0xa8, 0xdc], [0xd4, 0x8f, 0xb8], [0x6f, 0xc2, 0xae], [0xc8, 0xd0, 0xcd],
    [0x74, 0x82, 0x86], [0xff, 0x8a, 0x80], [0x8a, 0xe8, 0xb8], [0xf2, 0xcf, 0x82],
    [0x96, 0xc3, 0xee], [0xe6, 0xb0, 0xce], [0x96, 0xdc, 0xcb], [0xf4, 0xf7, 0xf6],
];

/// Tried in order for characters the bundled font does not have.
const FALLBACK: [&str; 7] = [
    "NotoSansSymbols-Regular-Subsetted.ttf", "NotoSansSymbols-Regular-Subsetted2.ttf", "NotoNaskhArabic-Regular.ttf",
    "NotoSansMath-Regular.ttf", "Roboto-Regular.ttf", "NotoSansHebrew-Regular.ttf", "NotoSansThai-Regular.ttf",
];

/// Matches the vertex layout in the shader: position, atlas position, colour.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quad {
    pub rect: [f32; 4],
    pub uv: [f32; 4],
    pub color: [u8; 4],
}

#[derive(Clone, Copy)]
struct Glyph {
    uv: [f32; 4],
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

pub struct Upload {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
    pub pixels: Vec<u8>,
}

pub struct Painter {
    fonts: Vec<Font>,
    fallback_loaded: bool,
    px: f32,
    pub cell_w: f32,
    pub cell_h: f32,
    ascent: f32,
    glyphs: HashMap<char, Option<Glyph>>,
    next: (usize, usize, usize),
    pub uploads: Vec<Upload>,
    full: bool,
    pub quads: Vec<Quad>,
}

fn rgb(c: Rgb) -> [u8; 3] {
    [c.r, c.g, c.b]
}

fn indexed(i: u8) -> [u8; 3] {
    let step = |n: u8| if n == 0 { 0 } else { 55 + 40 * n };
    match i {
        0..=15 => ANSI[i as usize],
        16..=231 => [step((i - 16) / 36), step((i - 16) / 6 % 6), step((i - 16) % 6)],
        _ => [8 + 10 * (i - 232); 3],
    }
}

fn color(c: Color, custom: &alacritty_terminal::term::color::Colors, bold: bool) -> [u8; 3] {
    let named = |n: NamedColor| match n {
        NamedColor::Foreground | NamedColor::BrightForeground | NamedColor::DimForeground => INK,
        NamedColor::Background => GROUND,
        NamedColor::Cursor => CURSOR,
        n if (n as usize) < 8 && bold => ANSI[n as usize + 8],
        n if (n as usize) < 16 => ANSI[n as usize],
        n => ANSI[(n as usize - NamedColor::DimBlack as usize).min(7)],
    };
    match c {
        Color::Spec(c) => rgb(c),
        Color::Indexed(i) => custom[i as usize].map_or(indexed(i), rgb),
        Color::Named(n) => custom[n].map_or_else(|| named(n), rgb),
    }
}

/// Block characters are drawn, not taken from the font, so neighbours meet without a gap.
/// Rectangles are in eighths of a cell: left, top, right, bottom.
fn block(c: char) -> Option<Vec<[u8; 4]>> {
    let n = c as u32;
    let quadrants = |mask: u8| {
        let all = [(1, [0, 0, 4, 4]), (2, [4, 0, 8, 4]), (4, [0, 4, 4, 8]), (8, [4, 4, 8, 8])];
        all.into_iter().filter(|(bit, _)| mask & bit != 0).map(|(_, r)| r).collect()
    };
    Some(match n {
        0x2580 => vec![[0, 0, 8, 4]],
        0x2581..=0x2588 => vec![[0, 8 - (n - 0x2580) as u8, 8, 8]],
        0x2589..=0x258f => vec![[0, 0, 8 - (n - 0x2588) as u8, 8]],
        0x2590 => vec![[4, 0, 8, 8]],
        0x2594 => vec![[0, 0, 8, 1]],
        0x2595 => vec![[7, 0, 8, 8]],
        0x2596..=0x259f => quadrants([4, 8, 1, 13, 9, 7, 11, 2, 6, 14][(n - 0x2596) as usize]),
        _ => return None,
    })
}

impl Painter {
    pub fn new(font: &[u8], px: f32) -> Self {
        let font = Font::from_bytes(font, FontSettings::default()).expect("the bundled font is valid");
        let mut painter = Self {
            fonts: vec![font],
            fallback_loaded: false,
            px,
            cell_w: 0.0,
            cell_h: 0.0,
            ascent: 0.0,
            glyphs: HashMap::new(),
            next: (0, 0, 0),
            uploads: Vec::new(),
            full: false,
            quads: Vec::new(),
        };
        painter.set_size(px);
        painter
    }

    pub fn set_size(&mut self, px: f32) {
        let line = self.fonts[0].horizontal_line_metrics(px).expect("horizontal font");
        self.px = px;
        self.cell_w = self.fonts[0].metrics('M', px).advance_width.round();
        self.cell_h = (line.ascent - line.descent).ceil();
        self.ascent = line.ascent.round();
        self.reset_atlas();
    }

    /// Also needed when Android throws the GPU surface away: the texture is gone with it.
    pub fn reset_atlas(&mut self) {
        self.glyphs.clear();
        self.uploads.clear();
        // One white texel in the corner lets plain rectangles share the glyph shader.
        self.uploads.push(Upload { x: 0, y: 0, w: 2, h: 2, pixels: vec![255; 4] });
        self.next = (3, 0, 3);
        self.full = false;
    }

    fn glyph(&mut self, c: char) -> Option<Glyph> {
        if let Some(g) = self.glyphs.get(&c) {
            return *g;
        }
        if self.fonts[0].lookup_glyph_index(c) == 0 && !self.fallback_loaded {
            self.fallback_loaded = true;
            for name in FALLBACK {
                if let Ok(bytes) = std::fs::read(format!("/system/fonts/{name}")) {
                    self.fonts.extend(Font::from_bytes(bytes, FontSettings::default()));
                }
            }
        }
        let font = self.fonts.iter().find(|f| f.lookup_glyph_index(c) != 0).unwrap_or(&self.fonts[0]);
        let (m, pixels) = font.rasterize(c, self.px);
        let glyph = if m.width == 0 {
            None
        } else {
            let (mut x, mut y, mut row) = self.next;
            if x + m.width + 1 > ATLAS {
                (x, y, row) = (0, y + row, 0);
            }
            if y + m.height + 1 > ATLAS {
                self.full = true;
                return None;
            }
            self.next = (x + m.width + 1, y, row.max(m.height + 1));
            self.uploads.push(Upload { x, y, w: m.width, h: m.height, pixels });
            let a = ATLAS as f32;
            Some(Glyph {
                uv: [x as f32 / a, y as f32 / a, (x + m.width) as f32 / a, (y + m.height) as f32 / a],
                x: m.xmin as f32,
                y: self.ascent - m.height as f32 - m.ymin as f32,
                w: m.width as f32,
                h: m.height as f32,
            })
        };
        self.glyphs.insert(c, glyph);
        glyph
    }

    fn fill(&mut self, x: f32, y: f32, w: f32, h: f32, c: [u8; 3], alpha: u8) {
        let t = 1.0 / ATLAS as f32;
        self.quads.push(Quad { rect: [x, y, w, h], uv: [t, t, t, t], color: [c[0], c[1], c[2], alpha] });
    }

    pub fn paint(&mut self, session: &Session) {
        self.build(session);
        if std::mem::take(&mut self.full) {
            // The atlas filled up part-way: start it again with only what is on screen.
            self.reset_atlas();
            self.build(session);
            self.full = false;
        }
    }

    fn build(&mut self, session: &Session) {
        self.quads.clear();
        let term = session.term.lock();
        let content = term.renderable_content();
        let (cols, rows) = (term.columns(), term.screen_lines() as i32);
        let offset = content.display_offset as i32;
        let (cw, ch) = (self.cell_w, self.cell_h);
        let px = *session.scroll_px.lock().unwrap();
        // The part of a line left over by smooth scrolling. Full-screen programs scroll themselves.
        let shift = if (px / ch) as i32 == offset { (px - offset as f32 * ch).round() } else { 0.0 };
        let shift = if term.mode().contains(alacritty_terminal::term::TermMode::ALT_SCREEN) { 0.0 } else { shift };
        let first = if shift > 0.0 && (offset as usize) < term.history_size() { -1 } else { 0 };
        let mut text: Vec<(char, f32, f32, [u8; 3], bool)> = Vec::new();
        let cursor = (content.cursor.shape != CursorShape::Hidden).then_some(content.cursor);

        for row in first..rows {
            let line = Line(row - offset);
            let y = row as f32 * ch + shift;
            for col in 0..cols {
                let point = Point::new(line, Column(col));
                let cell = &term.grid()[point];
                if cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                    continue;
                }
                let bold = cell.flags.contains(Flags::BOLD);
                let mut fg = color(cell.fg, content.colors, bold);
                let mut bg = color(cell.bg, content.colors, false);
                if cell.flags.contains(Flags::INVERSE) {
                    std::mem::swap(&mut fg, &mut bg);
                }
                if cell.flags.contains(Flags::DIM) {
                    fg = std::array::from_fn(|i| ((fg[i] as u16 * 2 + bg[i] as u16) / 3) as u8);
                }
                if content.selection.is_some_and(|s| s.contains(point)) {
                    bg = SELECTED;
                }
                let x = col as f32 * cw;
                let w = if cell.flags.contains(Flags::WIDE_CHAR) { cw * 2.0 } else { cw };
                if let Some(c) = cursor.filter(|c| c.point == point) {
                    match c.shape {
                        CursorShape::Block => {
                            // Wider and fainter each time, which adds up to a soft glow.
                            for i in 1..=10 {
                                let r = (ch * 0.035 * i as f32).round();
                                self.fill(x - r, y - r, w + 2.0 * r, ch + 2.0 * r, CURSOR, 7);
                            }
                            (bg, fg) = (CURSOR, GROUND)
                        }
                        CursorShape::Underline => text.push(('\u{2581}', x, y, CURSOR, false)),
                        _ => text.push(('\u{258f}', x, y, CURSOR, false)),
                    }
                }
                if bg != GROUND {
                    self.fill(x, y, w, ch, bg, 255);
                }
                if cell.flags.contains(Flags::HIDDEN) {
                    continue;
                }
                if cell.flags.intersects(Flags::ALL_UNDERLINES) {
                    self.fill(x, y + self.ascent + (ch * 0.08).round(), w, (ch * 0.05).round().max(1.0), fg, 255);
                }
                if cell.flags.contains(Flags::STRIKEOUT) {
                    self.fill(x, y + (ch * 0.52).round(), w, (ch * 0.05).round().max(1.0), fg, 255);
                }
                if cell.c != ' ' && cell.c != '\t' {
                    text.push((cell.c, x, y, fg, bold));
                }
                for &mark in cell.zerowidth().into_iter().flatten() {
                    text.push((mark, x, y, fg, bold));
                }
            }
        }
        drop(term);
        // Text after every background, so a tall letter is never cut by the next cell.
        for (c, x, y, fg, bold) in text {
            if let Some(parts) = block(c) {
                let at = |n: u8, size: f32| (n as f32 * size / 8.0).round();
                for [l, t, r, b] in parts {
                    let (l, t, r, b) = (at(l, cw), at(t, ch), at(r, cw), at(b, ch));
                    self.fill(x + l, y + t, (r - l).max(1.0), (b - t).max(1.0), fg, 255);
                }
                continue;
            }
            if let Some(g) = self.glyph(c) {
                let mut quad = Quad { rect: [x + g.x, y + g.y, g.w, g.h], uv: g.uv, color: [fg[0], fg[1], fg[2], 255] };
                self.quads.push(quad);
                if bold {
                    // shortcut: bold is the regular face drawn twice, bundle the bold face if it looks weak
                    quad.rect[0] += (self.px / 32.0).round().max(1.0);
                    self.quads.push(quad);
                }
            }
        }
    }
}

#[cfg(target_os = "android")]
pub mod gpu {
    use super::*;
    use glow::HasContext;

    #[link(name = "EGL")]
    extern "C" {
        fn eglGetProcAddress(name: *const std::ffi::c_char) -> *const std::ffi::c_void;
    }

    const VERTEX: &str = "#version 300 es
layout(location=0) in vec4 rect; layout(location=1) in vec4 uv; layout(location=2) in vec4 color;
uniform vec2 screen; out vec2 at; flat out vec4 tint;
void main() {
  vec2 corner = vec2(gl_VertexID & 1, gl_VertexID >> 1);
  vec2 p = (rect.xy + rect.zw * corner) / screen * 2.0 - 1.0;
  gl_Position = vec4(p.x, -p.y, 0.0, 1.0);
  at = mix(uv.xy, uv.zw, corner); tint = color;
}";
    const FRAGMENT: &str = "#version 300 es
precision mediump float; in highp vec2 at; flat in vec4 tint; uniform sampler2D atlas; out vec4 color;
void main() { color = vec4(tint.rgb, tint.a * texture(atlas, at).r); }";

    pub struct Gpu {
        gl: glow::Context,
        screen: Option<glow::UniformLocation>,
        size: (i32, i32),
    }

    impl Gpu {
        /// Call on the GL thread with a current context.
        pub fn new() -> Result<Self, String> {
            unsafe {
                let gl = glow::Context::from_loader_function_cstr(|n| eglGetProcAddress(n.as_ptr()));
                let program = gl.create_program()?;
                for (kind, source) in [(glow::VERTEX_SHADER, VERTEX), (glow::FRAGMENT_SHADER, FRAGMENT)] {
                    let shader = gl.create_shader(kind)?;
                    gl.shader_source(shader, source);
                    gl.compile_shader(shader);
                    if !gl.get_shader_compile_status(shader) {
                        return Err(gl.get_shader_info_log(shader));
                    }
                    gl.attach_shader(program, shader);
                }
                gl.link_program(program);
                if !gl.get_program_link_status(program) {
                    return Err(gl.get_program_info_log(program));
                }
                gl.use_program(Some(program));
                gl.bind_vertex_array(Some(gl.create_vertex_array()?));
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(gl.create_buffer()?));
                let stride = std::mem::size_of::<Quad>() as i32;
                gl.vertex_attrib_pointer_f32(0, 4, glow::FLOAT, false, stride, 0);
                gl.vertex_attrib_pointer_f32(1, 4, glow::FLOAT, false, stride, 16);
                gl.vertex_attrib_pointer_f32(2, 4, glow::UNSIGNED_BYTE, true, stride, 32);
                for i in 0..3 {
                    gl.enable_vertex_attrib_array(i);
                    gl.vertex_attrib_divisor(i, 1);
                }
                gl.bind_texture(glow::TEXTURE_2D, Some(gl.create_texture()?));
                gl.tex_storage_2d(glow::TEXTURE_2D, 1, glow::R8, ATLAS as i32, ATLAS as i32);
                gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
                gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
                gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
                gl.enable(glow::BLEND);
                gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
                let [r, g, b] = GROUND.map(|c| c as f32 / 255.0);
                gl.clear_color(r, g, b, 1.0);
                let screen = gl.get_uniform_location(program, "screen");
                Ok(Self { gl, screen, size: (1, 1) })
            }
        }

        pub fn resize(&mut self, w: i32, h: i32) {
            self.size = (w, h);
            unsafe {
                self.gl.viewport(0, 0, w, h);
                self.gl.uniform_2_f32(self.screen.as_ref(), w as f32, h as f32);
            }
        }

        pub fn draw(&self, painter: &mut Painter) {
            let gl = &self.gl;
            unsafe {
                for u in painter.uploads.drain(..) {
                    let pixels = glow::PixelUnpackData::Slice(Some(&u.pixels));
                    let (x, y, w, h) = (u.x as i32, u.y as i32, u.w as i32, u.h as i32);
                    gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, x, y, w, h, glow::RED, glow::UNSIGNED_BYTE, pixels);
                }
                gl.clear(glow::COLOR_BUFFER_BIT);
                let q = &painter.quads;
                if q.is_empty() {
                    return;
                }
                // Quad is repr(C) and has no padding, so its bytes are all initialised.
                let bytes = std::slice::from_raw_parts(q.as_ptr().cast::<u8>(), std::mem::size_of_val(&q[..]));
                gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes, glow::STREAM_DRAW);
                gl.draw_arrays_instanced(glow::TRIANGLE_STRIP, 0, 4, q.len() as i32);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::Size;
    use std::time::{Duration, Instant};

    #[test]
    fn paints_a_full_screen_fast() {
        assert_eq!(std::mem::size_of::<Quad>(), 36);
        let argv = ["/bin/sh", "-c", "yes 'The quick brown ▐█▌ fox' | head -400; printf READY; read x"].map(String::from);
        let session = Session::start(&argv, &[], "/", Size { cols: 60, rows: 50 }, |_| {}).unwrap();
        let start = Instant::now();
        while !session.term.lock().grid()[Line(49)][Column(4)].c.eq(&'Y') {
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5));
        }
        let mut p = Painter::new(include_bytes!("../../app/src/main/assets/JetBrainsMono-Regular.ttf"), 36.0);
        p.paint(&session);
        assert!(p.quads.len() > 49 * 18 && !p.uploads.is_empty());
        let (glyphs, start) = (p.uploads.len(), Instant::now());
        for _ in 0..100 {
            p.paint(&session);
        }
        eprintln!("paint: {:?} per frame", start.elapsed() / 100);
        assert_eq!(p.uploads.len(), glyphs, "glyphs are drawn once and then reused");
        session.scroll(p.cell_h * 2.5, p.cell_h, 0, 0);
        p.paint(&session);
        let top = p.quads.iter().map(|q| q.rect[1]).fold(f32::MAX, f32::min);
        assert!(top < 0.0, "a half-scrolled line must show at the top edge, got {top}");
    }
}
