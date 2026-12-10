//! Small single-pass JSON scanner that records 1-based `(line, col)` positions for top-level
//! object keys and `settings[n].key` entries in `plugin.json`. Run only when a manifest has an
//! error or when checking unknown top-level fields.

use std::collections::BTreeMap;

/// 1-based line and column in a JSON document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pos {
    /// 1-based line.
    pub line: usize,
    /// 1-based column.
    pub col: usize,
}

impl Pos {
    /// The start of the file, used when a required key is absent.
    pub const START: Pos = Pos { line: 1, col: 1 };
}

/// Key positions extracted from a JSON object.
#[derive(Debug, Default)]
pub struct ManifestPositions {
    /// Top-level key name -> first occurrence position.
    pub top: BTreeMap<String, Pos>,
    /// All top-level keys in source order, for unknown-field warnings.
    pub top_order: Vec<(String, Pos)>,
    /// Position of the `key` field (or object start) for each element of `settings`.
    pub settings: Vec<Pos>,
}

impl ManifestPositions {
    /// Scans `text` for top-level keys and `settings[n]` key positions.
    #[must_use]
    pub fn scan(text: &str) -> ManifestPositions {
        let mut scanner = Scanner::new(text);
        scanner.scan_root()
    }

    /// Position of a top-level key, or `1:1` when absent.
    #[must_use]
    pub fn top_or_start(&self, key: &str) -> Pos {
        self.top.get(key).copied().unwrap_or(Pos::START)
    }

    /// Position of `settings[index].key`, falling back to `settings` then `1:1`.
    #[must_use]
    pub fn setting_or_start(&self, index: usize) -> Pos {
        self.settings
            .get(index)
            .copied()
            .unwrap_or_else(|| self.top_or_start("settings"))
    }
}

struct Scanner<'a> {
    bytes: &'a [u8],
    index: usize,
    line: usize,
    col: usize,
}

impl<'a> Scanner<'a> {
    fn new(text: &'a str) -> Scanner<'a> {
        Scanner {
            bytes: text.as_bytes(),
            index: 0,
            line: 1,
            col: 1,
        }
    }

    fn pos(&self) -> Pos {
        Pos {
            line: self.line,
            col: self.col,
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.index).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let b = self.peek()?;
        self.index += 1;
        if b == b'\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(b)
    }

    fn skip_ws(&mut self) {
        while let Some(b) = self.peek() {
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                self.bump();
            } else {
                break;
            }
        }
    }

    fn scan_root(&mut self) -> ManifestPositions {
        let mut out = ManifestPositions::default();
        self.skip_ws();
        if self.peek() != Some(b'{') {
            return out;
        }
        self.bump();
        loop {
            self.skip_ws();
            if matches!(self.peek(), None | Some(b'}')) {
                break;
            }
            let key_pos = self.pos();
            let Some(key) = self.read_string() else {
                break;
            };
            self.skip_ws();
            if self.bump() != Some(b':') {
                break;
            }
            out.top.entry(key.clone()).or_insert(key_pos);
            out.top_order.push((key.clone(), key_pos));
            self.skip_ws();
            if key == "settings" && self.peek() == Some(b'[') {
                self.scan_settings_array(&mut out.settings);
            } else {
                self.skip_value();
            }
            self.skip_ws();
            if self.peek() == Some(b',') {
                self.bump();
            } else {
                break;
            }
        }
        out
    }

    fn scan_settings_array(&mut self, out: &mut Vec<Pos>) {
        self.bump(); // '['
        loop {
            self.skip_ws();
            if matches!(self.peek(), None | Some(b']')) {
                self.bump();
                break;
            }
            if self.peek() == Some(b'{') {
                out.push(self.scan_setting_object());
            } else {
                out.push(self.pos());
                self.skip_value();
            }
            self.skip_ws();
            if self.peek() == Some(b',') {
                self.bump();
            } else {
                if self.peek() == Some(b']') {
                    self.bump();
                }
                break;
            }
        }
    }

    fn scan_setting_object(&mut self) -> Pos {
        let obj_pos = self.pos();
        let mut key_field_pos = None;
        self.bump(); // '{'
        loop {
            self.skip_ws();
            if matches!(self.peek(), None | Some(b'}')) {
                self.bump();
                break;
            }
            let field_pos = self.pos();
            let Some(field) = self.read_string() else {
                break;
            };
            self.skip_ws();
            if self.bump() != Some(b':') {
                break;
            }
            if field == "key" && key_field_pos.is_none() {
                key_field_pos = Some(field_pos);
            }
            self.skip_ws();
            self.skip_value();
            self.skip_ws();
            if self.peek() == Some(b',') {
                self.bump();
            } else {
                if self.peek() == Some(b'}') {
                    self.bump();
                }
                break;
            }
        }
        key_field_pos.unwrap_or(obj_pos)
    }

    fn read_string(&mut self) -> Option<String> {
        if self.bump() != Some(b'"') {
            return None;
        }
        let start = self.index;
        let mut has_escape = false;
        while let Some(b) = self.bump() {
            if b == b'\\' {
                has_escape = true;
                self.bump()?;
            } else if b == b'"' {
                let raw = &self.bytes[start..self.index - 1];
                if !has_escape {
                    return std::str::from_utf8(raw).ok().map(str::to_owned);
                }
                let quoted = &self.bytes[start - 1..self.index];
                return serde_json::from_slice::<String>(quoted).ok();
            }
        }
        None
    }

    fn skip_value(&mut self) {
        self.skip_ws();
        match self.peek() {
            Some(b'"') => {
                let _ = self.read_string();
            }
            Some(b'{') => self.skip_delimited(b'{', b'}'),
            Some(b'[') => self.skip_delimited(b'[', b']'),
            Some(_) => {
                while let Some(b) = self.peek() {
                    if matches!(b, b',' | b'}' | b']' | b' ' | b'\t' | b'\r' | b'\n') {
                        break;
                    }
                    self.bump();
                }
            }
            None => {}
        }
    }

    fn skip_delimited(&mut self, open: u8, close: u8) {
        let mut depth = 0_usize;
        while let Some(b) = self.peek() {
            if b == b'"' {
                let _ = self.read_string();
            } else if b == open {
                depth += 1;
                self.bump();
            } else if b == close {
                self.bump();
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    break;
                }
            } else {
                self.bump();
            }
        }
    }
}
