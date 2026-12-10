//! NDJSON framing: one JSON object per line, UTF-8, ending with LF; a CR before the LF is ignored.

use serde::Serialize;

/// Writes `message` as one line into `out` (cleared first). JSON escapes every control character,
/// so the encoded text never holds a raw LF; U+2028 and U+2029 are escaped too, since Node's
/// readline ends a line at them. A line over `max_bytes` is refused.
pub fn encode<T: Serialize>(
    message: &T,
    max_bytes: usize,
    out: &mut Vec<u8>,
) -> Result<(), EncodeError> {
    out.clear();
    serde_json::to_writer(&mut *out, message).map_err(|_| EncodeError::Json)?;
    escape_separators(out);
    out.push(b'\n');
    if out.len() > max_bytes {
        out.clear();
        return Err(EncodeError::TooLong);
    }
    Ok(())
}

/// Replaces each raw U+2028 and U+2029 (E2 80 A8, E2 80 A9) with its JSON escape. Every structural
/// JSON character is ASCII, so these bytes can only sit inside a string, where the escape means the
/// same character.
fn escape_separators(out: &mut Vec<u8>) {
    if !out.windows(2).any(|w| w == [0xE2, 0x80]) {
        return;
    }
    let mut escaped = Vec::with_capacity(out.len() + 8);
    let mut i = 0;
    while i < out.len() {
        match out.get(i..i + 3) {
            Some([0xE2, 0x80, 0xA8]) => {
                escaped.extend_from_slice(br"\u2028");
                i += 3;
            }
            Some([0xE2, 0x80, 0xA9]) => {
                escaped.extend_from_slice(br"\u2029");
                i += 3;
            }
            _ => {
                escaped.push(out[i]);
                i += 1;
            }
        }
    }
    *out = escaped;
}

/// Why a message was not encoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncodeError {
    /// `serde_json` refused it.
    Json,
    /// Its line would be over the message cap.
    TooLong,
}

/// What the framer found in the bytes it was given.
#[derive(Debug, PartialEq, Eq)]
pub enum Frame<'a> {
    /// One whole line without its LF or CR.
    Line(&'a [u8]),
    /// A line grew past the cap before its LF: a crash.
    TooLong,
}

/// Splits a byte stream into lines, refusing any line over `max_bytes` (LF and CR excluded) as
/// soon as the bytes buffered for it pass the cap.
#[derive(Debug)]
pub struct Framer {
    buf: Vec<u8>,
    start: usize,
    max_bytes: usize,
    // Once a line ran over the cap the stream is a crash; nothing after it is read.
    over: bool,
}

impl Framer {
    /// A framer for lines of at most `max_bytes`.
    #[must_use]
    pub fn new(max_bytes: usize) -> Framer {
        Framer {
            buf: Vec::new(),
            start: 0,
            max_bytes,
            over: false,
        }
    }

    /// Appends bytes read from the stream.
    pub fn push(&mut self, bytes: &[u8]) {
        if self.over {
            return;
        }
        if self.start > 0 {
            self.buf.drain(..self.start);
            self.start = 0;
        }
        self.buf.extend_from_slice(bytes);
    }

    /// The next whole line, `None` when the bytes so far end inside a line.
    pub fn next_frame(&mut self) -> Option<Frame<'_>> {
        if self.over {
            return None;
        }
        let rest = &self.buf[self.start..];
        match memchr_lf(rest) {
            Some(at) => {
                let begin = self.start;
                self.start += at + 1;
                let mut line = &self.buf[begin..begin + at];
                if let [head @ .., b'\r'] = line {
                    line = head;
                }
                if line.len() > self.max_bytes {
                    self.over = true;
                    return Some(Frame::TooLong);
                }
                Some(Frame::Line(line))
            }
            // A CR may still be stripped, so one byte over the cap is allowed while waiting.
            None if rest.len() > self.max_bytes + 1 => {
                self.over = true;
                Some(Frame::TooLong)
            }
            None => None,
        }
    }

    /// Bytes buffered inside an unfinished line.
    #[must_use]
    pub fn pending(&self) -> usize {
        self.buf.len() - self.start
    }
}

