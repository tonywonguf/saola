//! XKB keyboard maps for the virtual keyboard.
//!
//! A typing map gives each different character of the text its own key, so
//! that one key press makes one character with no modifier. A paste map has
//! only Control, Shift and the V key.
//!
//! XKB key codes are the Linux evdev codes plus 8. The virtual keyboard
//! protocol sends evdev codes.

use std::collections::HashMap;
use std::fmt::Write;

use xkbcommon::xkb;

/// The evdev key codes that a typing map uses. Each one is a normal
/// letter, digit or punctuation position. Apps such as Ghostty read some
/// key codes as physical keys (F1, Escape, Tab, Enter, arrows, Ctrl, Shift)
/// whatever keysym the map gives them, so those codes are never used. The
/// e2e test `probe_keycodes` measured this list.
pub const TEXT_CODES: &[u32] = &[
    2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, // 1 to =
    16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, // q to ]
    30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, // a to `
    43, 44, 45, 46, 47, 48, 49, 50, 51, 52, 53, // \ to /
    86, // the extra key next to left Shift on ISO keyboards
];
/// The maximum number of different characters in one typing map.
pub const MAX_CHARS: usize = TEXT_CODES.len();

/// A typing map: the XKB text and the evdev code for each character.
pub struct TypingMap {
    pub xkb: String,
    pub codes: HashMap<char, u32>,
}

/// Returns the XKB keysym name for a character, for example "a",
/// "exclam" or "U1F600".
pub fn keysym_name(c: char) -> String {
    let sym = xkb::utf32_to_keysym(c as u32);
    let name = if sym.raw() == 0 {
        String::new()
    } else {
        xkb::keysym_get_name(sym)
    };
    if name.is_empty() || name == "NoSymbol" {
        format!("U{:04X}", c as u32)
    } else {
        name
    }
}

fn header(out: &mut String, xkb_codes: impl Iterator<Item = u32>) {
    out.push_str("xkb_keymap {\nxkb_keycodes \"handy-type\" {\n  minimum = 8;\n  maximum = 255;\n");
    for code in xkb_codes {
        let _ = writeln!(out, "  <K{code}> = {code};");
    }
    out.push_str("};\n");
    out.push_str("xkb_types \"handy-type\" { include \"complete\" };\n");
    out.push_str("xkb_compatibility \"handy-type\" { include \"complete\" };\n");
}

/// Builds a typing map for the given characters on `TEXT_CODES`. Repeated
/// characters share one key. Panics if there are more than `MAX_CHARS`
/// different characters; split the text with `segments` first.
pub fn typing_map(chars: impl IntoIterator<Item = char>) -> TypingMap {
    typing_map_on(TEXT_CODES, chars)
}

/// Builds a typing map that puts the n-th different character on the n-th
/// evdev code of `evdev_codes`.
pub fn typing_map_on(evdev_codes: &[u32], chars: impl IntoIterator<Item = char>) -> TypingMap {
    let mut codes = HashMap::new();
    let mut order = Vec::new();
    for c in chars {
        if let std::collections::hash_map::Entry::Vacant(e) = codes.entry(c) {
            assert!(
                order.len() < evdev_codes.len(),
                "too many different characters for one keymap"
            );
            e.insert(evdev_codes[order.len()]);
            order.push(c);
        }
    }
    let mut out = String::new();
    header(&mut out, order.iter().map(|c| codes[c] + 8));
    out.push_str("xkb_symbols \"handy-type\" {\n");
    for c in &order {
        let _ = writeln!(
            out,
            "  key <K{}> {{ [ {} ] }};",
            codes[c] + 8,
            keysym_name(*c)
        );
    }
    out.push_str("};\n};\n");
    TypingMap { xkb: out, codes }
}

