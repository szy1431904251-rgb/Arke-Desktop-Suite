//! Minimal, dependency-free RFC 8259 JSON parser and pretty-printer that preserves
//! object key order and all unknown fields when patching Argus's `settings.json`.

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum JVal {
    Null,
    Bool(bool),
    Num(String),
    Str(String),
    Arr(Vec<JVal>),
    Obj(Vec<(String, JVal)>),
}

impl JVal {
    pub(crate) fn empty_obj() -> Self {
        Self::Obj(Vec::new())
    }

    pub(crate) fn get(&self, key: &str) -> Option<&JVal> {
        match self {
            Self::Obj(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub(crate) fn get_str(&self, key: &str) -> Option<&str> {
        match self.get(key) {
            Some(Self::Str(s)) => Some(s.as_str()),
            _ => None,
        }
    }

    pub(crate) fn get_bool(&self, key: &str) -> Option<bool> {
        match self.get(key) {
            Some(Self::Bool(b)) => Some(*b),
            _ => None,
        }
    }

    pub(crate) fn get_u64(&self, key: &str) -> Option<u64> {
        match self.get(key) {
            Some(Self::Num(n)) => n.parse::<u64>().ok(),
            _ => None,
        }
    }

    pub(crate) fn is_null(&self, key: &str) -> bool {
        matches!(self.get(key), Some(Self::Null))
    }

    pub(crate) fn set_key(&mut self, key: &str, val: JVal) {
        if let Self::Obj(entries) = self {
            if let Some((_, existing)) = entries.iter_mut().find(|(k, _)| k == key) {
                *existing = val;
            } else {
                entries.push((key.to_string(), val));
            }
        }
    }

    #[allow(dead_code)]
    pub(crate) fn remove_key(&mut self, key: &str) {
        if let Self::Obj(entries) = self {
            entries.retain(|(k, _)| k != key);
        }
    }

    pub(crate) fn ensure_obj(&mut self, key: &str) -> &mut JVal {
        if let Self::Obj(entries) = self {
            if let Some(idx) = entries.iter().position(|(k, _)| k == key) {
                if !matches!(entries[idx].1, Self::Obj(_)) {
                    entries[idx].1 = Self::empty_obj();
                }
                return &mut entries[idx].1;
            }
            entries.push((key.to_string(), Self::empty_obj()));
            return &mut entries.last_mut().unwrap().1;
        }
        *self = Self::empty_obj();
        self.ensure_obj(key)
    }

    pub(crate) fn parse(input: &str) -> Result<Self, String> {
        let s = input.strip_prefix('\u{feff}').unwrap_or(input);
        let mut p = Parser { bytes: s.as_bytes(), pos: 0 };
        let val = p.parse_value(0)?;
        p.skip_ws();
        if p.pos != p.bytes.len() {
            return Err(format!("trailing bytes at offset {}", p.pos));
        }
        Ok(val)
    }

    pub(crate) fn to_pretty_string(&self) -> String {
        let mut out = String::new();
        self.write_pretty(&mut out, 0);
        out.push('\n');
        out
    }

    fn write_pretty(&self, out: &mut String, indent: usize) {
        match self {
            Self::Null => out.push_str("null"),
            Self::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Self::Num(n) => out.push_str(n),
            Self::Str(s) => write_json_str(out, s),
            Self::Arr(items) => {
                if items.is_empty() {
                    out.push_str("[]");
                    return;
                }
                out.push_str("[\n");
                for (i, item) in items.iter().enumerate() {
                    push_indent(out, indent + 2);
                    item.write_pretty(out, indent + 2);
                    if i + 1 < items.len() {
                        out.push(',');
                    }
                    out.push('\n');
                }
                push_indent(out, indent);
                out.push(']');
            }
            Self::Obj(entries) => {
                if entries.is_empty() {
                    out.push_str("{}");
                    return;
                }
                out.push_str("{\n");
                for (i, (k, v)) in entries.iter().enumerate() {
                    push_indent(out, indent + 2);
                    write_json_str(out, k);
                    out.push_str(": ");
                    v.write_pretty(out, indent + 2);
                    if i + 1 < entries.len() {
                        out.push(',');
                    }
                    out.push('\n');
                }
                push_indent(out, indent);
                out.push('}');
            }
        }
    }
}

fn push_indent(out: &mut String, spaces: usize) {
    for _ in 0..spaces {
        out.push(' ');
    }
}

fn write_json_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

const MAX_DEPTH: usize = 64;

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.pos += 1;
        }
    }

