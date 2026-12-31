//! The system's spell checker. Only Windows has one here so far.

/// Knows the user's languages. Make it on the thread that uses it: it can be slow, so not on the window's.
pub trait Checker {
    /// No dictionary of the user's languages has this word.
    fn wrong(&self, word: &str) -> bool;
    /// What was meant, the best first.
    fn suggest(&self, word: &str) -> Vec<String>;
    /// Into the user's own dictionary, for all apps.
    fn add(&self, word: &str) -> Result<(), String>;
}

/// None: this system has none, or none for the user's languages.
pub fn checker() -> Option<Box<dyn Checker>> {
    #[cfg(windows)]
    return crate::sys::spell_checker();
    #[cfg(not(windows))]
    None
}

/// Is English one of the user's languages?
pub fn english() -> bool {
    #[cfg(windows)]
    return crate::sys::languages().iter().any(|l| l.starts_with("en"));
    #[cfg(not(windows))]
    ["LC_ALL", "LANG"].iter().find_map(|v| std::env::var(v).ok().filter(|l| !l.is_empty())).is_none_or(|l| l.starts_with("en") || l == "C" || l == "POSIX")
}

/// The alphabet a word is written in, as far as the checkers here need it.
#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Script {
    Latin,
    Greek,
    Cyrillic,
}

#[cfg(any(windows, test))]
impl Script {
    pub fn of_word(word: &str) -> Option<Script> {
        match word.chars().next()? {
            'A'..='Z' | 'a'..='z' | '\u{C0}'..='\u{24F}' | '\u{1E00}'..='\u{1EFF}' => Some(Script::Latin),
            '\u{370}'..='\u{3FF}' => Some(Script::Greek),
            '\u{400}'..='\u{52F}' => Some(Script::Cyrillic),
            _ => None,
        }
    }

    pub fn of_language(tag: &str) -> Option<Script> {
        if tag.contains("Latn") {
            return Some(Script::Latin);
        }
        match tag.split('-').next()? {
            "el" => Some(Script::Greek),
            "ru" | "uk" | "be" | "bg" | "mk" | "sr" | "kk" | "ky" | "mn" | "tg" | "tt" => Some(Script::Cyrillic),
            "ar" | "am" | "as" | "bn" | "fa" | "gu" | "he" | "hi" | "hy" | "ja" | "ka" | "kn" | "ko" | "kok" | "ml" | "mr" | "ne" | "or" | "pa" | "si" | "ta" | "te" | "th" | "ur" | "zh" => None,
            _ => Some(Script::Latin),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_only_checked_in_its_own_alphabet() {
        assert_eq!(Script::of_word("Über"), Script::of_language("de-DE"));
        assert_eq!(Script::of_word("привет"), Script::of_language("ru-RU"));
        assert_ne!(Script::of_word("привет"), Script::of_language("en-US"));
        assert_eq!((Script::of_word("नमस्ते"), Script::of_language("hi-IN")), (None, None));
    }
}
