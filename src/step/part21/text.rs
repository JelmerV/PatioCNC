//! The text encoding of Part 21: `''` for a quote, and control directives for characters outside ASCII.

/// The most characters that are kept of a text: a name to show, not a document. A file may use one text for a million parts.
const MAX_TEXT: usize = 200;

/// The characters of a text as it stands between its quotes. A directive that makes no sense is kept as it is written: a text
/// is a name to show, so a damaged one is better than none. Only the first [`MAX_TEXT`] characters are read: a file of a few
/// hundred kilobytes may give one name to thousands of solids, and each gets a copy.
pub(super) fn decode(raw: &str) -> String {
    let mut out = String::new();
    let mut left = MAX_TEXT;
    let mut rest = raw;
    while let Some(c) = rest.chars().next().filter(|_| left > 0) {
        let before = out.len();
        let taken = match c {
            '\'' if rest.starts_with("''") => {
                out.push('\'');
                2
            }
            // a long text may be broken over lines; the break is not part of it
            '\n' | '\r' => 1,
            '\\' => directive(rest, left, &mut out),
            _ => 0,
        };
        if taken > 0 {
            rest = &rest[taken..];
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
        // one directive may stand for many characters, and what gives none still takes a step
        left = left.saturating_sub(out[before..].chars().count().max(1));
    }
    out
}

/// Decodes the directive `s` starts with: how many bytes it takes, or 0 when it is none. At most
/// `left` characters come out of it.
fn directive(s: &str, left: usize, out: &mut String) -> usize {
    if s.starts_with("\\\\") {
        out.push('\\');
        return 2;
    }
    // print control: a new line or page
    if s.starts_with("\\N\\") || s.starts_with("\\F\\") {
        out.push(' ');
        return 3;
    }
    // the alphabet that \S\ uses (\PA\ is ISO 8859-1, the default); others are read as if it were that one
    if let [b'\\', b'P', b'A'..=b'I', b'\\', ..] = s.as_bytes() {
        return 4;
    }
    // one character of the upper half of ISO 8859-1
    if let Some(c) = s.strip_prefix("\\S\\").and_then(|r| r.bytes().next()) {
        if (0x20..0x7f).contains(&c) {
            out.push(char::from(c + 0x80));
            return 4;
        }
    }
    // two hexadecimal digits
    if let Some(c) = s
        .strip_prefix("\\X\\")
        .and_then(|r| hex(r.get(..2)?))
        .and_then(char::from_u32)
    {
        out.push(c);
        return 5;
    }
    wide(s, "\\X2\\", 4, left, out)
        .or_else(|| wide(s, "\\X4\\", 8, left, out))
        .unwrap_or(0)
}

/// `\X2\00E9…\X0\`: characters of `digits` hexadecimal digits each.
fn wide(s: &str, start: &str, digits: usize, left: usize, out: &mut String) -> Option<usize> {
    let body = s.strip_prefix(start)?;
    // no longer than a text may be, or looking for an end that is not there takes the rest of the text each time
    // (twice, for the line breaks in it)
    let near = body.len().min(2 * MAX_TEXT * digits);
    let len = body.as_bytes()[..near]
        .windows(4)
        .position(|w| w == b"\\X0\\")?;
    // a long text may be broken over lines here too
    let body: Vec<u8> = body
        .bytes()
        .take(len)
        .filter(|b| !matches!(b, b'\n' | b'\r'))
        .collect();
    let codes: Option<Vec<u32>> = body
        .chunks(digits)
        .map(|c| (c.len() == digits).then(|| hex(std::str::from_utf8(c).ok()?))?)
        .collect();
    let codes = codes?;
    if digits == 4 {
        // UTF-16: a character outside the first plane is a pair
        let units = codes.iter().map(|&c| c as u16);
        out.extend(
            char::decode_utf16(units)
                .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
                .take(left),
        );
    } else {
        out.extend(
            codes
                .iter()
                .map(|&c| char::from_u32(c).unwrap_or(char::REPLACEMENT_CHARACTER))
                .take(left),
        );
    }
    Some(start.len() + len + 4)
}

fn hex(s: &str) -> Option<u32> {
    s.bytes()
        .all(|b| b.is_ascii_hexdigit())
        .then(|| u32::from_str_radix(s, 16).ok())?
}
