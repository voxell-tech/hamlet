//! The vocabulary prompt, and the transcripts that are not speech.

/// Terms in a prompt, characters in it, and tokens passed to whisper
/// (which retains at most 223 prompt tokens; the rest of its context
/// is for the output).
pub const PROMPT_TERMS: usize = 60;
pub const PROMPT_CHARS: usize = 400;
pub const PROMPT_TOKENS: usize = 200;

/// What whisper outputs for silence or noise.
const PHANTOMS: &[&str] = &[
    "thank you.",
    "thanks for watching!",
    "thank you for watching.",
    "you",
    "you.",
    "bye.",
    "thanks.",
    ".",
    "[blank_audio]",
    "(silence)",
    "[silence]",
    "[music]",
    "(music)",
];

/// Whisper's prompt from the vocabulary (most recent first): trimmed,
/// without repeats, capped at [`PROMPT_TERMS`] terms and
/// [`PROMPT_CHARS`] characters. The most recent term goes last,
/// nearest the speech, where whisper weighs it most and where it is
/// retained if whisper truncates the prompt.
pub fn vocabulary_prompt(terms: &[String]) -> String {
    let mut kept: Vec<&str> = vec![];
    let mut chars = 0;
    for term in terms {
        let term = term.trim();
        if term.is_empty()
            || term.contains('\0')
            || kept.iter().any(|k| k.eq_ignore_ascii_case(term))
        {
            continue;
        }
        let add = term.chars().count()
            + if kept.is_empty() { 0 } else { 2 };
        if kept.len() >= PROMPT_TERMS || chars + add > PROMPT_CHARS {
            break;
        }
        chars += add;
        kept.push(term);
    }
    kept.reverse();
    kept.join(", ")
}

/// Lowercase words separated by single spaces.
fn plain(s: &str) -> String {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whisper sometimes echoes its prompt on noise: a short scrap ("A
/// cube,") or a longer stretch that is only words of the prompt is
/// not speech. A longer question that merely uses its terms is.
pub fn is_prompt_echo(text: &str, prompt: &str) -> bool {
    let t = plain(text);
    let words = t.split(' ').count();
    if t.is_empty() || words < 2 {
        return false;
    }
    let p = format!(" {} ", plain(prompt));
    // A stretch of the prompt, or (for a scrap of up to three words)
    // only prompt words in any order.
    p.contains(&format!(" {t} "))
        || (words <= 3
            && t.split(' ').all(|w| {
                w.len() <= 2 || p.contains(&format!(" {w} "))
            }))
}

/// Words whisper hallucinated from a short clip of noise (a click, a
/// breath, the start of a sentence cut off): short audio, few words,
/// and low whisper confidence. A real short answer ("yes", "stop") is
/// transcribed with high confidence.
pub fn is_unsure(
    text: &str,
    secs: f32,
    confidence: f32,
    no_speech: f32,
) -> bool {
    let words =
        plain(text).split(' ').filter(|w| !w.is_empty()).count();
    if words == 0 {
        return false;
    }
    let short = secs < 1.5 || words <= 3;
    (short && (confidence < 0.55 || no_speech > 0.35))
        || confidence < 0.3
}

/// Whether `text` is one of whisper's stock outputs for silence.
pub fn is_phantom(text: &str) -> bool {
    PHANTOMS.contains(&text.to_lowercase().as_str())
}

/// A transcript without whisper's sound annotations (`[BLANK_AUDIO]`,
/// `(children laughing)`, `*sigh*`, a music note): empty if no words
/// are left.
pub fn words_only(text: &str) -> String {
    let mut out = String::new();
    let mut close: Option<char> = None;
    for c in text.chars() {
        match (close, c) {
            (None, '[') => close = Some(']'),
            (None, '(') => close = Some(')'),
            (None, '*') => close = Some('*'),
            (None, '\u{266a}' | '\u{266b}') => {}
            (None, _) => out.push(c),
            (Some(x), _) if c == x => close = None,
            _ => {}
        }
    }
    let out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if out.chars().any(char::is_alphanumeric) {
        out
    } else {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn terms(t: &[&str]) -> Vec<String> {
        t.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn prompt_puts_the_newest_term_last() {
        let p = vocabulary_prompt(&terms(&[
            "MPR", " E-Ink ", "", "mpr", "Keeter",
        ]));
        assert_eq!(p, "Keeter, E-Ink, MPR");
        assert_eq!(vocabulary_prompt(&[]), "");
    }

    #[test]
    fn prompt_is_capped() {
        let many =
            (0..200).map(|i| format!("term{i}")).collect::<Vec<_>>();
        let p = vocabulary_prompt(&many);
        assert!(p.split(", ").count() <= PROMPT_TERMS);
        assert!(p.chars().count() <= PROMPT_CHARS);
        assert!(p.ends_with("term0"), "the newest is kept");
        let long = (0..20)
            .map(|i| format!("{i}{}", "x".repeat(60)))
            .collect::<Vec<_>>();
        assert!(
            vocabulary_prompt(&long).chars().count() <= PROMPT_CHARS
        );
    }

    #[test]
    fn prompt_read_back_is_not_speech() {
        let prompt = "Keeter, E-Ink, MPR, interval arithmetic";
        assert!(is_prompt_echo("E-Ink, MPR, interval.", prompt));
        assert!(!is_prompt_echo("MPR.", prompt));
        assert!(!is_prompt_echo("What is MPR pruning?", prompt));
        // Scraps of prompt words, in any order.
        assert!(is_prompt_echo("interval, MPR", prompt));
        assert!(!is_prompt_echo("anything", ""));
    }

    #[test]
    fn unsure_scraps_are_dropped() {
        assert!(is_unsure("and B", 0.6, 0.4, 0.1));
        assert!(is_unsure("4th", 0.5, 0.7, 0.5));
        assert!(!is_unsure("stop", 0.5, 0.9, 0.05));
        assert!(!is_unsure(
            "Can you look at the paper?",
            2.4,
            0.5,
            0.1
        ));
        assert!(is_unsure(
            "Initial this with the instructions tip.",
            2.4,
            0.25,
            0.1
        ));
    }

    #[test]
    fn stock_outputs_for_silence_are_phantoms() {
        assert!(is_phantom("Thank you."));
        assert!(is_phantom("[BLANK_AUDIO]"));
        assert!(!is_phantom("Thank you for the table."));
    }

    #[test]
    fn notes_on_sounds_are_not_words() {
        assert_eq!(words_only("(children laughing)"), "");
        assert_eq!(words_only(" [BLANK_AUDIO] "), "");
        assert_eq!(words_only("\u{266a} \u{266a}"), "");
        assert_eq!(
            words_only("*sigh* What is a tape?"),
            "What is a tape?"
        );
        assert_eq!(words_only("Wait (coughs) why?"), "Wait why?");
        assert_eq!(words_only("..."), "");
    }
}
