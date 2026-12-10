//! Small, safe XML reader shared by editor state files and property-list imports.
//!
//! Accepts elements, attributes, text, predefined entities, numeric character references,
//! comments, CDATA, and the XML declaration. Refuses DOCTYPE declarations (except the bare
//! property-list DOCTYPE without an internal subset in [`parse_plist`]), non-XML processing
//! instructions, deep nesting, oversized inputs, and excessive element counts.

use thiserror::Error;

/// Maximum XML input byte length (16 MiB), bounding memory on huge files.
pub const MAX_XML_BYTES: usize = 16 * 1024 * 1024;
/// Maximum XML element nesting depth.
pub const MAX_XML_DEPTH: usize = 32;
/// Maximum XML elements allowed in one document.
pub const MAX_XML_ELEMENTS: usize = 100_000;

/// Failure parsing an XML document.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum XmlError {
    /// Input exceeded [`MAX_XML_BYTES`].
    #[error("xml input exceeds byte limit")]
    TooLarge,
    /// Input contained a forbidden DOCTYPE declaration.
    #[error("xml doctype is forbidden")]
    DoctypeForbidden,
    /// Input contained a processing instruction other than `<?xml ...?>`.
    #[error("xml processing instruction is forbidden")]
    ProcessingInstructionForbidden,
    /// Element nesting exceeded [`MAX_XML_DEPTH`].
    #[error("xml nesting too deep")]
    TooDeep,
    /// Element count exceeded [`MAX_XML_ELEMENTS`].
    #[error("xml element count exceeds limit")]
    TooManyElements,
    /// Syntax error (unterminated tag, mismatched closing tag, invalid entity).
    #[error("malformed xml")]
    Malformed,
}

/// One parsed XML element node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Element {
    /// Raw element tag name (may include a namespace prefix).
    pub name: String,
    /// Resolved XML namespace URI (empty when none is in scope).
    pub namespace: String,
    /// Local element name with any namespace prefix stripped.
    pub local_name: String,
    /// Attribute `(name, decoded_value)` pairs.
    pub attrs: Vec<(String, String)>,
    /// Namespace-resolved attributes `(namespace_uri, local_name, decoded_value)` excluding `xmlns`.
    pub ns_attrs: Vec<(String, String, String)>,
    /// Child elements.
    pub children: Vec<Element>,
    /// Concatenated decoded text content.
    pub text: String,
}

impl Element {
    /// Returns the first attribute with `name`.
    #[must_use]
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    /// Returns true when this element's resolved `(namespace, local_name)` matches `(ns, local)`.
    #[must_use]
    pub fn is_ns(&self, ns: &str, local: &str) -> bool {
        self.namespace == ns && self.local_name == local
    }

    /// Returns the first direct child matching `(ns, local)`.
    #[must_use]
    pub fn child_ns(&self, ns: &str, local: &str) -> Option<&Element> {
        self.children.iter().find(|c| c.is_ns(ns, local))
    }

    /// Iterates direct children matching `(ns, local)`.
    pub fn children_ns<'a>(
        &'a self,
        ns: &'a str,
        local: &'a str,
    ) -> impl Iterator<Item = &'a Element> {
        self.children.iter().filter(move |c| c.is_ns(ns, local))
    }

    /// Returns the first attribute matching `(ns, local)`.
    #[cfg(test)]
    #[must_use]
    pub fn attr_ns(&self, ns: &str, local: &str) -> Option<&str> {
        self.ns_attrs
            .iter()
            .find(|(a_ns, a_local, _)| a_ns == ns && a_local == local)
            .map(|(_, _, v)| v.as_str())
    }
}

/// Parses an XML document into its root element, refusing any DOCTYPE declaration.
pub fn parse(input: &str) -> Result<Element, XmlError> {
    parse_with_options(input, false)
}

/// Parses an XML property list into its root element, skipping a bare `<!DOCTYPE plist ...>`
/// with no internal subset and refusing any other DOCTYPE or internal subset.
pub fn parse_plist(input: &str) -> Result<Element, XmlError> {
    parse_with_options(input, true)
}

