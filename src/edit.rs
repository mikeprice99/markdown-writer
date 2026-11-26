//! Text changes made by the toolbar and shortcuts. All positions are character indexes.

pub fn byte_at(s: &str, ci: usize) -> usize {
    s.char_indices().nth(ci).map(|(b, _)| b).unwrap_or(s.len())
}

pub fn char_at(s: &str, bi: usize) -> usize {
    s[..bi.min(s.len())].chars().count()
}

pub struct Change {
    pub sel: (usize, usize),
}

/// Put `pre`/`post` around the selection, or take them away if already there.
pub fn wrap(text: &mut String, sel: (usize, usize), pre: &str, post: &str, placeholder: &str) -> Change {
    let (a, b) = (sel.0.min(sel.1), sel.0.max(sel.1));
    let ba = byte_at(text, a);
    let bb = byte_at(text, b);
    let pl = pre.chars().count();
    let ql = post.chars().count();
    // Already wrapped just outside the selection?
    if ba >= pre.len() && text[..ba].ends_with(pre) && text[bb..].starts_with(post) {
        text.replace_range(bb..bb + post.len(), "");
        text.replace_range(ba - pre.len()..ba, "");
        return Change { sel: (a - pl, b - pl) };
    }
    // Selection itself includes the markers?
    let inner = &text[ba..bb];
    if inner.len() >= pre.len() + post.len() && inner.starts_with(pre) && inner.ends_with(post) && !inner.is_empty() {
        let stripped = inner[pre.len()..inner.len() - post.len()].to_string();
        let n = stripped.chars().count();
        text.replace_range(ba..bb, &stripped);
        return Change { sel: (a, a + n) };
    }
    if a == b {
        let ins = format!("{pre}{placeholder}{post}");
        text.insert_str(ba, &ins);
        let n = placeholder.chars().count();
        Change { sel: (a + pl, a + pl + n) }
    } else {
        text.insert_str(bb, post);
        text.insert_str(ba, pre);
        let _ = ql;
        Change { sel: (a + pl, b + pl) }
    }
}

