//! Text preparation: make one line, and split into pieces.

/// Joins the text into one line. Each run of whitespace (spaces, tabs,
/// line breaks) becomes one space. Leading whitespace is removed. If the
/// input ends with whitespace, the result ends with one space, so that a
/// trailing space from Handy is kept.
///
/// One line matters for two reasons: a typed line break is the Enter key,
/// which submits a prompt, and Claude Code folds a paste with more than
/// two line breaks into a "[Pasted text]" box.
pub fn normalize(input: &str) -> String {
    // Control characters (an ESC or DEL from a broken answer would become a
    // key with a special meaning) and invisible zero-width characters are
    // dropped. Whitespace is handled below.
    let clean: String = input
        .chars()
        .filter(|c| c.is_whitespace() || !(c.is_control() || is_invisible(*c)))
        .collect();
    let input = clean.as_str();
    let mut out = input.split_whitespace().collect::<Vec<_>>().join(" ");
    if !out.is_empty() && input.ends_with(char::is_whitespace) {
        out.push(' ');
    }
    out
}

/// Zero-width characters: U+200B to U+200D, U+2060 and U+FEFF.
fn is_invisible(c: char) -> bool {
    matches!(c, '\u{200B}'..='\u{200D}' | '\u{2060}' | '\u{FEFF}')
}

/// Splits the text into pieces of at most `size` characters. A split never
/// cuts a multi-byte character. `size` 0 is read as 1.
pub fn chunks(text: &str, size: usize) -> Vec<&str> {
    let size = size.max(1);
    let mut out = Vec::new();
    let mut start = 0;
    let mut count = 0;
    for (i, _) in text.char_indices() {
        if count == size {
            out.push(&text[start..i]);
            start = i;
            count = 0;
        }
        count += 1;
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_joins_lines_and_spaces() {
        assert_eq!(normalize("a\n\nb\tc   d"), "a b c d");
    }

    #[test]
    fn normalize_trims_start_keeps_one_trailing_space() {
        assert_eq!(normalize("  hi there \n"), "hi there ");
        assert_eq!(normalize("hi"), "hi");
    }

    #[test]
    fn normalize_drops_control_and_zero_width() {
        assert_eq!(normalize("a\x1bb\x7fc\x08d"), "abcd");
        assert_eq!(normalize("a\u{200b}b\u{feff}c\u{200d}d"), "abcd");
        assert_eq!(normalize("a\x1b\nb\tc"), "a b c");
        assert_eq!(normalize("hi\u{200b} "), "hi ");
        assert_eq!(normalize("\x1b\u{200b}"), "");
        assert_eq!(normalize("héllo 😀"), "héllo 😀");
    }

    #[test]
    fn normalize_empty_and_blank() {
        assert_eq!(normalize(""), "");
        assert_eq!(normalize(" \n\t "), "");
    }

    #[test]
    fn chunks_split_by_chars() {
        assert_eq!(chunks("abcdefg", 3), vec!["abc", "def", "g"]);
        assert_eq!(chunks("abc", 3), vec!["abc"]);
        assert_eq!(chunks("", 3), Vec::<&str>::new());
    }

    #[test]
    fn chunks_never_cut_multibyte_chars() {
        let text = "héllo wörld 😀 ok";
        for size in 1..8 {
            let parts = chunks(text, size);
            assert_eq!(parts.concat(), text);
            assert!(parts.iter().all(|p| p.chars().count() <= size));
        }
    }

    #[test]
    fn chunks_zero_size_means_one() {
        assert_eq!(chunks("ab", 0), vec!["a", "b"]);
    }
}
