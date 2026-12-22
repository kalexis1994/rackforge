//! Physical-pixel type for roomier displays. The small LCD keeps its hand-drawn alphabet.
use super::{Area, Canvas, Role};
use crate::small::output::SymbolEdge;
use ab_glyph::{Font, FontRef, ScaleFont, point};
use std::{cell::RefCell, collections::HashMap, sync::LazyLock};

static TITLE: LazyLock<FontRef<'static>> = LazyLock::new(|| {
    FontRef::try_from_slice(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../web/public/fonts/ChakraPetch-Bold.ttf"
    )))
    .expect("bundled Chakra Petch")
});
static LABEL: LazyLock<FontRef<'static>> = LazyLock::new(|| {
    FontRef::try_from_slice(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../web/public/fonts/BarlowSemiCondensed-SemiBold.ttf"
    )))
    .expect("bundled Barlow")
});

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Face {
    Title,
    Label,
}

#[derive(Clone, Copy)]
pub(super) enum Align {
    Left,
    Center,
    Right,
}

struct Glyph {
    advance: f32,
    pixels: Vec<(i16, i16, u8)>,
}

impl Face {
    fn font(self) -> &'static FontRef<'static> {
        match self {
            Self::Title => &TITLE,
            Self::Label => &LABEL,
        }
    }

    fn rasterize(self, size: usize, character: char) -> Glyph {
        let font = self.font().as_scaled(size as f32);
        let id = font.glyph_id(character);
        let mut pixels = Vec::new();
        let baseline = ((size as f32 + font.ascent() + font.descent()) * 0.5).round();
        if let Some(outline) =
            font.outline_glyph(id.with_scale_and_position(size as f32, point(0., baseline)))
        {
            let origin = outline.px_bounds().min;
            outline.draw(|x, y, coverage| {
                let alpha = (255. * coverage).round() as u8;
                if alpha != 0 {
                    pixels.push((
                        origin.x as i16 + x as i16,
                        origin.y as i16 + y as i16,
                        alpha,
                    ));
                }
            });
        }
        Glyph {
            advance: font.h_advance(id),
            pixels,
        }
    }

    pub(super) fn width(self, text: &str, size: usize) -> usize {
        let font = self.font().as_scaled(size as f32);
        text.chars()
            .map(|c| font.h_advance(font.glyph_id(c)))
            .sum::<f32>()
            .ceil() as usize
    }
}

type GlyphCache = HashMap<(Face, usize, char), Glyph>;
thread_local! {
    // Retain outlines only on the thread painting the display, never the audio thread.
    static CACHE: RefCell<GlyphCache> = RefCell::new(HashMap::new());
}

impl Canvas {
    pub(super) fn display_title(&mut self, area: Area, text: &str) {
        let title_height = (self.grid.width / 7).min(area.height).min(42);
        let wrap = area.height >= 30 && Face::Title.width(text, title_height) > area.width;
        if wrap
            && let Some((at, _)) = text.match_indices(' ').min_by_key(|(at, _)| {
                let (a, b) = text.split_at(*at);
                Face::Title
                    .width(a, 20)
                    .max(Face::Title.width(b.trim_start(), 20))
            })
        {
            let (top, bottom) = text.split_at(at);
            let line = (area.height / 2).min(title_height);
            let y = area.y + (area.height - 2 * line) / 2;
            self.typeset(
                Area {
                    y,
                    height: line,
                    ..area
                },
                top,
                Face::Title,
                Role::Label,
                Align::Left,
            );
            self.typeset(
                Area {
                    y: y + line,
                    height: line,
                    ..area
                },
                bottom.trim_start(),
                Face::Title,
                Role::Brand,
                Align::Left,
            );
        } else {
            self.typeset(
                Area {
                    y: area.y + (area.height - title_height) / 2,
                    height: title_height,
                    ..area
                },
                text,
                Face::Title,
                Role::Label,
                Align::Left,
            );
        }
    }

    pub(super) fn typeset(&mut self, area: Area, text: &str, face: Face, ink: Role, align: Align) {
        self.type_line(area, text, face, ink, align, None);
    }

    pub(super) fn scrolling_label(
        &mut self,
        area: Area,
        text: &str,
        ink: Role,
        offset: usize,
        travel: usize,
    ) {
        self.type_line(
            area,
            text,
            Face::Label,
            ink,
            Align::Left,
            (travel > 0).then_some((offset, travel)),
        );
    }

    fn type_line(
        &mut self,
        area: Area,
        text: &str,
        face: Face,
        ink: Role,
        align: Align,
        scroll: Option<(usize, usize)>,
    ) {
        let scale = self.grid.scale;
        let w = area.width * scale;
        let h = area.height * scale;
        if w == 0 || h == 0 || text.is_empty() {
            return;
        }
        let mut size = h.min(88);
        let mut width = face.width(text, size);
        // Keep short program names still. Only scroll when fitting them
        // would make the status noticeably smaller than its context.
        let scroll = scroll.filter(|_| width * 4 > w * 5);
        let mut content = std::borrow::Cow::Borrowed(text);
        if scroll.is_none() && width > w {
            let minimum = (8 * scale).clamp(10, 32).min(size);
            size = (size * w / width).max(minimum);
            width = face.width(text, size);
            if width > w {
                let mut shortened = String::new();
                let font = face.font().as_scaled(size as f32);
                let mut used = font.h_advance(font.glyph_id('…'));
                for c in text.chars() {
                    used += font.h_advance(font.glyph_id(c));
                    if used > w as f32 {
                        break;
                    }
                    shortened.push(c);
                }
                shortened.push('…');
                width = face.width(&shortened, size);
                content = std::borrow::Cow::Owned(shortened);
            }
        }
        let inset = match align {
            Align::Left => 0,
            Align::Center => w.saturating_sub(width) / 2,
            Align::Right => w.saturating_sub(width),
        };
        let shift = scroll.map_or(0, |(offset, travel)| {
            width.saturating_sub(w) * offset.min(travel) / travel
        });
        let mut pen = inset as f32 - shift as f32;
        let stride = self.viewport.width();
        let origin = area.y * scale * stride + area.x * scale;
        let top = ((h - size) / 2) as i32;
        CACHE.with_borrow_mut(|cache| {
            for c in content.chars() {
                if pen >= w as f32 {
                    break;
                }
                if cache.len() >= 512 {
                    cache.clear();
                }
                let glyph = cache
                    .entry((face, size, c))
                    .or_insert_with(|| face.rasterize(size, c));
                let left = pen.round() as i32;
                pen += glyph.advance;
                if pen < 0. {
                    continue;
                }
                for &(dx, dy, alpha) in &glyph.pixels {
                    let x = (left + i32::from(dx)) as usize;
                    let y = (top + i32::from(dy)) as usize;
                    if x >= w || y >= h {
                        continue;
                    }
                    let index = origin + y * stride + x;
                    if alpha != 255 {
                        self.edges.push(SymbolEdge {
                            index,
                            background: self.roles[index],
                            ink,
                            alpha,
                        });
                    }
                    if alpha >= 128 {
                        self.roles[index] = ink;
                    }
                }
            }
        });
    }
}
