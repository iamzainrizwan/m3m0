//! The read-only text cursor of the files pane (markdown, text, json): a
//! (line, char) position over the file's source lines, vim motions, and the
//! text a VISUAL selection covers. Pure functions, tested below.

use crate::typing;

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Cur {
    pub line: usize,
    pub col: usize,
    /// column j / k aim for (vim's sticky column)
    pub want: usize,
}

/// VISUAL in a file: anchor (line, col), linewise for V.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Sel {
    pub line: usize,
    pub col: usize,
    pub linewise: bool,
}

fn chars(lines: &[String], i: usize) -> Vec<char> {
    lines.get(i).map(|l| l.chars().collect()).unwrap_or_default()
}

fn last_col(cs: &[char]) -> usize {
    cs.len().saturating_sub(1)
}

/// Move by a vim key (h l w b e W B E 0 ^ $ j k G, space). Returns false for other keys.
pub fn step(lines: &[String], c: &mut Cur, key: char, count: usize) -> bool {
    let n = lines.len();
    if n == 0 {
        return "hjklwbeWBE0^$G ".contains(key);
    }
    let count = count.max(1);
    match key {
        'j' | 'k' => {
            c.line = if key == 'j' { (c.line + count).min(n - 1) } else { c.line.saturating_sub(count) };
            c.col = c.want.min(last_col(&chars(lines, c.line)));
            return true;
        }
        'G' => {
            c.line = n - 1;
            c.col = 0;
        }
        'w' | 'W' | 'e' | 'E' => {
            for _ in 0..count {
                let cs = chars(lines, c.line);
                let t = typing::motion(&cs, c.col, key, 1);
                // past the end of the line: on to the next line's first word
                let stuck = if "eE".contains(key) { t <= c.col } else { t >= cs.len() };
                if stuck && c.line + 1 < n {
                    c.line += 1;
                    let next = chars(lines, c.line);
                    c.col = typing::first_non_blank(&next);
                    if "eE".contains(key) {
                        c.col = typing::motion(&next, c.col, key, 1).min(last_col(&next));
                    }
                } else {
                    c.col = t.min(last_col(&cs));
                }
            }
        }
        'b' | 'B' => {
            for _ in 0..count {
                // at (or before) the line's first word: on to the previous line
                if c.col <= typing::first_non_blank(&chars(lines, c.line)) && c.line > 0 {
                    c.line -= 1;
                    let cs = chars(lines, c.line);
                    c.col = typing::motion(&cs, cs.len(), key, 1).min(last_col(&cs));
                } else {
                    let cs = chars(lines, c.line);
                    c.col = typing::motion(&cs, c.col, key, 1);
                }
            }
        }
        'h' | 'l' | ' ' | '0' | '^' | '$' => {
            let cs = chars(lines, c.line);
            c.col = typing::motion(&cs, c.col, key, count).min(last_col(&cs));
        }
        _ => return false,
    }
    c.want = c.col;
    true
}

/// Char range of line `i` inside the selection from `s` to `c` (end exclusive),
/// None if the line is outside it.
pub fn line_range(lines: &[String], s: &Sel, c: &Cur, i: usize) -> Option<(usize, usize)> {
    let (a, z) = if (s.line, s.col) <= (c.line, c.col) { ((s.line, s.col), (c.line, c.col)) } else { ((c.line, c.col), (s.line, s.col)) };
    if i < a.0 || i > z.0 {
        return None;
    }
    let len = chars(lines, i).len();
    if s.linewise {
        return Some((0, len));
    }
    let from = if i == a.0 { a.1 } else { 0 };
    let to = if i == z.0 { (z.1 + 1).min(len) } else { len };
    Some((from.min(len), to))
}

/// The text a selection covers (lines joined with newlines).
pub fn selected(lines: &[String], s: &Sel, c: &Cur) -> String {
    let (lo, hi) = (s.line.min(c.line), s.line.max(c.line));
    (lo..=hi.min(lines.len().saturating_sub(1)))
        .filter_map(|i| line_range(lines, s, c, i).map(|(a, z)| chars(lines, i)[a..z].iter().collect::<String>()))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ls(s: &str) -> Vec<String> {
        s.lines().map(str::to_owned).collect()
    }

    #[test]
    fn motions_cross_lines() {
        let l = ls("one two\n\n  three four");
        let mut c = Cur::default();
        step(&l, &mut c, 'w', 1);
        assert_eq!((c.line, c.col), (0, 4));
        step(&l, &mut c, 'w', 1);
        assert_eq!((c.line, c.col), (1, 0));
        step(&l, &mut c, 'w', 1);
        assert_eq!((c.line, c.col), (2, 2));
        step(&l, &mut c, 'b', 1);
        assert_eq!(c.line, 1);
        step(&l, &mut c, 'k', 1);
        step(&l, &mut c, '$', 1);
        assert_eq!((c.line, c.col), (0, 6));
        // sticky column: through the empty line and back out
        step(&l, &mut c, 'j', 2);
        assert_eq!((c.line, c.col), (2, 6));
    }

    #[test]
    fn selections() {
        let l = ls("abc\ndef\nghi");
        let c = Cur { line: 2, col: 0, want: 0 };
        assert_eq!(selected(&l, &Sel { line: 0, col: 1, linewise: false }, &c), "bc\ndef\ng");
        assert_eq!(selected(&l, &Sel { line: 1, col: 2, linewise: true }, &c), "def\nghi");
        assert_eq!(line_range(&l, &Sel { line: 0, col: 1, linewise: false }, &c, 1), Some((0, 3)));
    }
}
