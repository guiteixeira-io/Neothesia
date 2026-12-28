//! Grand staff panel at the top of the playing screen

use std::collections::HashMap;

use crate::notation::{Clef, Element, LEFT, Measure, RIGHT, Score, TICKS};

use super::{QuadInstance, QuadRenderer, TextRenderer};

const MEASURES_PER_PAGE: usize = 2;
/// Share of the window height taken by the panel
const HEIGHT: f32 = 0.42;

// SMuFL code points
const BRACE: char = '\u{E000}';
const G_CLEF: char = '\u{E050}';
const F_CLEF: char = '\u{E062}';
const TIME_DIGIT: u32 = 0xE080;
const HEAD_WHOLE: char = '\u{E0A2}';
const HEAD_HALF: char = '\u{E0A3}';
const HEAD_BLACK: char = '\u{E0A4}';
const DOT: char = '\u{E1E7}';
const FLAG_8_UP: char = '\u{E240}';
const FLAG_8_DOWN: char = '\u{E241}';
const FLAG_16_UP: char = '\u{E242}';
const FLAG_16_DOWN: char = '\u{E243}';
const FLAT: char = '\u{E260}';
const NATURAL: char = '\u{E261}';
const SHARP: char = '\u{E262}';
const REST_WHOLE: char = '\u{E4E3}';
const REST_HALF: char = '\u{E4E4}';
const REST_QUARTER: char = '\u{E4E5}';
const REST_8: char = '\u{E4E6}';
const REST_16: char = '\u{E4E7}';
const REST_32: char = '\u{E4E8}';
const METRONOME_QUARTER: char = '\u{ECA5}';

const INK: [u8; 3] = [15, 15, 15];
const BLUE: [u8; 3] = [20, 105, 200];

/// Glyph buffer and the distance from its top to the baseline
type Glyph = (glyphon::Buffer, f32);

struct Painter {
    quads: QuadRenderer,
    text: TextRenderer,
    cache: HashMap<(String, u32, [u8; 3], bool), Glyph>,
}

impl Painter {
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: [f32; 4]) {
        self.quads.push(QuadInstance {
            position: [x, y],
            size: [w, h],
            color,
            border_radius: [0.0; 4],
            border_color: [0.0; 4],
            border_width: 0.0,
        });
    }

    fn ink(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.rect(x, y, w, h, linear(INK, 1.0));
    }

    /// Draws `text` with its baseline at `y`
    fn text(&mut self, text: &str, x: f32, y: f32, size: f32, color: [u8; 3], music: bool) {
        let size = (size * 4.0).round() / 4.0;
        let key = (text.to_string(), size.to_bits(), color, music);
        let (buffer, baseline) = self.cache.entry(key).or_insert_with(|| {
            let font_system = crate::font_system::font_system();
            let font_system = &mut font_system.borrow_mut();
            let family = if music {
                glyphon::Family::Name("Leland")
            } else {
                glyphon::Family::SansSerif
            };
            let mut buffer = glyphon::Buffer::new(font_system, glyphon::Metrics::new(size, size));
            buffer.set_wrap(glyphon::Wrap::None);
            buffer.set_text(
                text,
                &glyphon::Attrs::new()
                    .family(family)
                    .color(glyphon::Color::rgb(color[0], color[1], color[2])),
                glyphon::Shaping::Basic,
                None,
            );
            buffer.shape_until_scroll(font_system, false);
            let baseline = buffer.layout_runs().next().map_or(0.0, |run| run.line_y);
            (buffer, baseline)
        });
        self.text.queue_buffer(x, y - *baseline, buffer.clone());
    }

    /// Music glyph at the size that matches a staff space of `s`
    fn glyph(&mut self, glyph: char, x: f32, y: f32, s: f32, color: [u8; 3]) {
        self.text(&glyph.to_string(), x, y, s * 4.0, color, true);
    }
}

fn linear(color: [u8; 3], alpha: f32) -> [f32; 4] {
    wgpu_jumpstart::Color::from_rgba8(color[0], color[1], color[2], alpha).into_linear_rgba()
}

struct Staff {
    top: f32,
    clef: Clef,
    upper: bool,
}

impl Staff {
    fn y(&self, position: i32, s: f32) -> f32 {
        self.top + 4.0 * s - position as f32 * s / 2.0
    }
}