/// Character range of the lines touched by the selection: (first line start, last line end).
fn line_span(text: &str, a: usize, b: usize) -> (usize, usize) {
    let ba = byte_at(text, a);
    let bb = byte_at(text, b);
    let start = text[..ba].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let end = text[bb..].find('\n').map(|i| bb + i).unwrap_or(text.len());
    (start, end)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Block {
    Heading(u8),
    Paragraph,
    Bullet,
    Numbered,
    Task,
    Quote,
}

fn strip_block(line: &str) -> (&str, &str) {
    // returns (indent, content without block marker)
    let indent_len = line.len() - line.trim_start_matches([' ', '\t']).len();
    let (indent, rest) = line.split_at(indent_len);
    let (kind, _, cs) = crate::markdown::classify(line, false);
    use crate::markdown::LineKind::*;
    match kind {
        Heading(_) | Bullet | Ordered | Task(_) | Quote => (indent, &line[cs.min(line.len())..]),
        _ => (indent, rest),
    }
}

fn current_block(line: &str) -> Option<Block> {
    use crate::markdown::LineKind::*;
    match crate::markdown::classify(line, false).0 {
        Heading(n) => Some(Block::Heading(n)),
        Bullet => Some(Block::Bullet),
        Ordered => Some(Block::Numbered),
        Task(_) => Some(Block::Task),
        Quote => Some(Block::Quote),
        _ => None,
    }
}

/// Turn the selected lines into the given kind of block (or back to plain text if they already are).
pub fn set_block(text: &mut String, sel: (usize, usize), block: Block) -> Change {
    let (a, b) = (sel.0.min(sel.1), sel.0.max(sel.1));
    let (s, e) = line_span(text, a, b);
    let region = text[s..e].to_string();
    let lines: Vec<&str> = region.split('\n').collect();
    let all_same = lines.iter().filter(|l| !l.trim().is_empty()).all(|l| current_block(l) == Some(block));
    let mut out = Vec::new();
    let mut n = 0;
    for l in &lines {
        if l.trim().is_empty() && lines.len() > 1 {
            out.push(l.to_string());
            continue;
        }
        let (indent, content) = strip_block(l);
        n += 1;
        let marker = if all_same || block == Block::Paragraph {
            String::new()
        } else {
            match block {
                Block::Heading(h) => format!("{} ", "#".repeat(h as usize)),
                Block::Bullet => "- ".into(),
                Block::Numbered => format!("{n}. "),
                Block::Task => "- [ ] ".into(),
                Block::Quote => "> ".into(),
                Block::Paragraph => String::new(),
            }
        };
        let indent = if matches!(block, Block::Heading(_)) && !all_same { "" } else { indent };
        out.push(format!("{indent}{marker}{content}"));
    }
    let new_region = out.join("\n");
    let old_chars = region.chars().count();
    let new_chars = new_region.chars().count();
    let sc = char_at(text, s);
    text.replace_range(s..e, &new_region);
    let _ = old_chars;
    if a == b {
        // keep the cursor at the end of the (single) line
        Change { sel: (sc + new_chars, sc + new_chars) }
    } else {
        Change { sel: (sc, sc + new_chars) }
    }
}

/// Insert a block of text on its own lines at the cursor.
pub fn insert_block(text: &mut String, at: usize, block: &str, cursor_offset: usize) -> Change {
    let bi = byte_at(text, at);
    let line_start = text[..bi].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let line_end = text[bi..].find('\n').map(|i| bi + i).unwrap_or(text.len());
    let line_empty = text[line_start..line_end].trim().is_empty();
    let (pos, prefix) = if line_empty { (line_start, "") } else { (line_end, "\n\n") };
    let ins = format!("{prefix}{block}\n");
    let pc = char_at(text, pos);
    text.insert_str(pos, &ins);
    let c = pc + prefix.chars().count() + cursor_offset;
    Change { sel: (c, c) }
}

/// What Enter should do inside a list: continue it, or end it on an empty item.
pub fn list_enter(text: &mut String, at: usize) -> Option<Change> {
    let bi = byte_at(text, at);
    let line_start = text[..bi].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let line_end = text[bi..].find('\n').map(|i| bi + i).unwrap_or(text.len());
    let line = &text[line_start..line_end];
    let (kind, indent, cs) = crate::markdown::classify(line, false);
    use crate::markdown::LineKind::*;
    let next_marker = match kind {
        Bullet => line[indent..cs].to_string(),
        Task(_) => format!("{}[ ] ", &line[indent..indent + 2]),
        Quote => "> ".to_string(),
        Ordered => {
            let digits: String = line[indent..].chars().take_while(|c| c.is_ascii_digit()).collect();
            let n: u64 = digits.parse().unwrap_or(1);
            let delim = &line[indent + digits.len()..indent + digits.len() + 1];
            format!("{}{} ", n + 1, delim)
        }
        _ => return None,
    };
    if bi < line_start + cs {
        return None;
    }
    if line[cs..].trim().is_empty() {
        // Empty item: end the list by clearing the marker.
        let lc = char_at(text, line_start);
        text.replace_range(line_start..line_end, "");
        return Some(Change { sel: (lc, lc) });
    }
    let ins = format!("\n{}{}", &line[..indent], next_marker);
    text.insert_str(bi, &ins);
    let c = at + ins.chars().count();
    Some(Change { sel: (c, c) })
}

/// Flip a task line between done and not done.
pub fn toggle_task(text: &mut String, line_start_char: usize) {
    let bs = byte_at(text, line_start_char);
    let line_end = text[bs..].find('\n').map(|i| bs + i).unwrap_or(text.len());
    let line = &text[bs..line_end];
    let (kind, indent, _) = crate::markdown::classify(line, false);
    if let crate::markdown::LineKind::Task(done) = kind {
        let p = bs + indent + 3;
        text.replace_range(p..p + 1, if done { " " } else { "x" });
    }
}


use crate::markdown::{self, LineKind};

fn line_of(lines: &[markdown::LineInfo], c: usize) -> Option<&markdown::LineInfo> {
    lines.iter().find(|l| c >= l.start_char && c <= l.start_char + l.char_len)
}

fn delete_chars(text: &mut String, a: usize, b: usize) {
    let (ba, bb) = (byte_at(text, a), byte_at(text, b));
    text.replace_range(ba..bb, "");
}

fn has_hidden_marker(l: &markdown::LineInfo) -> bool {
    matches!(l.kind, LineKind::Heading(_) | LineKind::Bullet | LineKind::Task(_) | LineKind::Quote | LineKind::Ordered)
        && l.content_start > l.indent
}

/// Remove formatting pairs left empty after deleting, such as `****`.
pub fn cleanup_empty(text: &mut String, cursor: usize) -> Option<usize> {
    let mut cur = cursor;
    let mut changed = false;
    'outer: loop {
        let lines = markdown::lines(text);
        for l in &lines {
            if matches!(l.kind, LineKind::Code | LineKind::Fence | LineKind::Rule | LineKind::Table) {
                continue;
            }
            let raw = &text[l.range.clone()];
            for pat in ["****", "~~~~", "[]()"] {
                if let Some(off) = raw.find(pat) {
                    let ci = l.start_char + raw[..off].chars().count();
                    let len = pat.chars().count();
                    delete_chars(text, ci, ci + len);
                    if cur > ci {
                        cur -= (cur - ci).min(len);
                    }
                    changed = true;
                    continue 'outer;
                }
            }
        }
        break;
    }
    changed.then_some(cur)
}