fn parse_with_options(input: &str, allow_plist_doctype: bool) -> Result<Element, XmlError> {
    if input.len() > MAX_XML_BYTES {
        return Err(XmlError::TooLarge);
    }
    let src = input.strip_prefix('\u{feff}').unwrap_or(input);
    let bytes = src.as_bytes();
    let mut parser = Parser {
        src,
        bytes,
        pos: 0,
        elements: 0,
        ns_stack: Vec::new(),
    };
    let mut root: Option<Element> = None;
    loop {
        parser.skip_ws();
        if parser.eof() {
            break;
        }
        if parser.starts_with(b"<?") {
            parser.parse_pi()?;
        } else if parser.starts_with(b"<!--") {
            parser.skip_comment()?;
        } else if parser.starts_with(b"<!DOCTYPE") || parser.starts_with(b"<!doctype") {
            if allow_plist_doctype && root.is_none() {
                parser.skip_plist_doctype()?;
            } else {
                return Err(XmlError::DoctypeForbidden);
            }
        } else if parser.starts_with(b"<!") {
            return Err(XmlError::Malformed);
        } else if parser.peek() == Some(b'<') {
            if root.is_some() {
                return Err(XmlError::Malformed);
            }
            root = Some(parser.parse_element(1)?);
        } else {
            return Err(XmlError::Malformed);
        }
    }
    root.ok_or(XmlError::Malformed)
}

struct Parser<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
    elements: usize,
    ns_stack: Vec<Vec<(String, String)>>,
}