/// Space needed above and below each staff, limited so that a stray very high
/// or low note does not shrink the whole score
fn room_for(score: &Score) -> [f32; 4] {
    let mut room = [1.0f32; 4];
    for measure in &score.measures {
        for (staff, elements) in measure.staves.iter().enumerate() {
            for element in elements.iter().filter(|e| !e.heads.is_empty()) {
                let positions = element.heads.iter().map(|h| h.position);
                let highest = positions.clone().max().unwrap_or(4);
                let lowest = positions.min().unwrap_or(4);
                let fingers = element.heads.iter().filter(|h| h.finger.is_some()).count() as f32;
                // Fingers go above the upper staff and below the lower one
                let (up, down) = if staff == RIGHT {
                    (fingers * 1.1 + 0.5, 0.0)
                } else {
                    (0.0, fingers * 1.1 + 0.5)
                };
                let above = (highest - 8).max(0) as f32 / 2.0 + up + 1.0;
                let below = (-lowest).max(0) as f32 / 2.0 + down + 1.0;
                room[staff * 2] = room[staff * 2].max(above);
                room[staff * 2 + 1] = room[staff * 2 + 1].max(below);
            }
        }
    }
    room.map(|r| r.min(8.5))
}

pub struct SheetMusic {
    score: Score,
    room: [f32; 4],
    painter: Painter,
}

impl SheetMusic {
    pub fn new(score: Score, quads: QuadRenderer, text: TextRenderer) -> Self {
        Self {
            room: room_for(&score),
            score,
            painter: Painter {
                quads,
                text,
                cache: HashMap::new(),
            },
        }
    }

    pub fn set_score(&mut self, score: Score) {
        self.room = room_for(&score);
        self.score = score;
    }

    pub fn height(window_height: f32) -> f32 {
        window_height * HEIGHT
    }

    pub fn update(
        &mut self,
        window: dpi::LogicalSize<f32>,
        physical: dpi::PhysicalSize<u32>,
        scale: f32,
        quarters: f64,
        tempo: u32,
    ) {
        self.painter.quads.clear();
        self.draw(window, quarters, tempo);
        self.painter.quads.prepare();
        self.painter.text.update(physical, scale);
    }

