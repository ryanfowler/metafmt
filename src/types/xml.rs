use std::borrow::Cow;

use quick_xml::{
    events::{BytesStart, Event},
    Reader,
};

use super::Format;

const INDENT: &str = "  ";

#[derive(Clone, Copy, Default)]
pub(crate) struct Xml {}

impl Format for Xml {
    fn format(&self, input: &str) -> Result<String, String> {
        let normalized = normalize_line_endings(input);
        if normalized.trim().is_empty() {
            return Ok(String::new());
        }

        let nodes = parse_xml(&normalized)?;

        let mut out = String::with_capacity(normalized.len());
        for node in &nodes {
            if matches!(node, Node::Text(t) if t.trim().is_empty()) {
                continue;
            }
            if matches!(node, Node::Text(_) | Node::GeneralRef(_) | Node::CData(_)) {
                return Err("unexpected character data outside root element".to_string());
            }
            format_node(node, 0, false, &mut out);
            out.push('\n');
        }

        Ok(out)
    }
}

enum Node<'a> {
    Element(Element<'a>),
    Text(&'a str),
    GeneralRef(&'a str),
    CData(&'a str),
    Comment(&'a str),
    Decl(String),
    PI(&'a str),
    DocType(&'a str),
}

struct Element<'a> {
    name: String,
    attrs: Vec<(String, String)>,
    self_closing: bool,
    preserve_space: Option<bool>,
    children: Vec<Node<'a>>,
}

fn normalize_line_endings(input: &str) -> Cow<'_, str> {
    if !input.contains('\r') {
        return Cow::Borrowed(input);
    }
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push('\n');
        } else {
            out.push(c);
        }
    }
    Cow::Owned(out)
}

fn parse_element<'a>(start: &BytesStart<'_>, self_closing: bool) -> Result<Element<'a>, String> {
    let name = start.name().0.to_string();
    let mut attrs = Vec::new();
    let mut preserve_space = None;

    for attr in start.attributes() {
        let attr = attr.map_err(|err| format!("invalid XML attribute: {err}"))?;
        let key = attr.key.0;
        if key == "xml:space" {
            match attr.value.as_ref() {
                "preserve" => preserve_space = Some(true),
                "default" => preserve_space = Some(false),
                _ => {}
            }
        }
        attrs.push((key.to_string(), attr.value.into_owned()));
    }

    Ok(Element {
        name,
        attrs,
        self_closing,
        preserve_space,
        children: Vec::new(),
    })
}

fn parse_xml(input: &str) -> Result<Vec<Node<'_>>, String> {
    let mut reader = Reader::from_str(input);
    let config = reader.config_mut();
    config.check_end_names = true;
    config.check_comments = true;

    let mut root: Vec<Node<'_>> = Vec::new();
    let mut stack: Vec<Element<'_>> = Vec::new();

    loop {
        let event = reader
            .read_event()
            .map_err(|err| format!("XML parse error: {err}"))?;

        match event {
            Event::Start(e) => {
                let el = parse_element(&e, false)?;
                stack.push(el);
            }
            Event::Empty(e) => {
                let el = parse_element(&e, true)?;
                push_node(&mut root, &mut stack, Node::Element(el));
            }
            Event::End(_) => {
                let el = stack
                    .pop()
                    .ok_or_else(|| "unexpected closing XML tag".to_string())?;
                push_node(&mut root, &mut stack, Node::Element(el));
            }
            Event::Text(e) => {
                let Cow::Borrowed(text) = e.into_inner() else {
                    unreachable!("Reader::from_str always yields borrowed slices");
                };
                if !text.is_empty() {
                    push_node(&mut root, &mut stack, Node::Text(text));
                }
            }
            Event::GeneralRef(e) => {
                let Cow::Borrowed(name) = e.into_inner() else {
                    unreachable!("Reader::from_str always yields borrowed slices");
                };
                push_node(&mut root, &mut stack, Node::GeneralRef(name));
            }
            Event::CData(e) => {
                let Cow::Borrowed(text) = e.into_inner() else {
                    unreachable!("Reader::from_str always yields borrowed slices");
                };
                push_node(&mut root, &mut stack, Node::CData(text));
            }
            Event::Comment(e) => {
                let Cow::Borrowed(text) = e.into_inner() else {
                    unreachable!("Reader::from_str always yields borrowed slices");
                };
                push_node(&mut root, &mut stack, Node::Comment(text));
            }
            Event::Decl(e) => {
                push_node(&mut root, &mut stack, Node::Decl(e.as_ref().to_string()));
            }
            Event::PI(e) => {
                let Cow::Borrowed(text) = e.into_inner() else {
                    unreachable!("Reader::from_str always yields borrowed slices");
                };
                push_node(&mut root, &mut stack, Node::PI(text));
            }
            Event::DocType(e) => {
                let Cow::Borrowed(text) = e.into_inner() else {
                    unreachable!("Reader::from_str always yields borrowed slices");
                };
                push_node(&mut root, &mut stack, Node::DocType(text));
            }
            Event::Eof => break,
        }
    }

    if let Some(unclosed) = stack.pop() {
        return Err(format!("unclosed XML tag <{}>", unclosed.name));
    }

    Ok(root)
}