/// Indent (or outdent) a list line by two spaces.
pub fn indent_line(text: &mut String, c: usize, outdent: bool) -> Option<Change> {
    let lines = markdown::lines(text);
    let l = line_of(&lines, c)?;
    if !matches!(l.kind, LineKind::Bullet | LineKind::Task(_) | LineKind::Ordered) {
        return None;
    }
    let bs = l.range.start;
    if outdent {
        let n = text[bs..].bytes().take(2).take_while(|b| *b == b' ').count();
        if n == 0 {
            return Some(Change { sel: (c, c) });
        }
        text.replace_range(bs..bs + n, "");
        Some(Change { sel: (c.saturating_sub(n).max(l.start_char), c.saturating_sub(n).max(l.start_char)) })
    } else {
        text.insert_str(bs, "  ");
        Some(Change { sel: (c + 2, c + 2) })
    }
}

/// Backspace that understands hidden Markdown symbols.
pub fn smart_backspace(text: &mut String, c: usize, mask: &[bool]) -> Option<Change> {
    if mask.len() != text.chars().count() || c == 0 {
        return None;
    }
    let lines = markdown::lines(text);
    let l = line_of(&lines, c)?.clone();
    let raw = text[l.range.clone()].to_string();
    let cs_chars = raw[..l.content_start.min(raw.len())].chars().count();
    // At the start of a heading, list item or quote: turn it back into normal text.
    if has_hidden_marker(&l) && c == l.start_char + cs_chars {
        if l.indent > 0 && matches!(l.kind, LineKind::Bullet | LineKind::Task(_) | LineKind::Ordered) {
            return indent_line(text, c, true);
        }
        delete_chars(text, l.start_char, l.start_char + cs_chars);
        return Some(Change { sel: (l.start_char, l.start_char) });
    }
    if mask[c - 1] {
        let mut a = c;
        while a > 0 && mask[a - 1] {
            a -= 1;
        }
        // A whole hidden line (a picture or a divider): remove it.
        if a == l.start_char && c == l.start_char + l.char_len {
            delete_chars(text, a, c);
            return Some(Change { sel: (a, a) });
        }
        if a == 0 {
            return Some(Change { sel: (c, c) });
        }
        delete_chars(text, a - 1, a);
        let mut cur = c - 1;
        if let Some(n) = cleanup_empty(text, cur) {
            cur = n;
        }
        return Some(Change { sel: (cur, cur) });
    }
    None
}