impl<'a> Parser<'a> {
    fn eof(&self) -> bool {
        self.pos >= self.bytes.len()
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn starts_with(&self, needle: &[u8]) -> bool {
        self.bytes[self.pos..].starts_with(needle)
    }

    fn skip_ws(&mut self) {
        while let Some(b) = self.peek() {
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn parse_pi(&mut self) -> Result<(), XmlError> {
        self.pos += 2;
        let name = self.read_name()?;
        if name != "xml" {
            return Err(XmlError::ProcessingInstructionForbidden);
        }
        let rest = &self.src[self.pos..];
        let end = rest.find("?>").ok_or(XmlError::Malformed)?;
        self.pos += end + 2;
        Ok(())
    }

    fn skip_comment(&mut self) -> Result<(), XmlError> {
        self.pos += 4;
        let rest = &self.src[self.pos..];
        let end = rest.find("-->").ok_or(XmlError::Malformed)?;
        self.pos += end + 3;
        Ok(())
    }

    // Skips `<!DOCTYPE plist ...>` only when the root name is `plist` and there is no `[`
    // internal subset (so no entity declaration can ever appear).
    fn skip_plist_doctype(&mut self) -> Result<(), XmlError> {
        self.pos += 9; // "<!DOCTYPE"
        self.skip_ws();
        let name = self.read_name()?;
        if name != "plist" {
            return Err(XmlError::DoctypeForbidden);
        }
        let mut in_quote: Option<u8> = None;
        while let Some(b) = self.peek() {
            self.pos += 1;
            if let Some(q) = in_quote {
                if b == q {
                    in_quote = None;
                }
                continue;
            }
            match b {
                b'"' | b'\'' => in_quote = Some(b),
                b'[' => return Err(XmlError::DoctypeForbidden),
                b'>' => return Ok(()),
                _ => {}
            }
        }
        Err(XmlError::Malformed)
    }

    fn read_name(&mut self) -> Result<&'a str, XmlError> {
        let start = self.pos;
        while let Some(b) = self.peek() {
            if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b':' | b'.') {
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos == start {
            return Err(XmlError::Malformed);
        }
        Ok(&self.src[start..self.pos])
    }

    fn lookup_ns(&self, prefix: &str) -> String {
        if prefix == "xml" {
            return "http://www.w3.org/XML/1998/namespace".to_owned();
        }
        for frame in self.ns_stack.iter().rev() {
            if let Some((_, uri)) = frame.iter().rev().find(|(p, _)| p == prefix) {
                return uri.clone();
            }
        }
        String::new()
    }

    fn resolve_qname(&self, raw: &str, is_attr: bool) -> (String, String) {
        if let Some((prefix, local)) = raw.split_once(':') {
            (self.lookup_ns(prefix), local.to_owned())
        } else if is_attr {
            // Unprefixed attributes do not inherit the default XML namespace.
            (String::new(), raw.to_owned())
        } else {
            (self.lookup_ns(""), raw.to_owned())
        }
    }

    fn parse_element(&mut self, depth: usize) -> Result<Element, XmlError> {
        if depth > MAX_XML_DEPTH {
            return Err(XmlError::TooDeep);
        }
        self.elements += 1;
        if self.elements > MAX_XML_ELEMENTS {
            return Err(XmlError::TooManyElements);
        }
        if self.peek() != Some(b'<') {
            return Err(XmlError::Malformed);
        }
        self.pos += 1;
        let name = self.read_name()?.to_owned();
        let attrs = self.parse_attrs()?;

        let mut ns_frame = Vec::new();
        for (k, v) in &attrs {
            if k == "xmlns" {
                ns_frame.push((String::new(), v.clone()));
            } else if let Some(prefix) = k.strip_prefix("xmlns:") {
                ns_frame.push((prefix.to_owned(), v.clone()));
            }
        }
        self.ns_stack.push(ns_frame);

        let (namespace, local_name) = self.resolve_qname(&name, false);
        let ns_attrs: Vec<(String, String, String)> = attrs
            .iter()
            .filter(|(k, _)| k != "xmlns" && !k.starts_with("xmlns:"))
            .map(|(k, v)| {
                let (a_ns, a_local) = self.resolve_qname(k, true);
                (a_ns, a_local, v.clone())
            })
            .collect();

        if self.starts_with(b"/>") {
            self.pos += 2;
            self.ns_stack.pop();
            return Ok(Element {
                name,
                namespace,
                local_name,
                attrs,
                ns_attrs,
                children: Vec::new(),
                text: String::new(),
            });
        }
        if self.peek() != Some(b'>') {
            self.ns_stack.pop();
            return Err(XmlError::Malformed);
        }
        self.pos += 1;

        let mut children = Vec::new();
        let mut text = String::new();
        let res = self.parse_children(&name, depth, &mut children, &mut text);
        self.ns_stack.pop();
        res?;
        Ok(Element {
            name,
            namespace,
            local_name,
            attrs,
            ns_attrs,
            children,
            text,
        })
    }

    fn parse_attrs(&mut self) -> Result<Vec<(String, String)>, XmlError> {
        let mut attrs = Vec::new();
        loop {
            self.skip_ws();
            match self.peek() {
                None => return Err(XmlError::Malformed),
                Some(b'>' | b'/') => return Ok(attrs),
                _ => {}
            }
            let key = self.read_name()?.to_owned();
            self.skip_ws();
            if self.peek() != Some(b'=') {
                return Err(XmlError::Malformed);
            }
            self.pos += 1;
            self.skip_ws();
            let Some(quote @ (b'"' | b'\'')) = self.peek() else {
                return Err(XmlError::Malformed);
            };
            self.pos += 1;
            let start = self.pos;
            while let Some(b) = self.peek() {
                if b == quote {
                    break;
                }
                self.pos += 1;
            }
            if self.peek() != Some(quote) {
                return Err(XmlError::Malformed);
            }
            let raw_val = &self.src[start..self.pos];
            self.pos += 1;
            attrs.push((key, decode_entities(raw_val)?));
        }
    }

    fn parse_children(
        &mut self,
        open_name: &str,
        depth: usize,
        children: &mut Vec<Element>,
        text: &mut String,
    ) -> Result<(), XmlError> {
        loop {
            if self.eof() {
                return Err(XmlError::Malformed);
            }
            if self.starts_with(b"</") {
                self.pos += 2;
                let close = self.read_name()?;
                self.skip_ws();
                if close != open_name || self.peek() != Some(b'>') {
                    return Err(XmlError::Malformed);
                }
                self.pos += 1;
                return Ok(());
            }
            if self.starts_with(b"<!--") {
                self.skip_comment()?;
            } else if self.starts_with(b"<![CDATA[") {
                self.pos += 9;
                let rest = &self.src[self.pos..];
                let end = rest.find("]]>").ok_or(XmlError::Malformed)?;
                text.push_str(&rest[..end]);
                self.pos += end + 3;
            } else if self.starts_with(b"<!DOCTYPE") || self.starts_with(b"<!doctype") {
                return Err(XmlError::DoctypeForbidden);
            } else if self.starts_with(b"<?") {
                self.parse_pi()?;
            } else if self.peek() == Some(b'<') {
                children.push(self.parse_element(depth + 1)?);
            } else {
                let start = self.pos;
                while let Some(b) = self.peek() {
                    if b == b'<' {
                        break;
                    }
                    self.pos += 1;
                }
                text.push_str(&decode_entities(&self.src[start..self.pos])?);
            }
        }
    }
}

fn decode_entities(input: &str) -> Result<String, XmlError> {
    if !input.contains('&') {
        return Ok(input.to_owned());
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        let semi = after.find(';').ok_or(XmlError::Malformed)?;
        let entity = &after[..semi];
        match entity {
            "amp" => out.push('&'),
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            _ if entity.starts_with('#') => {
                let code = if let Some(hex) = entity
                    .strip_prefix("#x")
                    .or_else(|| entity.strip_prefix("#X"))
                {
                    u32::from_str_radix(hex, 16).map_err(|_| XmlError::Malformed)?
                } else {
                    entity[1..]
                        .parse::<u32>()
                        .map_err(|_| XmlError::Malformed)?
                };
                let ch = char::from_u32(code).ok_or(XmlError::Malformed)?;
                out.push(ch);
            }
            _ => return Err(XmlError::Malformed),
        }
        rest = &after[semi + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::{XmlError, parse, parse_plist};

    #[test]
    fn xml_refuses_a_doctype() {
        let bomb = "<!DOCTYPE lolz [<!ENTITY lol \"lol\">]><root>&lol;</root>";
        assert_eq!(parse(bomb), Err(XmlError::DoctypeForbidden));
        let ext = "<!DOCTYPE foo SYSTEM \"file:///etc/passwd\"><foo/>";
        assert_eq!(parse(ext), Err(XmlError::DoctypeForbidden));
    }

    #[test]
    fn plist_skips_bare_plist_doctype_and_refuses_others() {
        let doc = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><array/></plist>"#;
        let root = parse_plist(doc).unwrap();
        assert_eq!(root.name, "plist");
        assert_eq!(root.children.len(), 1);

        let with_subset = "<!DOCTYPE plist [<!ENTITY lol \"lol\">]><plist>&lol;</plist>";
        assert_eq!(parse_plist(with_subset), Err(XmlError::DoctypeForbidden));

        let other = "<!DOCTYPE html><html/>";
        assert_eq!(parse_plist(other), Err(XmlError::DoctypeForbidden));
    }

    #[test]
    fn xml_refuses_deep_nesting() {
        let mut doc = String::new();
        for _ in 0..40 {
            doc.push_str("<a>");
        }
        for _ in 0..40 {
            doc.push_str("</a>");
        }
        assert_eq!(parse(&doc), Err(XmlError::TooDeep));
    }

    #[test]
    fn xml_refuses_too_many_elements() {
        let mut doc = String::from("<root>");
        for _ in 0..100_005 {
            doc.push_str("<e/>");
        }
        doc.push_str("</root>");
        assert_eq!(parse(&doc), Err(XmlError::TooManyElements));
    }

    #[test]
    fn xml_reads_entities_and_cdata() {
        let doc = r#"<?xml version="1.0" encoding="UTF-8"?>
            <root a="1 &amp; 2 &quot;x&quot; &#x2F;">
                <!-- ignored comment -->
                hello &lt;world&gt; &#65; <![CDATA[<raw>&tag]]>
            </root>"#;
        let root = parse(doc).unwrap();
        assert_eq!(root.name, "root");
        assert_eq!(root.attr("a"), Some("1 & 2 \"x\" /"));
        assert!(root.text.contains("hello <world> A <raw>&tag"));
    }

    #[test]
    fn xml_refuses_non_xml_pi_and_unterminated_tag() {
        assert_eq!(
            parse("<?php echo 1;?><root/>"),
            Err(XmlError::ProcessingInstructionForbidden)
        );
        assert_eq!(parse("<root><child></root>"), Err(XmlError::Malformed));
    }

    #[test]
    fn xml_resolves_default_prefixed_and_redeclared_namespaces() {
        let doc = r#"<?xml version="1.0" encoding="UTF-8"?>
<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:response>
    <d:href>/123/calendars/home/a.ics</d:href>
    <propstat xmlns="DAV:">
      <prop>
        <c:calendar-data c:ver="2" raw="yes"><![CDATA[BEGIN:VCALENDAR
END:VCALENDAR]]></c:calendar-data>
        <x:tag xmlns:x="urn:one"/>
        <x:tag xmlns:x="urn:two"/>
      </prop>
    </propstat>
  </d:response>
</d:multistatus>"#;
        let root = parse(doc).unwrap();
        assert!(root.is_ns("DAV:", "multistatus"));
        let resp = root.child_ns("DAV:", "response").unwrap();
        assert_eq!(
            resp.child_ns("DAV:", "href").unwrap().text,
            "/123/calendars/home/a.ics"
        );
        let propstat = resp.child_ns("DAV:", "propstat").unwrap();
        let prop = propstat.child_ns("DAV:", "prop").unwrap();
        let cal_data = prop
            .child_ns("urn:ietf:params:xml:ns:caldav", "calendar-data")
            .unwrap();
        assert_eq!(
            cal_data.attr_ns("urn:ietf:params:xml:ns:caldav", "ver"),
            Some("2")
        );
        // Unprefixed attributes do not inherit the default namespace.
        assert_eq!(cal_data.attr_ns("", "raw"), Some("yes"));
        assert_eq!(cal_data.attr_ns("DAV:", "raw"), None);
        assert!(cal_data.text.starts_with("BEGIN:VCALENDAR"));
        assert!(prop.child_ns("urn:one", "tag").is_some());
        assert!(prop.child_ns("urn:two", "tag").is_some());
    }
}
