pub(crate) const CONTEXT_SIDE: usize = 240;

pub(crate) fn selected_word(selection: &str) -> Option<&str> {
    let word = selection.trim().trim_matches([
        '"', '“', '”', '‘', '’', '\'', '(', ')', ',', '.', '!', '?', ':', ';',
    ]);
    (word.len() <= 64
        && word
            .split(['-', '\'', '’'])
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphabetic())))
    .then_some(word)
}

pub(crate) fn marked_sentence(text: &str, start: usize, word: &str) -> Option<String> {
    let (before, rest) = text.split_at_checked(start)?;
    let after = rest.strip_prefix(word)?;
    let is_letter = |c: char| c.is_ascii_alphanumeric() || c == '_';
    if before.ends_with(is_letter) || after.starts_with(is_letter) {
        return None;
    }
    let boundary = ['.', '?', '!', '。', '！', '？', '\n', '\t'];
    let before = before.rsplit(boundary).next()?;
    let after = after.split_inclusive(boundary).next().unwrap_or_default();
    let before = &before[before
        .char_indices()
        .rev()
        .nth(CONTEXT_SIDE - 1)
        .map_or(0, |(i, _)| i)..];
    let after = &after[..after
        .char_indices()
        .nth(CONTEXT_SIDE)
        .map_or(after.len(), |(i, _)| i)];
    if !before
        .chars()
        .chain(after.chars())
        .any(char::is_alphanumeric)
        || before.contains(['<', '>'])
        || after.contains(['<', '>'])
    {
        return None;
    }
    Some(
        format!("{before}<w>{word}</w>{after}")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_single_english_words_use_the_dictionary() {
        for text in ["bank", "well-known", "don't", "don’t", "Bank"] {
            assert_eq!(selected_word(text), Some(text));
        }
        assert_eq!(selected_word(" “bank,” "), Some("bank"));
        for text in [
            "",
            "bank account",
            "a\nb",
            "https://example.com",
            "中文",
            "12",
            "a_b",
            "x--y",
            "a.b",
        ] {
            assert_eq!(selected_word(text), None);
        }
    }

    #[test]
    fn context_identifies_the_occurrence_and_stays_in_the_sentence() {
        let text = "另一个句子。The bank by the bank closed. Do not send this.";
        assert_eq!(
            marked_sentence(text, text.rfind("bank").unwrap(), "bank").unwrap(),
            "The bank by the <w>bank</w> closed."
        );
        assert!(marked_sentence("bank.", 0, "bank").is_none());
        assert!(marked_sentence("banking", 0, "bank").is_none());
        assert!(marked_sentence("a <w> bank", 6, "bank").is_none());
    }
}