/// Forward delete that understands hidden Markdown symbols.
pub fn smart_delete(text: &mut String, c: usize, mask: &[bool]) -> Option<Change> {
    let len = text.chars().count();
    if mask.len() != len || c >= len {
        return None;
    }
    let lines = markdown::lines(text);
    let l = line_of(&lines, c)?.clone();
    if mask[c] {
        let mut b = c;
        while b < len && mask[b] {
            b += 1;
        }
        if c == l.start_char && b == l.start_char + l.char_len {
            delete_chars(text, c, b);
            return Some(Change { sel: (c, c) });
        }
        if b < len {
            delete_chars(text, b, b + 1);
        }
        let cur = cleanup_empty(text, c).unwrap_or(c);
        return Some(Change { sel: (cur, cur) });
    }
    // Joining the next line: drop its hidden heading / list symbol too.
    if c == l.start_char + l.char_len {
        if let Some(next) = lines.iter().find(|n| n.start_char == c + 1) {
            if has_hidden_marker(next) && next.kind != LineKind::Ordered {
                let raw = &text[next.range.clone()];
                let cs = raw[..next.content_start.min(raw.len())].chars().count();
                delete_chars(text, c, c + 1 + cs);
                return Some(Change { sel: (c, c) });
            }
        }
    }
    None
}

/// Enter at the very start of a heading or quote: open a normal line above it.
pub fn block_start_enter(text: &mut String, c: usize) -> Option<Change> {
    let lines = markdown::lines(text);
    let l = line_of(&lines, c)?;
    if !matches!(l.kind, LineKind::Heading(_)) {
        return None;
    }
    let raw = &text[l.range.clone()];
    let cs = raw[..l.content_start.min(raw.len())].chars().count();
    if c != l.start_char + cs || cs == 0 || raw[l.content_start.min(raw.len())..].trim().is_empty() {
        return None;
    }
    let b = l.range.start;
    text.insert(b, '\n');
    Some(Change { sel: (c + 1, c + 1) })
}

fn table_line(lines: &[markdown::LineInfo], text: &str, c: usize) -> Option<markdown::LineInfo> {
    let l = line_of(lines, c)?;
    (l.kind == LineKind::Table && !markdown::is_table_divider(&text[l.range.clone()])).then(|| l.clone())
}

fn empty_row(raw: &str) -> String {
    let cols = markdown::pipe_positions(raw).len().saturating_sub(1).max(1);
    format!("|{}", "   |".repeat(cols))
}

/// Enter inside a table adds a new row below.
pub fn table_enter(text: &mut String, c: usize) -> Option<Change> {
    let lines = markdown::lines(text);
    let l = table_line(&lines, text, c)?;
    let row = empty_row(&text[l.range.clone()]);
    let end_char = l.start_char + l.char_len;
    text.insert_str(l.range.end, &format!("\n{row}"));
    Some(Change { sel: (end_char + 3, end_char + 3) })
}

/// Tab inside a table moves to the next cell (adding a row at the end).
pub fn table_tab(text: &mut String, c: usize, back: bool) -> Option<Change> {
    let lines = markdown::lines(text);
    let l = table_line(&lines, text, c)?;
    let raw = text[l.range.clone()].to_string();
    let pipes: Vec<usize> = markdown::pipe_positions(&raw).iter().map(|b| raw[..*b].chars().count()).collect();
    let rel = c - l.start_char;
    let cell_start = |p: usize| l.start_char + p + 1 + usize::from(raw.chars().nth(p + 1) == Some(' '));
    if back {
        let before: Vec<&usize> = pipes.iter().filter(|p| **p < rel).collect();
        if before.len() >= 2 {
            let p = *before[before.len() - 2];
            return Some(Change { sel: (cell_start(p), cell_start(p)) });
        }
        return Some(Change { sel: (c, c) });
    }
    if let Some(&p) = pipes.iter().find(|p| **p >= rel) {
        if pipes.iter().any(|q| *q > p) {
            return Some(Change { sel: (cell_start(p), cell_start(p)) });
        }
    }
    // Next row, skipping the header line.
    let idx = lines.iter().position(|x| x.start_char == l.start_char)?;
    let mut j = idx + 1;
    while j < lines.len() && lines[j].kind == LineKind::Table {
        let r = &text[lines[j].range.clone()];
        if !markdown::is_table_divider(r) {
            let first = markdown::pipe_positions(r).first().map(|b| r[..*b].chars().count()).unwrap_or(0);
            let pos = lines[j].start_char + first + 1 + usize::from(r[first + 1..].starts_with(' '));
            return Some(Change { sel: (pos, pos) });
        }
        j += 1;
    }
    table_enter(text, c)
}

