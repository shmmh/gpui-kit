use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation as _;

#[derive(Clone, Copy)]
enum CharacterKind {
    Word,
    Whitespace,
    Newline,
    Other,
}

impl From<char> for CharacterKind {
    fn from(character: char) -> Self {
        if character == '_'
            || character.is_ascii_alphanumeric()
            || matches!(character, '\u{00C0}'..='\u{024F}' | '\u{0400}'..='\u{04FF}' | '\u{1E00}'..='\u{1EFF}' | '\u{0300}'..='\u{036F}')
        {
            Self::Word
        } else if matches!(character, '\n' | '\r') {
            Self::Newline
        } else if character.is_whitespace() {
            Self::Whitespace
        } else {
            Self::Other
        }
    }
}

pub(crate) fn word_range_from_chars(
    offset: usize,
    character: char,
    previous: impl Iterator<Item = char>,
    following: impl Iterator<Item = char>,
) -> Range<usize> {
    let kind = CharacterKind::from(character);
    let connects = |next| {
        matches!(
            (kind, CharacterKind::from(next)),
            (CharacterKind::Word, CharacterKind::Word)
                | (CharacterKind::Whitespace, CharacterKind::Whitespace)
        )
    };
    let start = previous
        .take(128)
        .take_while(|character| connects(*character))
        .fold(offset, |offset, character| offset - character.len_utf8());
    let end = following
        .take(128)
        .take_while(|character| connects(*character))
        .fold(offset + character.len_utf8(), |offset, character| {
            offset + character.len_utf8()
        });
    start..end
}

pub(crate) fn word_range_at(text: &str, offset: usize) -> Option<Range<usize>> {
    let offset = clip_offset_left(text, offset);
    let character = text[offset..].chars().next()?;
    let end = offset + character.len_utf8();
    Some(word_range_from_chars(
        offset,
        character,
        text[..offset].chars().rev(),
        text[end..].chars(),
    ))
}

/// Where a word move or delete going backwards through `text` stops.
///
/// Spaces before the caret go along with the word before them. ASCII
/// punctuation always ends a word, `_` included, so `user_id:42` is taken apart
/// as `42`, `:`, `id`, `_`, `user`, and a run like `://` goes in one step. The
/// double-click word stays wider: there `user_id` is still one word.
pub(crate) fn previous_word_stop(text: &str) -> usize {
    let text = text.trim_end();
    if text.ends_with(|character: char| character.is_ascii_punctuation()) {
        return text
            .trim_end_matches(|character: char| character.is_ascii_punctuation())
            .len();
    }
    text.split_word_bound_indices()
        .next_back()
        .map_or(0, |(start, word)| {
            start
                + word
                    .rfind(|character: char| character.is_ascii_punctuation())
                    .map_or(0, |punctuation| punctuation + 1)
        })
}

/// Where a word move or delete going forwards through `text` stops. See
/// [`previous_word_stop`].
pub(crate) fn next_word_stop(text: &str) -> usize {
    let word = text.trim_start();
    let spaces = text.len() - word.len();
    if word.starts_with(|character: char| character.is_ascii_punctuation()) {
        let rest = word.trim_start_matches(|character: char| character.is_ascii_punctuation());
        return spaces + word.len() - rest.len();
    }
    word.split_word_bounds().next().map_or(text.len(), |word| {
        spaces
            + word
                .find(|character: char| character.is_ascii_punctuation())
                .unwrap_or(word.len())
    })
}

pub(crate) fn line_range_at(text: &str, offset: usize) -> Range<usize> {
    let offset = clip_offset_left(text, offset);
    let start = text[..offset].rfind('\n').map_or(0, |newline| newline + 1);
    let end = text[offset..]
        .find('\n')
        .map_or(text.len(), |newline| offset + newline);
    start..end
}

fn clip_offset_left(text: &str, offset: usize) -> usize {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

#[cfg(test)]
mod word_stop_tests {
    use super::{next_word_stop, previous_word_stop};

    /// Every stop from the end of `text` to its start, as what's left each time.
    fn backwards(text: &str) -> Vec<&str> {
        let mut left = text;
        let mut stops = Vec::new();
        while !left.is_empty() {
            left = &left[..previous_word_stop(left)];
            stops.push(left);
        }
        stops
    }

    /// Every stop from the start of `text` to its end, as what's left each time.
    fn forwards(text: &str) -> Vec<&str> {
        let mut right = text;
        let mut stops = Vec::new();
        while !right.is_empty() {
            right = &right[next_word_stop(right)..];
            stops.push(right);
        }
        stops
    }

    #[test]
    fn punctuation_ends_a_word_going_backwards() {
        assert_eq!(
            backwards("user_id:42"),
            ["user_id:", "user_id", "user_", "user", ""]
        );
        assert_eq!(backwards("a-b"), ["a-", "a", ""]);
        assert_eq!(backwards("api.example"), ["api.", "api", ""]);
    }

    #[test]
    fn punctuation_ends_a_word_going_forwards() {
        assert_eq!(forwards("user_id:42"), ["_id:42", "id:42", ":42", "42", ""]);
    }

    #[test]
    fn a_run_of_punctuation_goes_in_one_step() {
        assert_eq!(backwards("https://x"), ["https://", "https", ""]);
        assert_eq!(forwards("a://b"), ["://b", "b", ""]);
        assert_eq!(backwards("{{base}}"), ["{{base", "{{", ""]);
    }

    #[test]
    fn spaces_go_along_with_the_word_next_to_them() {
        assert_eq!(backwards("one two  "), ["one ", ""]);
        assert_eq!(forwards("  one two"), [" two", ""]);
        assert_eq!(backwards("one :  "), ["one ", ""]);
        assert_eq!(previous_word_stop("   "), 0);
        assert_eq!(next_word_stop("   "), 3);
    }

    #[test]
    fn words_outside_ascii_keep_their_own_boundaries() {
        assert_eq!(
            backwards("r\u{f6}k_\u{ee}le"),
            ["r\u{f6}k_", "r\u{f6}k", ""]
        );
        assert_eq!(backwards("\u{4e2d}\u{6587}"), ["\u{4e2d}", ""]);
        assert_eq!(backwards("cafe\u{301}"), [""]);
        assert_eq!(backwards("a\u{1f389}"), ["a", ""]);
    }
}
