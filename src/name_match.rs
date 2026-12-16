//! Matching what someone types in a search against names and addresses the way people type
//! them: in any case, with or without accents, and by the starts of words ("jano" and "jn"
//! find Jana Nováková, as does "jnov" in her address jnovakova@...).

use unicode_normalization::UnicodeNormalization;

/// Lower case without accents: "Nováková" → "novakova".
pub fn fold(s: &str) -> String {
    s.nfd()
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            // Letters with a stroke don't decompose.
            'ł' => 'l',
            'đ' => 'd',
            'ø' => 'o',
            other => other,
        })
        .collect()
}

/// Whether `query` finds something known by `texts` (a name, an email address...). Every
/// word of the query has to be found, either inside one of the texts or as the starts of
/// different words of them in turn ("jano": JAna NOváková). Of an address only the part
/// before the @ counts, the domain being everyone's, unless the query has an @ itself.
pub fn matches(query: &str, texts: &[&str]) -> bool {
    let whole: Vec<String> = texts.iter().map(|t| fold(t)).collect();
    let texts: Vec<String> = texts
        .iter()
        .map(|t| fold(name_part(t)))
        .filter(|t| !t.is_empty())
        .collect();
    let words: Vec<&str> = texts
        .iter()
        .flat_map(|t| t.split(|c: char| !c.is_alphanumeric()))
        .filter(|w| !w.is_empty())
        .collect();
    fold(query).split_whitespace().all(|part| {
        (part.contains('@') && whole.iter().any(|t| t.contains(part)))
            || texts.iter().any(|t| t.contains(part))
            || by_word_starts(part, &words, &mut vec![false; words.len()])
    })
}

/// An email address's part before the @; any other text ("Lunch @ Office") whole.
fn name_part(text: &str) -> &str {
    match text.split_once('@') {
        Some((name, _)) if !text.contains(char::is_whitespace) => name,
        _ => text,
    }
}

/// Whether `rest` splits into pieces that each start a different one of `words`.
fn by_word_starts(rest: &str, words: &[&str], used: &mut [bool]) -> bool {
    if rest.is_empty() {
        return true;
    }
    for (i, word) in words.iter().enumerate() {
        if used[i] {
            continue;
        }
        let common: Vec<usize> = rest
            .char_indices()
            .zip(word.chars())
            .take_while(|((_, a), b)| a == b)
            .map(|((at, a), _)| at + a.len_utf8())
            .collect();
        used[i] = true;
        // Longest piece first: "rd" tries "r" of one word before "rd" of the same word.
        if common
            .iter()
            .rev()
            .any(|&n| by_word_starts(&rest[n..], words, used))
        {
            return true;
        }
        used[i] = false;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAME: &str = "Jana Nováková";
    const MAIL: &str = "jnovakova@example.org";

    #[test]
    fn starts_of_words_find_a_person() {
        for q in [
            "jano",
            "JaNo",
            "jn",
            "jnov",
            "nova",
            "nováková",
            "novakova",
            "Jana N",
            "nov jan",
            "na",
        ] {
            assert!(matches(q, &[NAME, MAIL]), "{q}");
        }
    }

    #[test]
    fn other_letters_and_the_domain_dont() {
        for q in ["jx", "janx", "example", "nj ox"] {
            assert!(!matches(q, &[NAME, MAIL]), "{q}");
        }
    }

    #[test]
    fn a_whole_address_finds_its_owner() {
        assert!(matches("jnovakova@example.org", &[NAME, MAIL]));
        assert!(matches("JNovakova@Ex", &[NAME, MAIL]));
        assert!(!matches("jnovakova@other.org", &[NAME, MAIL]));
        assert!(
            matches("office", &["Lunch @ Office"]),
            "only an address loses its domain"
        );
    }

    #[test]
    fn accents_and_case_fold_away() {
        assert_eq!(fold("Šťastný ŁUKASZ"), "stastny lukasz");
        assert!(matches("STAST", &["Petr Šťastný"]));
        assert!(matches("ps", &["Petr Šťastný"]));
    }
}
