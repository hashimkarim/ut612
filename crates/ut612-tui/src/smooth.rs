//! Large text in the GUI's typeface, IBM Plex Sans: rasterized, then drawn
//! with sextants, which split a character cell into two columns of three.

use std::sync::LazyLock;

use fontdue::{Font, FontSettings};

// SIL OFL (fonts/OFL.txt)
static FONT: LazyLock<Option<Font>> = LazyLock::new(|| {
    let bytes = include_bytes!("../fonts/IBMPlexSans-Regular.ttf");
    Font::from_bytes(&bytes[..], FontSettings::default()).ok()
});

/// Raster pixels to a character cell: square pixels, as a cell is twice as
/// high as wide, in blocks of three by four for each sextant.
const CELL_W: usize = 6;
const CELL_H: usize = 12;

/// `text` this many rows high, from the top of a capital to the bottom of a
/// descender. `None` if the font lacks a character.
pub fn text(text: &str, rows: usize) -> Option<Vec<String>> {
    let font = FONT.as_ref()?;
    if !text.chars().all(|c| c == ' ' || font.has_glyph(c)) {
        return None;
    }
    let height = rows * CELL_H;
    // Sized so a capital and a descender fill the rows.
    let cap = font.metrics('8', 100.).height as f32 / 100.;
    let descent = -font.horizontal_line_metrics(100.)?.descent / 100.;
    let px = height as f32 / (cap + descent);
    let baseline = (cap * px).round() as i32;

    let glyphs: Vec<_> = text.chars().map(|c| font.rasterize(c, px)).collect();
    let width: f32 = glyphs.iter().map(|(m, _)| m.advance_width).sum();
    let columns = (width.ceil() as usize).div_ceil(CELL_W) + 1;
    let mut coverage = vec![vec![0u8; columns * CELL_W]; height];
    let mut pen = 0.;
    for (metrics, bitmap) in &glyphs {
        let left = (pen as i32) + metrics.xmin;
        let top = baseline - metrics.ymin - metrics.height as i32;
        for (i, &value) in bitmap.iter().enumerate() {
            let x = left + (i % metrics.width.max(1)) as i32;
            let y = top + (i / metrics.width.max(1)) as i32;
            if let Some(pixel) = usize::try_from(y)
                .ok()
                .zip(usize::try_from(x).ok())
                .and_then(|(y, x)| coverage.get_mut(y)?.get_mut(x))
            {
                *pixel = (*pixel).max(value);
            }
        }
        pen += metrics.advance_width;
    }

    let mut lines: Vec<String> = (0..rows)
        .map(|row| {
            (0..columns)
                .map(|column| {
                    let mut mask = 0;
                    for bit in 0..6 {
                        let (sx, sy) = (bit % 2, bit / 2);
                        let x0 = column * CELL_W + sx * CELL_W / 2;
                        let y0 = row * CELL_H + sy * CELL_H / 3;
                        let total: u32 = (y0..y0 + CELL_H / 3)
                            .flat_map(|y| (x0..x0 + CELL_W / 2).map(move |x| (x, y)))
                            .map(|(x, y)| u32::from(coverage[y][x]))
                            .sum();
                        let count = (CELL_W / 2 * CELL_H / 3) as u32;
                        if total >= count * 128 {
                            mask |= 1 << bit;
                        }
                    }
                    sextant(mask)
                })
                .collect()
        })
        .collect();
    // No blank columns at the end.
    let used = lines
        .iter()
        .map(|l| l.trim_end().chars().count())
        .max()
        .unwrap_or(0);
    for line in &mut lines {
        *line = line.chars().take(used).collect();
    }
    Some(lines)
}

/// The sextant with these parts lit: bit 0 the top left, 1 the top right, and
/// so on down. Unicode leaves out those that are older characters.
fn sextant(mask: u32) -> char {
    match mask {
        0 => ' ',
        0b010101 => '▌',
        0b101010 => '▐',
        0b111111 => '█',
        _ => {
            let skipped = u32::from(mask > 0b010101) + u32::from(mask > 0b101010);
            char::from_u32(0x1FB00 + mask - 1 - skipped).unwrap_or('?')
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sextants_follow_unicode() {
        assert_eq!(sextant(0b000001), '\u{1FB00}');
        assert_eq!(sextant(0b010100), '\u{1FB13}');
        assert_eq!(sextant(0b010110), '\u{1FB14}');
        assert_eq!(sextant(0b111110), '\u{1FB3B}');
    }

    #[test]
    fn text_fills_the_rows() {
        let lines = text("87.25 µF", 5).unwrap();
        assert_eq!(lines.len(), 5);
        assert!(lines.iter().all(|l| l.trim().chars().count() > 0));
    }
}
