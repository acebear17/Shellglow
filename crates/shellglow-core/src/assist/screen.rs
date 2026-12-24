// SPDX-License-Identifier: GPL-3.0-only
//! Reading the screen for Assist: is the shell at a prompt, what is typed, and must Assist keep quiet
//! (ADR 0032 §4). Pure functions over what the terminal shows.

use crate::terminal::{InputArea, ShellMark};
use std::time::Duration;

/// Why Assist keeps quiet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quiet {
    /// Not at a prompt, or it can't tell.
    NotAtPrompt,
    /// A full-screen program (the alternate screen).
    FullScreen,
    /// The shell asks for something it doesn't show (a password).
    EchoOff,
    /// The shell shows its own suggestion, or the cursor is inside the line.
    ShellSuggests,
    /// A completion menu or list is under the line.
    Menu,
}

/// The line at a prompt: the prompt and what is typed after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub prompt: String,
    pub input: String,
}

/// Output must have stopped this long for a line to be a prompt: for Assist when the shell sends no marks, for changing
/// its folder (`session::cd`) always.
pub const QUIET: Duration = Duration::from_millis(150);

/// How prompts end, when the shell sends no marks.
const PROMPT_ENDS: [&str; 5] = ["$ ", "# ", "% ", "> ", "❯ "];

/// Where typing starts on a line that shows a prompt, in bytes, when the shell sends no marks.
pub fn prompt_end(before: &str, device: bool) -> Option<usize> {
    if device {
        // A network device's `name>` or `name#`, with what is typed straight after it.
        let name = before.trim_start();
        let lead = before.len() - name.len();
        let end = name.find(['>', '#'])?;
        let label = name.get(..end)?;
        let fits = !label.is_empty()
            && label.chars().all(|c| c.is_ascii_alphanumeric() || "-_.()/:".contains(c))
            && label.chars().next().is_some_and(|c| c.is_ascii_alphanumeric());
        return fits.then_some(lead + end + 1);
    }
    PROMPT_ENDS.iter().filter_map(|end| before.find(end).map(|i| i + end.len())).min()
}

/// Words for a secret in English. Each counts only as a whole word: "pin" isn't part of "spinning".
const SECRET_WORDS: &[&str] = &[
    "password",
    "passphrase",
    "passcode",
    "passwd",
    "pin",
    "secret",
    "token",
    "otp",
    "verification",
    "authenticator",
    "mfa",
    "2fa",
    "passkey",
];
/// The same in other languages, and in more than one word. These count inside a longer word too, since many
/// languages join or bend them. Where an accent may come as a character of its own, which the screen's text
/// leaves out, the word is here without it as well.
const SECRET_PARTS: &[&str] = &[
    "one-time",
    "api key",
    "passwort",
    "kennwort",
    "mot de passe",
    "phrase de passe",
    "phrase secrète",
    "contraseña",
    "contrasena",
    "contrasenya",
    "palavra-passe",
    "palavra passe",
    "senha",
    "wachtwoord",
    "hasło",
    "heslo",
    "lösenord",
    "losenord",
    "adgangskode",
    "kodeord",
    "passord",
    "salasana",
    "parola",
    "parolă",
    "jelszó",
    "jelszo",
    "lozinka",
    "geslo",
    "пароль",
    "парола",
    "κωδικός",
    "סיסמה",
    "كلمة المرور",
    "كلمة السر",
    "パスワード",
    "密码",
    "密碼",
    "암호",
    "비밀번호",
];

/// Whether a line looks like a question for a secret: a password, a passphrase, a code. It goes by the words,
/// in the languages above; nothing else tells, since a server doesn't say that it hides what is typed.
pub fn secret_question(line: &str) -> bool {
    let line = line.to_lowercase();
    // Some programs show a mark for each letter typed so far.
    let line = line.trim_end_matches(|c: char| c.is_whitespace() || "*•●∗".contains(c));
    let asks = match line.chars().next_back() {
        Some(':' | '：' | '?' | '？') => true,
        // Also how a shell's prompt ends, which may hold one of the words as the name of a folder.
        Some('>') => !line.contains(['\\', '/', '~', '@']),
        _ => false,
    };
    asks && (line.split(|c: char| !c.is_alphanumeric()).any(|w| SECRET_WORDS.contains(&w))
        || SECRET_PARTS.iter().any(|w| line.contains(w)))
}

