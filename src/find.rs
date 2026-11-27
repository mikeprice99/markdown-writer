//! Finding and replacing text. Positions are character indices, the same
//! units the editor's cursor uses.

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Options {
    pub match_case: bool,
    pub whole_word: bool,
}

fn fold(c: char, match_case: bool) -> char {
    if match_case {
        c
    } else {
        c.to_lowercase().next().unwrap_or(c)
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Every match of `needle` in `text`, as character ranges `(start, end)`,
/// in order and never overlapping.
pub fn find_all(text: &str, needle: &str, opts: Options) -> Vec<(usize, usize)> {
    let hay: Vec<char> = text.chars().map(|c| fold(c, opts.match_case)).collect();
    let pat: Vec<char> = needle.chars().map(|c| fold(c, opts.match_case)).collect();
    let mut out = Vec::new();
    if pat.is_empty() || pat.len() > hay.len() {
        return out;
    }
    let mut i = 0;
    while i + pat.len() <= hay.len() {
        let end = i + pat.len();
        let whole = !opts.whole_word || ((i == 0 || !is_word(hay[i - 1])) && (end == hay.len() || !is_word(hay[end])));
        if hay[i..end] == pat[..] && whole {
            out.push((i, end));
            i = end;
        } else {
            i += 1;
        }
    }
    out
}

/// The first match starting at or after `from`, wrapping around to the top.
pub fn next(matches: &[(usize, usize)], from: usize) -> Option<(usize, usize)> {
    matches.iter().find(|m| m.0 >= from).or_else(|| matches.first()).copied()
}

/// The last match ending at or before `to`, wrapping around to the bottom.
pub fn prev(matches: &[(usize, usize)], to: usize) -> Option<(usize, usize)> {
    matches.iter().rev().find(|m| m.1 <= to).or_else(|| matches.last()).copied()
}

/// Replace every match. Returns the new text and how many were replaced.
pub fn replace_all(text: &str, needle: &str, with: &str, opts: Options) -> (String, usize) {
    let matches = find_all(text, needle, opts);
    if matches.is_empty() {
        return (text.to_string(), 0);
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for &(s, e) in &matches {
        out.extend(&chars[at..s]);
        out.push_str(with);
        at = e;
    }
    out.extend(&chars[at..]);
    (out, matches.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANY: Options = Options {
        match_case: false,
        whole_word: false,
    };

    #[test]
    fn finds_ignoring_case_by_default() {
        assert_eq!(find_all("Cat cat CAT", "cat", ANY), vec![(0, 3), (4, 7), (8, 11)]);
        let case = Options { match_case: true, ..ANY };
        assert_eq!(find_all("Cat cat CAT", "cat", case), vec![(4, 7)]);
    }

    #[test]
    fn whole_words_only() {
        let word = Options { whole_word: true, ..ANY };
        assert_eq!(find_all("cat concat cat_x cat.", "cat", word), vec![(0, 3), (17, 20)]);
    }

    #[test]
    fn character_positions_and_no_overlaps() {
        assert_eq!(find_all("héllo héllo", "llo", ANY), vec![(2, 5), (8, 11)]);
        assert_eq!(find_all("aaaa", "aa", ANY), vec![(0, 2), (2, 4)]);
        assert!(find_all("abc", "", ANY).is_empty());
    }

    #[test]
    fn next_and_previous_wrap_around() {
        let m = [(0, 2), (5, 7), (10, 12)];
        assert_eq!(next(&m, 3), Some((5, 7)));
        assert_eq!(next(&m, 11), Some((0, 2)));
        assert_eq!(prev(&m, 5), Some((0, 2)));
        assert_eq!(prev(&m, 1), Some((10, 12)));
        assert_eq!(next(&[], 0), None);
    }

    #[test]
    fn replaces_every_match() {
        assert_eq!(replace_all("one two one", "one", "1", ANY), ("1 two 1".to_string(), 2));
        assert_eq!(replace_all("a a", "a", "aa", ANY), ("aa aa".to_string(), 2));
        assert_eq!(replace_all("abc", "x", "y", ANY), ("abc".to_string(), 0));
    }
}
