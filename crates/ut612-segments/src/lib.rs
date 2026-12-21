//! The live views' pixel font: the meter's characters as pixels, which the
//! TUI draws as half blocks and the GUI as squares.

/// Rows of pixels, top first, all as wide; `true` is lit.
pub type Pixels = Vec<Vec<bool>>;

/// `text` in the small font, six pixels high, with a blank column after each
/// character. `None` if a character has no glyph.
pub fn small(text: &str) -> Option<Pixels> {
    let mut pixels = vec![Vec::new(); 6];
    for c in text.chars() {
        for (row, part) in glyph(c)?.iter().enumerate() {
            for ch in part.chars().chain([' ']) {
                let (upper, lower) = match ch {
                    '█' => (true, true),
                    '▀' => (true, false),
                    '▄' => (false, true),
                    _ => (false, false),
                };
                pixels[2 * row].push(upper);
                pixels[2 * row + 1].push(lower);
            }
        }
    }
    Some(pixels)
}

/// `text` in seven-segment digits `height` pixels high, strokes a tenth of
/// that, with a gap after each character. `None` if a character has no
/// segments.
pub fn seven(text: &str, height: usize) -> Option<Pixels> {
    let h = height.max(6);
    let s = (h / 10).max(1);
    let w = (h * 3 / 5).max(3);
    let mid = (h - s) / 2;
    let mut pixels = vec![Vec::new(); h];
    for c in text.chars() {
        // Segments a to g: top, upper right, lower right, bottom, lower left,
        // upper left, middle.
        let lit: &[u8] = match c {
            '0' | 'O' => b"abcdef",
            '1' => b"bc",
            '2' => b"abged",
            '3' => b"abgcd",
            '4' => b"fgbc",
            '5' => b"afgcd",
            '6' => b"afgecd",
            '7' => b"abc",
            '8' => b"abcdefg",
            '9' => b"abcdfg",
            '-' => b"g",
            'L' => b"fed",
            '.' | ' ' => b"",
            _ => return None,
        };
        let width = match c {
            '.' => s,
            ' ' => w / 2,
            _ => w,
        };
        let mut glyph = vec![vec![false; width]; h];
        let mut light = |rows: std::ops::Range<usize>, cols: std::ops::Range<usize>| {
            for row in &mut glyph[rows] {
                row[cols.clone()].fill(true);
            }
        };
        if c == '.' {
            light(h - s..h, 0..s);
        }
        for segment in lit {
            match segment {
                b'a' => light(0..s, 0..w),
                b'b' => light(0..mid + s, w - s..w),
                b'c' => light(mid..h, w - s..w),
                b'd' => light(h - s..h, 0..w),
                b'e' => light(mid..h, 0..s),
                b'f' => light(0..mid + s, 0..s),
                _ => light(mid..mid + s, 0..w),
            }
        }
        for (row, part) in pixels.iter_mut().zip(glyph) {
            row.extend(part);
            row.extend(std::iter::repeat_n(false, 2 * s));
        }
    }
    Some(pixels)
}

/// A value's number and its unit, as the meter writes them: `4.700 nF`,
/// `-87.5°`, `OL`.
pub fn split_unit(text: &str) -> (&str, &str) {
    match text.split_once(' ') {
        Some(parts) => parts,
        None => match text.strip_suffix('°') {
            Some(number) => (number, "°"),
            None => (text, ""),
        },
    }
}

/// Digits, and the letters of the meter's names and units, three rows of half
/// blocks high.
fn glyph(c: char) -> Option<[&'static str; 3]> {
    Some(match c {
        '0' | 'O' => ["█▀▀█", "█  █", "█▄▄█"],
        '1' => ["   █", "   █", "   █"],
        '2' => ["▀▀▀█", "█▀▀▀", "█▄▄▄"],
        '3' => ["▀▀▀█", " ▀▀█", "▄▄▄█"],
        '4' => ["█  █", "▀▀▀█", "   █"],
        '5' => ["█▀▀▀", "▀▀▀█", "▄▄▄█"],
        '6' => ["█▀▀▀", "█▀▀█", "█▄▄█"],
        '7' => ["▀▀▀█", "   █", "   █"],
        '8' => ["█▀▀█", "█▀▀█", "█▄▄█"],
        '9' => ["█▀▀█", "▀▀▀█", "▄▄▄█"],
        'L' => ["█   ", "█   ", "█▄▄▄"],
        '-' => ["    ", "▀▀▀▀", "    "],
        '.' => [" ", " ", "▄"],
        ' ' => [" ", " ", " "],
        'C' => ["█▀▀▀", "█   ", "█▄▄▄"],
        'D' => ["█▀▀▄", "█  █", "█▄▄▀"],
        'E' => ["█▀▀▀", "█▀▀ ", "█▄▄▄"],
        'Q' => ["█▀▀█ ", "█  █ ", "█▄▄█▄"],
        'R' => ["█▀▀█", "█▀█▀", "█  █"],
        'S' => ["█▀▀▀", "▀▀▀█", "▄▄▄█"],
        's' => ["    ", "█▀▀▀", "▄▄▄█"],
        'p' => ["    ", "█▀▀█", "█▀▀▀"],
        'θ' => ["▄▀▀▄", "█▀▀█", "▀▄▄▀"],
        // Units.
        'F' => ["█▀▀▀", "█▀▀ ", "█   "],
        'H' => ["█  █", "█▀▀█", "█  █"],
        'M' => ["█▄ ▄█", "█ ▀ █", "█   █"],
        'k' => ["█  ▄", "█▄▀ ", "█ ▀▄"],
        'm' => ["     ", "█▀█▀▄", "█ █ █"],
        'n' => ["    ", "█▀▀▄", "█  █"],
        'µ' => ["    ", "█  █", "█▀▀▀"],
        'Ω' => ["▄▀▀▀▀▄", "▀▄  ▄▀", "▀▀  ▀▀"],
        '%' => ["▀ ▄▀", " ▄▀ ", "▄▀ ▄"],
        '°' => ["█▀█", "▀▀▀", "   "],
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(pixels: &Pixels) -> Vec<String> {
        pixels
            .iter()
            .map(|row| row.iter().map(|&on| if on { '#' } else { '.' }).collect())
            .collect()
    }

    #[test]
    fn seven_segments_light_what_each_digit_needs() {
        assert_eq!(
            picture(&seven("4", 10).unwrap()),
            [
                "#....#..", "#....#..", "#....#..", "#....#..", "######..", ".....#..", ".....#..",
                ".....#..", ".....#..", ".....#..",
            ]
        );
    }

    #[test]
    fn small_letters_come_from_half_blocks() {
        assert_eq!(
            picture(&small("L").unwrap()),
            ["#....", "#....", "#....", "#....", "#....", "####."]
        );
    }

    #[test]
    fn characters_without_a_glyph_give_none() {
        assert_eq!(small("x"), None);
        assert_eq!(seven("µ", 10), None);
    }

    #[test]
    fn units_split_off() {
        assert_eq!(split_unit("4.700 nF"), ("4.700", "nF"));
        assert_eq!(split_unit("-87.5°"), ("-87.5", "°"));
        assert_eq!(split_unit("OL"), ("OL", ""));
    }
}