/// Whether the prompt asks for something the shell won't show. Unlike [`secret_question`], only when it ends
/// as no shell's own prompt does.
pub fn asks_secret(prompt: &str) -> bool {
    prompt.trim_end().ends_with([':', '：']) && secret_question(prompt)
}

/// Read the line at the cursor. `quiet` is whether output stopped long enough to be at a prompt, `learned` the
/// prompt seen when typing on this line started; both only count when the shell sends no marks.
pub fn read(
    area: Option<&InputArea>,
    mark: &ShellMark,
    quiet: bool,
    learned: Option<&str>,
    device: bool,
) -> Result<Line, Quiet> {
    let area = area.ok_or(Quiet::FullScreen)?;
    let split = match mark {
        ShellMark::Input { .. } => area.at_mark().ok_or(Quiet::NotAtPrompt)?.0.len(),
        ShellMark::Prompt { .. } | ShellMark::Running => return Err(Quiet::NotAtPrompt),
        ShellMark::None | ShellMark::Done => {
            let at = prompt_end(&area.before, device).filter(|_| quiet).ok_or(Quiet::NotAtPrompt)?;
            let prompt = area.before.get(..at).unwrap_or_default();
            if learned != Some(prompt) {
                return Err(Quiet::NotAtPrompt);
            }
            at
        }
    };
    let prompt = area.before.get(..split).unwrap_or_default().to_string();
    let input = area.before.get(split..).unwrap_or_default().to_string();
    if asks_secret(&prompt) {
        return Err(Quiet::EchoOff);
    }
    if !area.after_blank {
        return Err(Quiet::ShellSuggests);
    }
    if !area.below_blank {
        return Err(Quiet::Menu);
    }
    Ok(Line { prompt, input })
}

/// The prompt to learn when typing starts on a line, without marks.
pub fn learn(area: Option<&InputArea>, device: bool) -> Option<String> {
    let area = area?;
    let at = prompt_end(&area.before, device)?;
    area.before.get(..at).map(str::to_string)
}

/// What accepting may type: one line, no control character (so no Enter, no escape, no Tab), at most 256
/// characters, and on a network device nothing from a `?` on (ADR 0032 §4).
pub fn clean_suggestion(text: &str, device: bool) -> String {
    let line = text.split(['\r', '\n']).next().unwrap_or_default();
    let mut out: String = line.chars().filter(|c| shows(*c)).take(256).collect();
    if device && let Some(i) = out.find('?') {
        out.truncate(i);
    }
    out
}

/// Whether a character may be shown or typed from an answer: no control character, and none of Unicode's
/// format characters (general category Cf: zero-width spaces and joiners, bidirectional overrides and isolates,
/// the byte-order mark, the soft hyphen, tags), nor the line and paragraph separators, nor the Hangul fillers
/// that show as blank (U+115F, U+3164, U+FFA0), which would make what is shown read differently from what runs.
pub fn shows(c: char) -> bool {
    !c.is_control()
        && !matches!(c as u32,
            0xad | 0x600..=0x605 | 0x61c | 0x6dd | 0x70f | 0x890..=0x891 | 0x8e2 | 0x115f | 0x180e
            | 0x200b..=0x200f | 0x2028..=0x2029 | 0x202a..=0x202e | 0x3164 | 0xffa0 | 0x2060..=0x2064 | 0x2066..=0x206f | 0xfeff | 0xfff9..=0xfffb
            | 0x110bd | 0x110cd | 0x13430..=0x1343f | 0x1bca0..=0x1bca3 | 0x1d173..=0x1d17a | 0xe0001
            | 0xe0020..=0xe007f)
}