/// Add a column to the table around the cursor.
pub fn table_add_column(text: &mut String, c: usize) -> Option<Change> {
    let lines = markdown::lines(text);
    let idx = lines.iter().position(|l| c >= l.start_char && c <= l.start_char + l.char_len)?;
    if lines[idx].kind != LineKind::Table {
        return None;
    }
    let mut s = idx;
    while s > 0 && lines[s - 1].kind == LineKind::Table {
        s -= 1;
    }
    let mut e = idx;
    while e + 1 < lines.len() && lines[e + 1].kind == LineKind::Table {
        e += 1;
    }
    for i in (s..=e).rev() {
        let r = &text[lines[i].range.clone()];
        let add = if markdown::is_table_divider(r) { " --- |" } else { "   |" };
        let end = lines[i].range.end;
        let trimmed_end = if r.trim_end().ends_with('|') { end } else { text.insert(end, '|'); end + 1 };
        text.insert_str(trimmed_end, add);
    }
    Some(Change { sel: (c, c) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_and_unwrap() {
        let mut t = String::from("hello world");
        let c = wrap(&mut t, (0, 5), "**", "**", "");
        assert_eq!(t, "**hello** world");
        let c2 = wrap(&mut t, c.sel, "**", "**", "");
        assert_eq!(t, "hello world");
        assert_eq!(c2.sel, (0, 5));
    }

    #[test]
    fn headings_toggle() {
        let mut t = String::from("Title\nmore");
        set_block(&mut t, (2, 2), Block::Heading(1));
        assert_eq!(t, "# Title\nmore");
        set_block(&mut t, (2, 2), Block::Heading(2));
        assert_eq!(t, "## Title\nmore");
        set_block(&mut t, (2, 2), Block::Heading(2));
        assert_eq!(t, "Title\nmore");
    }

    #[test]
    fn list_continues() {
        let mut t = String::from("- one");
        let c = list_enter(&mut t, 5).unwrap();
        assert_eq!(t, "- one\n- ");
        list_enter(&mut t, c.sel.0).unwrap();
        assert_eq!(t, "- one\n");
        let mut t = String::from("3. x");
        list_enter(&mut t, 4).unwrap();
        assert_eq!(t, "3. x\n4. ");
    }

    #[test]
    fn hidden_backspace() {
        // "x**b**": cursor after the hidden opening stars deletes the x.
        let mut t = String::from("x**b**");
        let mask = [false, true, true, false, true, true];
        let c = smart_backspace(&mut t, 3, &mask).unwrap();
        assert_eq!(t, "**b**");
        assert_eq!(c.sel, (2, 2));
        // At the start of a heading: becomes normal text.
        let mut t = String::from("# Title");
        let mask = [true, true, false, false, false, false, false];
        smart_backspace(&mut t, 2, &mask).unwrap();
        assert_eq!(t, "Title");
    }

    #[test]
    fn empty_pairs_removed() {
        let mut t = String::from("a **** b");
        assert_eq!(cleanup_empty(&mut t, 6), Some(2));
        assert_eq!(t, "a  b");
    }

    #[test]
    fn table_rows_and_cells() {
        let mut t = String::from("| a | b |\n| - | - |\n| c | d |");
        let ch = table_tab(&mut t, 2, false).unwrap();
        assert_eq!(ch.sel, (6, 6));
        let ch = table_tab(&mut t, 6, false).unwrap();
        assert_eq!(&t[byte_at(&t, ch.sel.0)..byte_at(&t, ch.sel.0) + 1], "c");
        table_enter(&mut t, 2);
        assert!(t.starts_with("| a | b |\n|   |   |"));
    }

    #[test]
    fn task_toggles() {
        let mut t = String::from("a\n- [ ] do it");
        toggle_task(&mut t, 2);
        assert_eq!(t, "a\n- [x] do it");
    }
}