/// Splits the text into parts that each have at most `max` different
/// characters. Each part gets its own typing map.
pub fn segments(text: &str, max: usize) -> Vec<&str> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut start = 0;
    for (i, c) in text.char_indices() {
        if !seen.contains(&c) && seen.len() == max {
            out.push(&text[start..i]);
            start = i;
            seen.clear();
        }
        seen.insert(c);
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

/// A paste map: Control, Shift and V, with the masks to press them.
pub struct PasteMap {
    pub xkb: String,
    pub v_code: u32,
    pub ctrl_shift_mask: u32,
}

/// Builds the paste map. The masks come from compiling the map, so they do
/// not depend on a fixed modifier order.
pub fn paste_map() -> PasteMap {
    let mut out = String::new();
    header(&mut out, [9, 10, 11].into_iter());
    out.push_str(
        "xkb_symbols \"handy-type\" {\n  key <K9> { [ Control_L ] };\n  key <K10> { [ Shift_L ] };\n  key <K11> { [ v, V ] };\n  modifier_map Control { <K9> };\n  modifier_map Shift { <K10> };\n};\n};\n",
    );
    let keymap = compile(&out).expect("the paste keymap must compile");
    let ctrl = keymap.mod_get_index(xkb::MOD_NAME_CTRL);
    let shift = keymap.mod_get_index(xkb::MOD_NAME_SHIFT);
    PasteMap {
        xkb: out,
        v_code: 11 - 8,
        ctrl_shift_mask: (1 << ctrl) | (1 << shift),
    }
}

/// Compiles an XKB keymap text with libxkbcommon. Returns `None` if the
/// text is not a valid keymap.
pub fn compile(text: &str) -> Option<xkb::Keymap> {
    let ctx = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
    xkb::Keymap::new_from_string(
        &ctx,
        text.to_string(),
        xkb::KEYMAP_FORMAT_TEXT_V1,
        xkb::KEYMAP_COMPILE_NO_FLAGS,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Compiles a typing map and returns the text that each key makes.
    fn typed(map: &TypingMap, c: char) -> String {
        let keymap = compile(&map.xkb).expect("typing keymap must compile");
        let state = xkb::State::new(&keymap);
        state.key_get_utf8((map.codes[&c] + 8).into())
    }

    #[test]
    fn keysym_names() {
        assert_eq!(keysym_name('a'), "a");
        assert_eq!(keysym_name(' '), "space");
        assert_eq!(keysym_name('!'), "exclam");
        assert_eq!(keysym_name('😀'), "U1F600");
    }

    #[test]
    fn repeated_chars_share_one_key() {
        let map = typing_map("abca".chars());
        assert_eq!(map.codes.len(), 3);
        assert_eq!(map.codes[&'a'], TEXT_CODES[0]);
    }

    #[test]
    fn every_printable_ascii_char_types_itself() {
        let chars: Vec<char> = (0x20u8..0x7f).map(char::from).collect();
        for part in chars.chunks(MAX_CHARS) {
            let map = typing_map(part.iter().copied());
            for c in part {
                assert_eq!(typed(&map, *c), c.to_string(), "char {c:?}");
            }
        }
    }

    #[test]
    fn text_codes_are_unique_and_skip_special_keys() {
        let mut seen = std::collections::HashSet::new();
        assert!(TEXT_CODES.iter().all(|c| seen.insert(*c)));
        // Escape, Backspace, Tab, Enter, Ctrl, Shift, Alt, Space, Caps Lock, F1.
        for special in [1, 14, 15, 28, 29, 42, 54, 56, 57, 58, 59] {
            assert!(!TEXT_CODES.contains(&special), "code {special}");
        }
    }

    #[test]
    fn unicode_chars_type_themselves() {
        let text = "é ñ ü — “quoted” 😀 日本";
        let map = typing_map(text.chars());
        for c in text.chars() {
            assert_eq!(typed(&map, c), c.to_string(), "char {c:?}");
        }
    }

    #[test]
    fn largest_map_compiles() {
        let chars = (0..MAX_CHARS as u32).map(|i| char::from_u32(0x4e00 + i).unwrap());
        let map = typing_map(chars);
        assert!(compile(&map.xkb).is_some());
    }

    #[test]
    #[should_panic]
    fn too_many_chars_panics() {
        typing_map((0..=MAX_CHARS as u32).map(|i| char::from_u32(0x4e00 + i).unwrap()));
    }

    #[test]
    fn segments_limit_different_chars() {
        assert_eq!(segments("aabbccdd", 2), vec!["aabb", "ccdd"]);
        assert_eq!(segments("abcabc", 3), vec!["abcabc"]);
        assert_eq!(segments("", 3), Vec::<&str>::new());
        let text: String = (0..600u32)
            .map(|i| char::from_u32(0x4e00 + i).unwrap())
            .collect();
        let parts = segments(&text, MAX_CHARS);
        assert_eq!(parts.concat(), text);
        assert!(parts.iter().all(|p| p.chars().count() <= MAX_CHARS));
    }

    #[test]
    fn paste_map_presses_ctrl_shift_v() {
        let map = paste_map();
        let keymap = compile(&map.xkb).unwrap();
        let mut state = xkb::State::new(&keymap);
        state.update_mask(map.ctrl_shift_mask, 0, 0, 0, 0, 0);
        assert!(state.mod_name_is_active(xkb::MOD_NAME_CTRL, xkb::STATE_MODS_EFFECTIVE));
        assert!(state.mod_name_is_active(xkb::MOD_NAME_SHIFT, xkb::STATE_MODS_EFFECTIVE));
        assert_eq!(
            state.key_get_one_sym((map.v_code + 8).into()),
            xkb::Keysym::from(xkb::keysyms::KEY_V)
        );
    }
}