/// The next word of a suggestion: the blanks before it and the word.
pub fn next_word(text: &str) -> &str {
    let lead = text.len() - text.trim_start().len();
    let word = text.get(lead..).and_then(|w| w.find(char::is_whitespace)).map_or(text.len(), |i| lead + i);
    text.get(..word).unwrap_or(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn area(before: &str) -> InputArea {
        InputArea { before: before.into(), after_blank: true, below_blank: true, ..InputArea::default() }
    }
    #[test]
    fn finds_prompts_without_marks() {
        assert_eq!(prompt_end("ana@web:~$ git st", false), Some(11));
        assert_eq!(prompt_end("PS C:\\Users\\ana> Get-Ch", false), Some(17));
        assert_eq!(prompt_end("[root@db tmp]# ls", false), Some(15));
        assert_eq!(prompt_end("❯ cargo", false), Some(4));
        assert_eq!(prompt_end("Building...", false), None);
        assert_eq!(prompt_end("Router#show ip", true), Some(7));
        assert_eq!(prompt_end("sw1>en", true), Some(4));
        assert_eq!(prompt_end("  --More-- ", true), None);
        // The learned prompt must still be there.
        let a = area("ana@web:~$ git st");
        let l = read(Some(&a), &ShellMark::None, true, Some("ana@web:~$ "), false)
            .unwrap_or_else(|_| Line { prompt: String::new(), input: String::new() });
        assert_eq!(l.input, "git st");
        assert_eq!(
            read(Some(&a), &ShellMark::None, false, Some("ana@web:~$ "), false),
            Err(Quiet::NotAtPrompt)
        );
        assert_eq!(read(Some(&a), &ShellMark::None, true, Some("other$ "), false), Err(Quiet::NotAtPrompt));
        assert_eq!(read(Some(&a), &ShellMark::None, true, None, false), Err(Quiet::NotAtPrompt));
        assert_eq!(
            read(Some(&a), &ShellMark::Running, true, Some("ana@web:~$ "), false),
            Err(Quiet::NotAtPrompt)
        );
        assert_eq!(read(None, &ShellMark::None, true, None, false), Err(Quiet::FullScreen));
    }
    #[test]
    fn keeps_quiet_for_secrets_suggestions_and_menus() {
        assert!(asks_secret("[sudo] password for ana:"));
        assert!(asks_secret("Enter passphrase for key '/home/a/.ssh/id':"));
        assert!(asks_secret("Verification code:"));
        assert!(!asks_secret("ana@pinehost:~$ "));
        let mut a = area("Password: ");
        a.input_at = Some(10);
        assert_eq!(
            read(Some(&a), &ShellMark::Input { prompt: String::new() }, true, None, false),
            Err(Quiet::EchoOff)
        );
        let mut a = area("$ ls");
        a.input_at = Some(2);
        let m = ShellMark::Input { prompt: "$ ".into() };
        a.after_blank = false;
        assert_eq!(read(Some(&a), &m, true, None, false), Err(Quiet::ShellSuggests));
        a.after_blank = true;
        a.below_blank = false;
        assert_eq!(read(Some(&a), &m, true, None, false), Err(Quiet::Menu));
        a.below_blank = true;
        assert_eq!(read(Some(&a), &m, true, None, false).map(|l| l.input), Ok("ls".to_string()));
        a.input_at = None;
        assert_eq!(read(Some(&a), &m, true, None, false), Err(Quiet::NotAtPrompt));
    }
    #[test]
    fn accepting_types_one_clean_line() {
        assert_eq!(clean_suggestion("tus\r\nrm -rf /", false), "tus");
        assert_eq!(clean_suggestion("a\x1b[31mb\tc\x7f\u{9b}d", false), "a[31mbcd");
        assert_eq!(clean_suggestion(&"x".repeat(400), false).len(), 256);
        assert_eq!(clean_suggestion("ow ip route ?", true), "ow ip route ");
        assert_eq!(clean_suggestion("ow ip route ?", false), "ow ip route ?");
        // Characters that change how text reads without showing: gone.
        assert_eq!(
            clean_suggestion(
                "r\u{202e}m\u{200b} -\u{2066}r\u{feff}f\u{ad}\u{200d}\u{2069} x\u{e0041}",
                false
            ),
            "rm -rf x"
        );
        // Line and paragraph separators, and the Hangul fillers that show as nothing.
        assert_eq!(clean_suggestion("rm\u{2028} -rf\u{2029} \u{115f}x\u{3164}\u{ffa0}", false), "rm -rf x");
        assert_eq!(next_word("  status --short"), "  status");
        assert_eq!(next_word("tus"), "tus");
    }
}