fn memchr_lf(bytes: &[u8]) -> Option<usize> {
    bytes.iter().position(|b| *b == b'\n')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::{JsonRpc, QueryParams, Request};

    fn lines(framer: &mut Framer) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        while let Some(frame) = framer.next_frame() {
            match frame {
                Frame::Line(line) => out.push(line.to_vec()),
                Frame::TooLong => out.push(b"<too long>".to_vec()),
            }
        }
        out
    }

    #[test]
    fn a_crlf_line_reads_like_an_lf_line() {
        let mut f = Framer::new(64);
        f.push(b"{\"a\":1}\r\n{\"b\":2}\n");
        assert_eq!(
            lines(&mut f),
            vec![b"{\"a\":1}".to_vec(), b"{\"b\":2}".to_vec()]
        );
        assert_eq!(f.pending(), 0);
    }

    #[test]
    fn a_line_split_across_reads_comes_out_whole() {
        let mut f = Framer::new(64);
        f.push(b"{\"a\":");
        assert_eq!(lines(&mut f), Vec::<Vec<u8>>::new());
        f.push(b"1}\n{\"b\"");
        assert_eq!(lines(&mut f), vec![b"{\"a\":1}".to_vec()]);
        assert_eq!(f.pending(), 4);
    }

    #[test]
    fn a_line_over_the_cap_is_refused_before_its_lf() {
        let mut f = Framer::new(8);
        f.push(b"123456789");
        assert_eq!(
            lines(&mut f),
            Vec::<Vec<u8>>::new(),
            "one byte over may still lose its CR"
        );
        f.push(b"0");
        assert_eq!(lines(&mut f), vec![b"<too long>".to_vec()]);
        let mut f = Framer::new(8);
        f.push(b"12345678\r\n");
        assert_eq!(lines(&mut f), vec![b"12345678".to_vec()]);
        let mut f = Framer::new(8);
        f.push(b"123456789\n");
        assert_eq!(lines(&mut f), vec![b"<too long>".to_vec()]);
    }

    #[test]
    fn an_encoded_line_never_holds_a_raw_lf() {
        let request = Request::Query {
            jsonrpc: JsonRpc::V2,
            id: 3,
            params: QueryParams {
                text: "a\nb\r\u{2028}\u{0}".to_owned(),
                command: None,
                args: Vec::new(),
                filter: None,
                cursor: None,
                view: None,
            },
        };
        let mut out = Vec::new();
        encode(&request, 1024, &mut out).unwrap();
        assert_eq!(out.last(), Some(&b'\n'));
        assert!(!out[..out.len() - 1].contains(&b'\n'));
        assert!(!out[..out.len() - 1].contains(&b'\r'));
        assert_eq!(encode(&request, 10, &mut out), Err(EncodeError::TooLong));
        assert_eq!(out, Vec::<u8>::new());
    }

    #[test]
    fn line_and_paragraph_separators_go_out_escaped() {
        // Node's readline ends a line at U+2028 and U+2029 too, so they never reach the wire raw.
        let request = Request::Query {
            jsonrpc: JsonRpc::V2,
            id: 3,
            params: QueryParams {
                text: "a\u{2028}b\u{2029}c".to_owned(),
                command: None,
                args: Vec::new(),
                filter: None,
                cursor: None,
                view: None,
            },
        };
        let mut out = Vec::new();
        encode(&request, 1024, &mut out).unwrap();
        let text = std::str::from_utf8(&out).unwrap();
        assert!(
            !text.contains('\u{2028}') && !text.contains('\u{2029}'),
            "{text}"
        );
        assert!(text.contains(r"a\u2028b\u2029c"), "{text}");
        let back: Request = serde_json::from_str(text.trim_end()).unwrap();
        assert_eq!(back, request);
    }
}