    pub fn render<'pass>(&'pass mut self, rpass: &mut wgpu_jumpstart::RenderPass<'pass>) {
        self.painter.quads.render(rpass);
        self.painter.text.render(rpass);
    }

    fn draw(&mut self, window: dpi::LogicalSize<f32>, quarters: f64, tempo: u32) {
        let width = window.width;
        let height = Self::height(window.height);
        let painter = &mut self.painter;
        painter.rect(0.0, 0.0, width, height, linear([255, 255, 255], 1.0));

        let score = &self.score;
        let (current, tick) = score.position(quarters);
        let Some(measure) = score.measures.get(current) else {
            return;
        };

        // Vertical room, in staff spaces, for what sticks out of each staff
        let [above_upper, below_upper, above_lower, below_lower] = self.room;
        let margin_top = above_upper + 2.5;
        let gap = (below_upper + above_lower).max(4.0);
        let margin_bottom = below_lower + 0.5;
        let s = (height / (margin_top + 8.0 + gap + margin_bottom)).min(width / 80.0);
        let used = (margin_top + 8.0 + gap + margin_bottom) * s;
        let top = (height - used) / 2.0 + margin_top * s;
        let staves = [
            Staff {
                top,
                clef: score.clefs[RIGHT],
                upper: true,
            },
            Staff {
                top: top + (4.0 + gap) * s,
                clef: score.clefs[LEFT],
                upper: false,
            },
        ];
        let bottom = staves[LEFT].top + 4.0 * s;

        let left = width * 0.04 + s;
        let right = width - width * 0.04;

        for staff in &staves {
            for line in 0..5 {
                painter.ink(left, staff.top + line as f32 * s, right - left, 1.0);
            }
        }
        painter.ink(left, top, 1.5, bottom - top);
        painter.text(
            &BRACE.to_string(),
            left - s * 1.3,
            bottom,
            bottom - top,
            INK,
            true,
        );

        // Clefs, key and time signature
        let page = current / MEASURES_PER_PAGE;
        let first = page * MEASURES_PER_PAGE;
        let new_time = first == 0
            || score.measures[first - 1].time_signature.numerator
                != score.measures[first].time_signature.numerator
            || score.measures[first - 1].time_signature.denominator
                != score.measures[first].time_signature.denominator;

        let mut x = left + s * 0.6;
        for staff in &staves {
            match staff.clef {
                Clef::Treble => painter.glyph(G_CLEF, x, staff.y(2, s), s, INK),
                Clef::Bass => painter.glyph(F_CLEF, x, staff.y(6, s), s, INK),
            }
        }
        x += s * 3.4;

        for i in 0..score.key.unsigned_abs() as usize {
            for staff in &staves {
                // Positions of the signature on a treble staff, bass sits one line lower
                let position = if score.key > 0 {
                    [8, 5, 9, 6, 3, 7, 4][i]
                } else {
                    [4, 7, 3, 6, 2, 5, 1][i]
                };
                let shift = if staff.clef == Clef::Bass { -2 } else { 0 };
                let glyph = if score.key > 0 { SHARP } else { FLAT };
                painter.glyph(glyph, x, staff.y(position + shift, s), s, INK);
            }
            x += s * 1.0;
        }

        if new_time {
            x += s * 0.5;
            let signature = score.measures[first].time_signature;
            for staff in &staves {
                for (number, position) in [(signature.numerator, 6), (signature.denominator, 2)] {
                    let digits: String = number
                        .to_string()
                        .bytes()
                        .filter_map(|b| char::from_u32(TIME_DIGIT + (b - b'0') as u32))
                        .collect();
                    painter.text(&digits, x, staff.y(position, s), s * 4.0, INK, true);
                }
            }
            x += s * 2.2;
        }

        let bpm = (60_000_000.0 / tempo.max(1) as f32).round();
        let mark_x = left;
        let mark_y = (top - margin_top * s + s * 2.0).max(s * 3.4);
        painter.glyph(METRONOME_QUARTER, mark_x, mark_y, s * 0.7, INK);
        painter.text(
            &format!("= {bpm}"),
            mark_x + s * 1.4,
            mark_y,
            s * 1.7,
            INK,
            false,
        );

        // Measures of this page
        let measure_width = (right - x) / MEASURES_PER_PAGE as f32;
        let note_x = |measure_left: f32, measure: &Measure, onset: i64| {
            let pad = s * 2.0;
            measure_left + pad + (measure_width - pad) * onset as f32 / measure.ticks as f32
        };

        // Highlight of the notes being played
        let onset = measure
            .staves
            .iter()
            .flatten()
            .map(|e| e.onset)
            .filter(|onset| *onset <= tick)
            .max();
        if let Some(onset) = onset {
            let measure_left = x + (current - first) as f32 * measure_width;
            painter.rect(
                note_x(measure_left, measure, onset) - s * 0.5,
                top - s * 2.5,
                s * 2.2,
                bottom - top + s * 5.0,
                linear([90, 170, 230], 0.3),
            );
        }

        for slot in 0..MEASURES_PER_PAGE {
            let measure_left = x + slot as f32 * measure_width;
            painter.ink(measure_left + measure_width - 1.0, top, 1.2, bottom - top);

            let Some(measure) = score.measures.get(first + slot) else {
                continue;
            };
            let playing = (first + slot == current).then_some(tick);

            for (staff, elements) in staves.iter().zip(&measure.staves) {
                let mut id = 0;
                while id < elements.len() {
                    let beam = elements[id].beam;
                    let len = if beam.is_some() {
                        elements[id..].iter().take_while(|e| e.beam == beam).count()
                    } else {
                        1
                    };
                    let group = &elements[id..id + len];
                    id += len;

                    if group[0].heads.is_empty() {
                        let element = &group[0];
                        let at = if element.value >= 192 {
                            measure_left + measure_width / 2.0 - s
                        } else {
                            note_x(measure_left, measure, element.onset)
                        };
                        draw_rest(painter, staff, element, at, s);
                        continue;
                    }

                    let xs: Vec<f32> = group
                        .iter()
                        .map(|e| note_x(measure_left, measure, e.onset))
                        .collect();
                    draw_notes(painter, staff, group, &xs, playing, s);
                }
            }
        }
    }
}

fn draw_rest(painter: &mut Painter, staff: &Staff, element: &Element, x: f32, s: f32) {
    let (glyph, position, dotted) = match element.value {
        192.. => (REST_WHOLE, 6, false),
        144 => (REST_HALF, 4, true),
        96 => (REST_HALF, 4, false),
        72 => (REST_QUARTER, 4, true),
        48 => (REST_QUARTER, 4, false),
        36 => (REST_8, 4, true),
        24 => (REST_8, 4, false),
        18 => (REST_16, 4, true),
        12 => (REST_16, 4, false),
        _ => (REST_32, 4, false),
    };
    painter.glyph(glyph, x, staff.y(position, s), s, INK);
    if dotted {
        painter.glyph(DOT, x + s * 1.5, staff.y(5, s), s, INK);
    }
}