fn push_node<'a>(root: &mut Vec<Node<'a>>, stack: &mut [Element<'a>], node: Node<'a>) {
    if let Some(parent) = stack.last_mut() {
        parent.children.push(node);
    } else {
        root.push(node);
    }
}

fn write_indent(out: &mut String, depth: usize) {
    for _ in 0..depth {
        out.push_str(INDENT);
    }
}

fn write_attrs(out: &mut String, attrs: &[(String, String)]) {
    for (key, val) in attrs {
        out.push(' ');
        out.push_str(key);
        out.push('=');
        if val.contains('"') && !val.contains('\'') {
            out.push('\'');
            out.push_str(val);
            out.push('\'');
        } else {
            out.push('"');
            out.push_str(val);
            out.push('"');
        }
    }
}

fn has_significant_inline_content(children: &[Node<'_>]) -> bool {
    children.iter().any(|child| match child {
        Node::Text(t) => !t.trim().is_empty(),
        Node::GeneralRef(_) | Node::CData(_) => true,
        _ => false,
    })
}

fn is_all_whitespace(children: &[Node<'_>]) -> bool {
    children
        .iter()
        .all(|child| matches!(child, Node::Text(t) if t.trim().is_empty()))
}

fn format_node(node: &Node<'_>, depth: usize, preserve: bool, out: &mut String) {
    match node {
        Node::Element(el) => format_element(el, depth, preserve, out),
        Node::Text(t) => out.push_str(t),
        Node::GeneralRef(name) => {
            out.push('&');
            out.push_str(name);
            out.push(';');
        }
        Node::CData(text) => {
            out.push_str("<![CDATA[");
            out.push_str(text);
            out.push_str("]]>");
        }
        Node::Comment(text) => {
            out.push_str("<!--");
            out.push_str(text);
            out.push_str("-->");
        }
        Node::Decl(text) => {
            out.push_str("<?");
            out.push_str(text.trim());
            out.push_str("?>");
        }
        Node::PI(text) => {
            out.push_str("<?");
            out.push_str(text.trim());
            out.push_str("?>");
        }
        Node::DocType(text) => {
            out.push_str("<!DOCTYPE ");
            out.push_str(text.trim());
            out.push('>');
        }
    }
}

fn format_element(el: &Element<'_>, depth: usize, preserve: bool, out: &mut String) {
    out.push('<');
    out.push_str(&el.name);
    write_attrs(out, &el.attrs);

    if el.self_closing {
        out.push_str(" />");
        return;
    }

    out.push('>');

    let child_preserve = el.preserve_space.unwrap_or(preserve);

    if child_preserve {
        for child in &el.children {
            format_node(child, depth + 1, true, out);
        }
    } else if el.children.is_empty() || is_all_whitespace(&el.children) {
        // Keep empty element compact: <tag></tag>
    } else if has_significant_inline_content(&el.children) {
        // Preserve inline text / mixed content without injecting pretty-print whitespace.
        for child in &el.children {
            format_node(child, depth + 1, true, out);
        }
    } else {
        out.push('\n');
        for child in &el.children {
            if matches!(child, Node::Text(t) if t.trim().is_empty()) {
                continue;
            }
            write_indent(out, depth + 1);
            format_node(child, depth + 1, false, out);
            out.push('\n');
        }
        write_indent(out, depth);
    }

    out.push_str("</");
    out.push_str(&el.name);
    out.push('>');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_empty_and_whitespace() {
        let xml = Xml::default();
        assert_eq!(xml.format("").unwrap(), "");
        assert_eq!(xml.format("   \n\t  \r\n").unwrap(), "");
    }

    #[test]
    fn test_basic_xml_and_idempotency() {
        let xml = Xml::default();
        let input = r#"<?xml version="1.0" encoding="UTF-8"?><project><name>metafmt</name><version>0.1.9</version><empty  a = "1"   b = "2" /></project>"#;
        let expected = "\
<?xml version=\"1.0\" encoding=\"UTF-8\"?>
<project>
  <name>metafmt</name>
  <version>0.1.9</version>
  <empty a=\"1\" b=\"2\" />
</project>
";
        let formatted = xml.format(input).unwrap();
        assert_eq!(formatted, expected);
        assert_eq!(xml.format(&formatted).unwrap(), formatted);
    }

    #[test]
    fn test_comments_doctype_pi_and_cdata() {
        let xml = Xml::default();
        let input = r#"<?xml version="1.0"?><!DOCTYPE html><?xml-stylesheet type="text/xsl" href="style.xsl"?><!-- top comment --><root><!-- inner --><script><![CDATA[if (a < b && c > d) {}]]></script></root>"#;
        let expected = "\
<?xml version=\"1.0\"?>
<!DOCTYPE html>
<?xml-stylesheet type=\"text/xsl\" href=\"style.xsl\"?>
<!-- top comment -->
<root>
  <!-- inner -->
  <script><![CDATA[if (a < b && c > d) {}]]></script>
</root>
";
        let formatted = xml.format(input).unwrap();
        assert_eq!(formatted, expected);
        assert_eq!(xml.format(&formatted).unwrap(), formatted);
    }

    #[test]
    fn test_mixed_content_and_entities_preserved() {
        let xml = Xml::default();
        let input = "<doc><p>Hello <b>world</b> &amp; friends!</p></doc>";
        let expected = "\
<doc>
  <p>Hello <b>world</b> &amp; friends!</p>
</doc>
";
        let formatted = xml.format(input).unwrap();
        assert_eq!(formatted, expected);
        assert_eq!(xml.format(&formatted).unwrap(), formatted);
    }

    #[test]
    fn test_xml_space_preserve() {
        let xml = Xml::default();
        let input =
            "<root><pre xml:space=\"preserve\">  line 1\n  <span>  kept  </span>\n</pre></root>";
        let expected = "\
<root>
  <pre xml:space=\"preserve\">  line 1\n  <span>  kept  </span>\n</pre>
</root>
";
        let formatted = xml.format(input).unwrap();
        assert_eq!(formatted, expected);
        assert_eq!(xml.format(&formatted).unwrap(), formatted);
    }

    #[test]
    fn test_single_quoted_attribute_with_double_quote() {
        let xml = Xml::default();
        let input = r#"<tag title='say "hi"' other='plain' />"#;
        let expected = "<tag title='say \"hi\"' other=\"plain\" />\n";
        let formatted = xml.format(input).unwrap();
        assert_eq!(formatted, expected);
        assert_eq!(xml.format(&formatted).unwrap(), formatted);
    }

    #[test]
    fn test_crlf_normalization() {
        let xml = Xml::default();
        let input = "<root>\r\n  <a>1</a>\r\n</root>\r\n";
        assert_eq!(xml.format(input).unwrap(), "<root>\n  <a>1</a>\n</root>\n");
    }

    #[test]
    fn test_invalid_xml() {
        let xml = Xml::default();
        assert!(xml.format("<root><unclosed></root>").is_err());
        assert!(xml.format("<root>").is_err());
        assert!(xml.format("stray text").is_err());
    }
}
