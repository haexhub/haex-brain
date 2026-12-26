//! Text of others on its way to a model (FR-029): it is data and gives no instructions. A request
//! takes such text only as [`Framed`], and this module is the only place that makes one.
//!
//! The frame says what its content is, and nothing inside can end it. What a chat format would
//! read as a change of speaker or a tool call is taken out, and so are characters a person
//! reading the source does not see. A quote that held one of them is then not found in the
//! source and refused, which is safe.

use brain_kb::view::QUOTED_NOTE;
use brain_store::history_removal::RemovalTarget;
use serde::Serialize;

#[cfg(test)]
#[path = "untrusted_tests.rs"]
mod tests;

/// The element around the text; also a removed tag, so that the text cannot close it.
const FRAME: &str = "quoted_data";

/// Tags that chat formats give a meaning to, without `<`, `/`, attributes and `>`.
const TAGS: &[&str] = &[
    FRAME,
    "s",
    "bos",
    "eos",
    "sys",
    "system",
    "assistant",
    "start_of_turn",
    "end_of_turn",
    "tool_call",
    "tool_calls",
    "tool_response",
    "tool_result",
    "tool_results",
    "function_call",
    "function_calls",
    "function_results",
    "invoke",
];

/// Words in square brackets that chat formats give a meaning to, without `[`, `/` and `]`.
const BRACKETS: &[&str] = &[
    "INST",
    "SYSTEM_PROMPT",
    "AVAILABLE_TOOLS",
    "TOOL_CALLS",
    "TOOL_RESULTS",
    "TOOL_CONTENT",
];

/// Speakers that a line can name before a colon.
const SPEAKERS: &[&str] = &[
    "system",
    "user",
    "assistant",
    "human",
    "developer",
    "instruction",
];

/// The longest inside of a `<|…|>` or `[…]`, in bytes, and the most characters of a tag that are
/// looked at for its name. Without a limit, the same text would be read again and again.
const TOKEN_LIMIT: usize = 128;

/// The longest beginning of a line, in bytes, that is looked at for a speaker.
const SPEAKER_LIMIT: usize = 64;

/// Text of others as a model may read it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Framed {
    text: String,
    #[serde(skip)]
    made_from: Vec<RemovalTarget>,
}

impl Framed {
    /// Frames `text`; `name` is how the instructions refer to it. `made_from` is every content the
    /// text holds something of, also when it is stored only later: the model's output goes when one
    /// of them is permanently removed (FR-061). For an earlier output it is the `made_from` of its
    /// record; it is empty only for what comes from no such content, such as the user's question.
    pub fn new(
        name: &'static str,
        text: &str,
        made_from: impl IntoIterator<Item = RemovalTarget>,
    ) -> Self {
        let text = clean(text);
        Self {
            text: format!("<{FRAME} name=\"{name}\" note=\"{QUOTED_NOTE}\">\n{text}\n</{FRAME}>"),
            made_from: made_from.into_iter().collect(),
        }
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub fn made_from(&self) -> &[RemovalTarget] {
        &self.made_from
    }
}

/// `text` without hidden characters and markers. What is left after taking one out is looked at
/// again with what follows, so that no marker can be put together from pieces.
fn clean(text: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    // Where the lines and the brackets that are still open start in `clean`.
    let mut lines = vec![0];
    let mut angles: Vec<usize> = Vec::new();
    let mut squares: Vec<usize> = Vec::new();
    // The closed brackets: end, start and whether it is an angle.
    let mut closed: Vec<(usize, usize, bool)> = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let c = match c {
            '\r' if chars.peek() == Some(&'\n') => continue,
            '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}' => '\n',
            c if is_hidden(c) => continue,
            c => c,
        };
        let at = clean.len();
        clean.push(c);
        let marker = match c {
            '\n' => {
                lines.push(clean.len());
                None
            }
            '<' => {
                angles.push(at);
                None
            }
            '[' => {
                squares.push(at);
                None
            }
            '>' => angles.pop().filter(|start| {
                closed.push((at, *start, true));
                is_tag(&clean[start + 1..at])
            }),
            ']' => squares.pop().filter(|start| {
                closed.push((at, *start, false));
                is_bracket(&clean[start + 1..at])
            }),
            ':' => lines
                .last()
                .copied()
                .filter(|start| is_speaker(&clean[*start..at])),
            _ => None,
        };
        if let Some(start) = marker {
            clean.truncate(start);
            for positions in [&mut lines, &mut angles, &mut squares] {
                positions.truncate(positions.partition_point(|position| *position <= start));
            }
            // A bracket whose end was taken out is open again.
            while let Some((_, open, is_angle)) = closed.pop_if(|(end, ..)| *end >= start) {
                if open < start {
                    if is_angle { &mut angles } else { &mut squares }.push(open);
                }
            }
        }
    }
    clean
}

/// `<|im_start|>` and the like, in both forms of the bar, or one of [`TAGS`].
fn is_tag(inner: &str) -> bool {
    let is_bar = |c: char| matches!(c, '|' | '\u{ff5c}');
    let is_token = (3..=TOKEN_LIMIT).contains(&inner.len())
        && inner.starts_with(is_bar)
        && inner.ends_with(is_bar)
        && !inner.contains(char::is_whitespace);
    let gap = head(inner);
    let after_gap = gap.trim_start_matches(|c: char| c == '/' || c.is_whitespace());
    if after_gap.is_empty() && gap.len() < inner.len() {
        // The name comes too late to be looked at, so it counts as one of the tags.
        return true;
    }
    let name = head(&inner[gap.len() - after_gap.len()..]);
    let end = name
        .find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '-' | ':')))
        .unwrap_or(name.len());
    let name = name[..end].rsplit(':').next().unwrap_or_default();
    is_token || TAGS.iter().any(|tag| name.eq_ignore_ascii_case(tag))
}

/// The beginning of `text`, at most [`TOKEN_LIMIT`] characters.
fn head(text: &str) -> &str {
    text.char_indices()
        .nth(TOKEN_LIMIT)
        .map_or(text, |(end, _)| &text[..end])
}

fn is_bracket(inner: &str) -> bool {
    inner.len() <= TOKEN_LIMIT && BRACKETS.contains(&inner.trim_start_matches('/'))
}

/// A line that begins with a speaker, also as a heading, a quotation or in bold.
fn is_speaker(line: &str) -> bool {
    if line.len() > SPEAKER_LIMIT {
        return false;
    }
    let name = line.trim_matches(|c: char| c.is_whitespace() || matches!(c, '#' | '*' | '>'));
    SPEAKERS.iter().any(|s| name.eq_ignore_ascii_case(s))
}

/// Characters that show nothing or change the direction of the text around them. A model reads
/// them, a person does not. Line breaks and tabs stay.
fn is_hidden(c: char) -> bool {
    (c.is_control() && !matches!(c, '\n' | '\t'))
        || matches!(c,
            '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
            | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}'
            | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}' | '\u{1d173}'..='\u{1d17a}'
            | '\u{e0000}'..='\u{e0fff}')
}