/// A single chord, or several joined by a beam
fn draw_notes(
    painter: &mut Painter,
    staff: &Staff,
    group: &[Element],
    xs: &[f32],
    playing: Option<i64>,
    s: f32,
) {
    let head_width = s * 1.18;
    let stem_width = (s * 0.12).max(1.0);
    let positions = || {
        group
            .iter()
            .flat_map(|e| e.heads.iter().map(|h| h.position))
    };
    let highest = positions().max().unwrap_or(4);
    let lowest = positions().min().unwrap_or(4);
    // The head farthest from the middle line decides
    let up = 4 - lowest > highest - 4;
    let beamed = group.len() > 1;

    // Where beamed stems end
    let beam_y = if up {
        staff.y(highest, s) - s * 3.25
    } else {
        staff.y(lowest, s) + s * 3.25
    };

    for (element, &x) in group.iter().zip(xs) {
        let sounding = playing
            .is_some_and(|tick| tick >= element.onset && tick < element.onset + element.value);
        let color = if sounding { BLUE } else { INK };
        let glyph = match element.value {
            192.. => HEAD_WHOLE,
            96..192 => HEAD_HALF,
            _ => HEAD_BLACK,
        };
        let dotted = matches!(element.value, 144 | 72 | 36 | 18);

        let top = element.heads.iter().map(|h| h.position).max().unwrap_or(4);
        let low = element.heads.iter().map(|h| h.position).min().unwrap_or(4);

        // Ledger lines
        for position in (10..=top)
            .step_by(2)
            .chain((low..=-2).rev().filter(|p| p % 2 == 0))
        {
            painter.ink(
                x - s * 0.35,
                staff.y(position, s),
                head_width + s * 0.7,
                1.2,
            );
        }

        for head in &element.heads {
            let y = staff.y(head.position, s);
            painter.glyph(glyph, x, y, s, color);
            if let Some(accidental) = head.accidental {
                let sign = match accidental {
                    1 => SHARP,
                    -1 => FLAT,
                    _ => NATURAL,
                };
                painter.glyph(sign, x - s * 1.25, y, s, color);
            }
            if dotted {
                let position = head.position + i32::from(head.position % 2 == 0);
                painter.glyph(
                    DOT,
                    x + head_width + s * 0.3,
                    staff.y(position, s),
                    s,
                    color,
                );
            }
        }

        // Finger numbers stacked outside the staff
        let fingers = element.heads.iter().filter_map(|h| h.finger);
        for (row, finger) in fingers.enumerate() {
            // Clear of ledger lines and of stems pointing the same way
            let y = if staff.upper {
                let stem = if up { s * 3.5 } else { 0.0 };
                staff.top.min(staff.y(highest, s) - stem) - s * 0.9 - row as f32 * s * 1.1
            } else {
                let stem = if up { 0.0 } else { s * 3.5 };
                (staff.top + s * 4.0).max(staff.y(lowest, s) + stem)
                    + s * 1.8
                    + row as f32 * s * 1.1
            };
            painter.text(&finger.to_string(), x + s * 0.2, y, s * 1.2, BLUE, false);
        }

        if element.value >= 192 {
            continue;
        }

        let stem_x = if up { x + head_width - stem_width } else { x };
        let (from, to) = if up {
            let end = if beamed {
                beam_y
            } else {
                staff.y(top, s) - s * 3.5
            };
            (end, staff.y(low, s))
        } else {
            let end = if beamed {
                beam_y
            } else {
                staff.y(low, s) + s * 3.5
            };
            (staff.y(top, s), end)
        };
        painter.rect(stem_x, from, stem_width, to - from, linear(color, 1.0));

        if !beamed && element.value < TICKS {
            let flag = match (element.value < 24, up) {
                (false, true) => FLAG_8_UP,
                (false, false) => FLAG_8_DOWN,
                (true, true) => FLAG_16_UP,
                (true, false) => FLAG_16_DOWN,
            };
            painter.glyph(flag, stem_x, if up { from } else { to }, s, color);
        }
    }

    if !beamed {
        return;
    }

    let stem_x = |i: usize| {
        if up {
            xs[i] + head_width - stem_width
        } else {
            xs[i]
        }
    };
    let thickness = s * 0.5;
    let step = if up { s * 0.75 } else { -s * 0.75 };
    let y = if up { beam_y } else { beam_y - thickness };
    let last = group.len() - 1;
    painter.ink(
        stem_x(0),
        y,
        stem_x(last) - stem_x(0) + stem_width,
        thickness,
    );

    // Second and third beams for 16ths and 32nds
    for (level, limit) in [(1, 24), (2, 12)] {
        let y = y + step * level as f32;
        for i in 0..group.len() {
            if group[i].value >= limit {
                continue;
            }
            if i < last && group[i + 1].value < limit {
                painter.ink(
                    stem_x(i),
                    y,
                    stem_x(i + 1) - stem_x(i) + stem_width,
                    thickness,
                );
            } else if i == 0 || group[i - 1].value >= limit {
                let from = if i == last { stem_x(i) - s } else { stem_x(i) };
                painter.ink(from, y, s + stem_width, thickness);
            }
        }
    }
}