    fn expect(&mut self, b: u8) -> Result<(), String> {
        if self.peek() == Some(b) {
            self.pos += 1;
            Ok(())
        } else {
            Err(format!("expected '{}' at offset {}", b as char, self.pos))
        }
    }

    fn consume_lit(&mut self, lit: &[u8]) -> Result<(), String> {
        if self.bytes.get(self.pos..self.pos + lit.len()) == Some(lit) {
            self.pos += lit.len();
            Ok(())
        } else {
            Err(format!("invalid literal at offset {}", self.pos))
        }
    }

    fn parse_value(&mut self, depth: usize) -> Result<JVal, String> {
        if depth > MAX_DEPTH {
            return Err("json nesting too deep".into());
        }
        self.skip_ws();
        match self.peek() {
            Some(b'n') => { self.consume_lit(b"null")?; Ok(JVal::Null) }
            Some(b't') => { self.consume_lit(b"true")?; Ok(JVal::Bool(true)) }
            Some(b'f') => { self.consume_lit(b"false")?; Ok(JVal::Bool(false)) }
            Some(b'"') => self.parse_string().map(JVal::Str),
            Some(b'[') => self.parse_array(depth + 1),
            Some(b'{') => self.parse_object(depth + 1),
            Some(b'-' | b'0'..=b'9') => self.parse_number(),
            _ => Err(format!("unexpected byte at offset {}", self.pos)),
        }
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.expect(b'"')?;
        let mut out = String::new();
        let mut start = self.pos;
        while let Some(&b) = self.bytes.get(self.pos) {
            match b {
                b'"' => {
                    let chunk = std::str::from_utf8(&self.bytes[start..self.pos])
                        .map_err(|e| e.to_string())?;
                    out.push_str(chunk);
                    self.pos += 1;
                    return Ok(out);
                }
                b'\\' => {
                    let chunk = std::str::from_utf8(&self.bytes[start..self.pos])
                        .map_err(|e| e.to_string())?;
                    out.push_str(chunk);
                    self.pos += 1;
                    let esc = self.peek().ok_or_else(|| "unterminated escape".to_string())?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\x08'),
                        b'f' => out.push('\x0c'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let code = self.parse_hex4()?;
                            let ch = if (0xD800..=0xDBFF).contains(&code) {
                                if self.bytes.get(self.pos..self.pos + 2) != Some(b"\\u") {
                                    return Err("missing low surrogate".into());
                                }
                                self.pos += 2;
                                let low = self.parse_hex4()?;
                                if !(0xDC00..=0xDFFF).contains(&low) {
                                    return Err("invalid low surrogate".into());
                                }
                                let cp = 0x10000
                                    + (((code as u32 - 0xD800) << 10) | (low as u32 - 0xDC00));
                                char::from_u32(cp).ok_or_else(|| "invalid code point".to_string())?
                            } else {
                                char::from_u32(code as u32)
                                    .ok_or_else(|| "invalid unicode scalar".to_string())?
                            };
                            out.push(ch);
                        }
                        _ => return Err(format!("invalid escape at offset {}", self.pos)),
                    }
                    start = self.pos;
                }
                c if c < 0x20 => return Err(format!("unescaped control char at offset {}", self.pos)),
                _ => self.pos += 1,
            }
        }
        Err("unterminated string".into())
    }

    fn parse_hex4(&mut self) -> Result<u16, String> {
        let slice = self
            .bytes
            .get(self.pos..self.pos + 4)
            .ok_or_else(|| "short unicode escape".to_string())?;
        let text = std::str::from_utf8(slice).map_err(|e| e.to_string())?;
        let v = u16::from_str_radix(text, 16).map_err(|e| e.to_string())?;
        self.pos += 4;
        Ok(v)
    }

    fn parse_number(&mut self) -> Result<JVal, String> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek() {
            Some(b'0') => self.pos += 1,
            Some(b'1'..=b'9') => {
                self.pos += 1;
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => return Err(format!("invalid number at offset {}", self.pos)),
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            let digits_start = self.pos;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
            if self.pos == digits_start {
                return Err("empty fraction in number".into());
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            let exp_start = self.pos;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
            if self.pos == exp_start {
                return Err("empty exponent in number".into());
            }
        }
        let text = std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|e| e.to_string())?;
        Ok(JVal::Num(text.to_string()))
    }

    fn parse_array(&mut self, depth: usize) -> Result<JVal, String> {
        self.expect(b'[')?;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JVal::Arr(items));
        }
        loop {
            items.push(self.parse_value(depth)?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JVal::Arr(items));
                }
                _ => return Err(format!("expected ',' or ']' at offset {}", self.pos)),
            }
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<JVal, String> {
        self.expect(b'{')?;
        let mut entries = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JVal::Obj(entries));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            self.expect(b':')?;
            let val = self.parse_value(depth)?;
            if let Some((_, existing)) = entries.iter_mut().find(|(k, _)| k == &key) {
                *existing = val;
            } else {
                entries.push((key, val));
            }
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JVal::Obj(entries));
                }
                _ => return Err(format!("expected ',' or '}}' at offset {}", self.pos)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_nested_objects_unicode_escapes_and_preserves_unknown_keys() {
        let raw = r#"{
  "seenVersion": "0.9.9",
  "rules": [{"name": "game.exe", "note": "line1\n\"quoted\"\\中文\u0021\uD83D\uDE00"}],
  "thresholds": {"cpu": {"high": 88.5, "critical": 96, "hold": 5}},
  "historyKeepDays": null,
  "taskbarMonitor": {
    "enabled": true,
    "offsets": {"tray": 24, "start": 112}
  }
}"#;
        let mut val = JVal::parse(raw).unwrap();
        assert_eq!(val.get_str("seenVersion"), Some("0.9.9"));
        assert!(val.is_null("historyKeepDays"));
        assert_eq!(val.get("historyKeepDays"), Some(&JVal::Null));
        assert_eq!(val.get("missing"), None);

        {
            let tb = val.ensure_obj("taskbarMonitor");
            tb.set_key("place", JVal::Str("tray".into()));
            tb.set_key("rows", JVal::Num("1".into()));
        }
        val.set_key("theme", JVal::Str("dark".into()));

        let encoded = val.to_pretty_string();
        let reparsed = JVal::parse(&encoded).unwrap();
        assert_eq!(reparsed.get_str("seenVersion"), Some("0.9.9"));
        assert_eq!(reparsed.get_str("theme"), Some("dark"));
        assert!(reparsed.is_null("historyKeepDays"));
        assert_eq!(reparsed.get("rules"), val.get("rules"));
        assert_eq!(reparsed.get("thresholds"), val.get("thresholds"));
        let tb = reparsed.get("taskbarMonitor").unwrap();
        assert_eq!(tb.get_bool("enabled"), Some(true));
        assert_eq!(tb.get_str("place"), Some("tray"));
        assert_eq!(tb.get_u64("rows"), Some(1));
        assert_eq!(
            tb.get("offsets").and_then(|o| o.get_u64("tray")),
            Some(24)
        );
    }

    #[test]
    fn rejects_invalid_or_corrupt_json() {
        for bad in ["", "{", "{\"a\":1", "{\"a\":}", "{\"a\":01}", "{\"a\":\"\n\"}", "true trailing"] {
            assert!(JVal::parse(bad).is_err(), "expected error for {bad:?}");
        }
    }
}
