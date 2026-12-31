use toml_edit::{Array, Decor, DocumentMut, InlineTable, Item, Table, Value};

use super::Format;

const INDENT: &str = "  ";

#[derive(Clone, Copy, Default)]
pub(crate) struct Toml {}

impl Format for Toml {
    fn format(&self, input: &str) -> Result<String, String> {
        let normalized = normalize_line_endings(input);
        if normalized.trim().is_empty() {
            return Ok(String::new());
        }

        let mut doc = normalized
            .parse::<DocumentMut>()
            .map_err(|err| err.to_string())?;

        format_document(&mut doc);

        let mut out = doc.to_string();
        let trimmed_start = out.trim_start_matches('\n');
        if trimmed_start.len() != out.len() {
            out = trimmed_start.to_string();
        }
        while out.ends_with("\n\n") {
            out.pop();
        }
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        Ok(out)
    }
}

fn normalize_line_endings(input: &str) -> String {
    if !input.contains('\r') {
        return input.to_string();
    }
    input.replace("\r\n", "\n").replace('\r', "\n")
}

fn format_document(doc: &mut DocumentMut) {
    let doc_prefix = normalize_block_prefix(doc.decor().prefix().and_then(|s| s.as_str()));
    doc.decor_mut().set_prefix(doc_prefix);
    doc.decor_mut().set_suffix("");

    format_table(doc.as_table_mut(), true, false);

    let trailing = normalize_doc_trailing(doc.trailing().as_str().unwrap_or(""));
    doc.set_trailing(trailing);
}

fn format_table(table: &mut Table, is_root: bool, is_dotted: bool) {
    if !is_root && !is_dotted {
        let is_visible = !(table.is_implicit() && table.get_values().is_empty());
        if is_visible {
            let raw_prefix = table.decor().prefix().and_then(|s| s.as_str());
            let mut prefix = normalize_block_prefix(raw_prefix);
            if !prefix.starts_with('\n') {
                prefix.insert(0, '\n');
            }
            table.decor_mut().set_prefix(prefix);

            let suffix = normalize_inline_suffix(table.decor().suffix().and_then(|s| s.as_str()));
            table.decor_mut().set_suffix(suffix);
        }
    }

    for (mut key, item) in table.iter_mut() {
        key.dotted_decor_mut().set_prefix("");
        key.dotted_decor_mut().set_suffix("");

        match item {
            Item::Value(Value::InlineTable(it)) if it.is_dotted() => {
                format_dotted_table_inline(it);
            }
            Item::Value(val) => {
                let prefix =
                    normalize_block_prefix(key.leaf_decor().prefix().and_then(|s| s.as_str()));
                key.leaf_decor_mut().set_prefix(prefix);
                key.leaf_decor_mut().set_suffix(" ");

                val.decor_mut().set_prefix(" ");
                let suffix = normalize_inline_suffix(val.decor().suffix().and_then(|s| s.as_str()));
                val.decor_mut().set_suffix(suffix);

                format_value_inner(val, 0);
            }
            Item::Table(subtable) => {
                let sub_dotted = subtable.is_dotted();
                if !sub_dotted {
                    if let Some(comment) = take_table_header_key_comment(key.leaf_decor_mut()) {
                        let existing = subtable
                            .decor()
                            .prefix()
                            .and_then(|s| s.as_str())
                            .unwrap_or("");
                        let combined = format!("{comment}{existing}");
                        subtable.decor_mut().set_prefix(combined);
                    }
                }
                format_table(subtable, false, sub_dotted);
            }
            Item::ArrayOfTables(aot) => {
                if let Some(comment) = take_table_header_key_comment(key.leaf_decor_mut()) {
                    if let Some(first) = aot.iter_mut().next() {
                        let existing = first
                            .decor()
                            .prefix()
                            .and_then(|s| s.as_str())
                            .unwrap_or("");
                        let combined = format!("{comment}{existing}");
                        first.decor_mut().set_prefix(combined);
                    }
                }
                for subtable in aot.iter_mut() {
                    format_table(subtable, false, false);
                }
            }
            Item::None => {}
        }
    }
}

fn format_dotted_table_inline(it: &mut InlineTable) {
    for (mut key, val) in it.iter_mut() {
        key.dotted_decor_mut().set_prefix("");
        key.dotted_decor_mut().set_suffix("");

        if let Value::InlineTable(nested) = val {
            if nested.is_dotted() {
                format_dotted_table_inline(nested);
                continue;
            }
        }

        let prefix = normalize_block_prefix(key.leaf_decor().prefix().and_then(|s| s.as_str()));
        key.leaf_decor_mut().set_prefix(prefix);
        key.leaf_decor_mut().set_suffix(" ");

        val.decor_mut().set_prefix(" ");
        let suffix = normalize_inline_suffix(val.decor().suffix().and_then(|s| s.as_str()));
        val.decor_mut().set_suffix(suffix);

        format_value_inner(val, 0);
    }
}

fn take_table_header_key_comment(decor: &mut Decor) -> Option<String> {
    let raw_prefix = decor.prefix().and_then(|s| s.as_str());
    let comment = raw_prefix.and_then(|s| {
        if s.contains('#') {
            Some(normalize_block_prefix(Some(s)))
        } else {
            None
        }
    });
    decor.set_prefix("");
    decor.set_suffix("");
    comment
}

fn format_value_inner(val: &mut Value, indent_level: usize) {
    match val {
        Value::Array(arr) => format_array(arr, indent_level),
        Value::InlineTable(it) => format_inline_table(it, indent_level),
        _ => {}
    }
}

fn format_array(arr: &mut Array, indent_level: usize) {
    let trailing_has_comment = arr.trailing().as_str().is_some_and(|s| s.contains('#'));
    let trailing_has_newline = arr.trailing().as_str().is_some_and(|s| s.contains('\n'));

    if arr.is_empty() {
        if trailing_has_comment {
            let elem_indent = INDENT.repeat(indent_level + 1);
            let close_indent = INDENT.repeat(indent_level);
            let trailing_str = arr.trailing().as_str().unwrap_or("");
            let formatted = normalize_multiline_trailing(trailing_str, &elem_indent, &close_indent);
            arr.set_trailing(formatted);
        } else {
            arr.set_trailing("");
        }
        arr.set_trailing_comma(false);
        return;
    }

    let is_multiline = trailing_has_newline
        || trailing_has_comment
        || arr.iter().any(|elem| {
            has_newline_or_comment(elem.decor().prefix().and_then(|s| s.as_str()))
                || has_newline_or_comment(elem.decor().suffix().and_then(|s| s.as_str()))
        });

    if !is_multiline {
        for (i, elem) in arr.iter_mut().enumerate() {
            elem.decor_mut().set_prefix(if i == 0 { "" } else { " " });
            elem.decor_mut().set_suffix("");
            format_value_inner(elem, indent_level);
        }
        arr.set_trailing_comma(false);
        arr.set_trailing("");
        return;
    }

    let elem_indent = INDENT.repeat(indent_level + 1);
    let close_indent = INDENT.repeat(indent_level);

    for elem in arr.iter_mut() {
        let raw_prefix = elem.decor().prefix().and_then(|s| s.as_str()).unwrap_or("");
        let prefix = normalize_multiline_elem_prefix(raw_prefix, &elem_indent);
        elem.decor_mut().set_prefix(prefix);

        let raw_suffix = elem.decor().suffix().and_then(|s| s.as_str()).unwrap_or("");
        let suffix = normalize_multiline_elem_suffix(raw_suffix, &elem_indent);
        elem.decor_mut().set_suffix(suffix);

        format_value_inner(elem, indent_level + 1);
    }

    arr.set_trailing_comma(true);
    let trailing = normalize_multiline_trailing(
        arr.trailing().as_str().unwrap_or(""),
        &elem_indent,
        &close_indent,
    );
    arr.set_trailing(trailing);
}

fn format_inline_table(it: &mut InlineTable, indent_level: usize) {
    let trailing_has_comment = it.trailing().as_str().is_some_and(|s| s.contains('#'));
    let trailing_has_newline = it.trailing().as_str().is_some_and(|s| s.contains('\n'));

    if it.is_empty() {
        if trailing_has_comment {
            let elem_indent = INDENT.repeat(indent_level + 1);
            let close_indent = INDENT.repeat(indent_level);
            let trailing_str = it.trailing().as_str().unwrap_or("");
            let formatted = normalize_multiline_trailing(trailing_str, &elem_indent, &close_indent);
            it.set_trailing(formatted);
        } else {
            it.set_trailing("");
        }
        it.set_trailing_comma(false);
        return;
    }

    let is_multiline =
        trailing_has_newline || trailing_has_comment || inline_table_is_multiline(it);

    if !is_multiline {
        format_inline_table_single_line(it, indent_level, true);
        it.set_trailing_comma(false);
        it.set_trailing("");
        return;
    }

    let elem_indent = INDENT.repeat(indent_level + 1);
    let close_indent = INDENT.repeat(indent_level);
    format_inline_table_multiline(it, indent_level + 1, &elem_indent);
    it.set_trailing_comma(true);
    let trailing = normalize_multiline_trailing(
        it.trailing().as_str().unwrap_or(""),
        &elem_indent,
        &close_indent,
    );
    it.set_trailing(trailing);
}

fn inline_table_is_multiline(it: &InlineTable) -> bool {
    for (key_path, val) in it.get_values() {
        if let Some(leaf_key) = key_path.last() {
            if has_newline_or_comment(leaf_key.leaf_decor().prefix().and_then(|s| s.as_str()))
                || has_newline_or_comment(leaf_key.leaf_decor().suffix().and_then(|s| s.as_str()))
            {
                return true;
            }
        }
        if has_newline_or_comment(val.decor().prefix().and_then(|s| s.as_str()))
            || has_newline_or_comment(val.decor().suffix().and_then(|s| s.as_str()))
        {
            return true;
        }
    }
    false
}

fn format_inline_table_single_line(
    it: &mut InlineTable,
    indent_level: usize,
    parent_is_last: bool,
) {
    let len = it.len();
    for (i, (mut key, val)) in it.iter_mut().enumerate() {
        let is_last = parent_is_last && i + 1 == len;
        key.dotted_decor_mut().set_prefix("");
        key.dotted_decor_mut().set_suffix("");

        if let Value::InlineTable(nested) = val {
            if nested.is_dotted() {
                format_inline_table_single_line(nested, indent_level, is_last);
                continue;
            }
        }

        key.leaf_decor_mut().set_prefix(" ");
        key.leaf_decor_mut().set_suffix(" ");
        val.decor_mut().set_prefix(" ");
        val.decor_mut().set_suffix(if is_last { " " } else { "" });
        format_value_inner(val, indent_level);
    }
}

fn format_inline_table_multiline(it: &mut InlineTable, indent_level: usize, elem_indent: &str) {
    for (mut key, val) in it.iter_mut() {
        key.dotted_decor_mut().set_prefix("");
        key.dotted_decor_mut().set_suffix("");

        if let Value::InlineTable(nested) = val {
            if nested.is_dotted() {
                format_inline_table_multiline(nested, indent_level, elem_indent);
                continue;
            }
        }

        let raw_prefix = key
            .leaf_decor()
            .prefix()
            .and_then(|s| s.as_str())
            .unwrap_or("");
        let prefix = normalize_multiline_elem_prefix(raw_prefix, elem_indent);
        key.leaf_decor_mut().set_prefix(prefix);
        key.leaf_decor_mut().set_suffix(" ");

        val.decor_mut().set_prefix(" ");
        let raw_suffix = val.decor().suffix().and_then(|s| s.as_str()).unwrap_or("");
        let suffix = normalize_multiline_elem_suffix(raw_suffix, elem_indent);
        val.decor_mut().set_suffix(suffix);

        format_value_inner(val, indent_level);
    }
}

fn has_newline_or_comment(s: Option<&str>) -> bool {
    s.is_some_and(|s| s.contains('\n') || s.contains('#'))
}

/// Normalize a block prefix before a table header or top-level key.
/// Preserves comments (trimmed to column 0) and collapses consecutive blank lines to at most one.
fn normalize_block_prefix(raw: Option<&str>) -> String {
    let Some(raw) = raw else {
        return String::new();
    };
    if raw.is_empty() {
        return String::new();
    }

    let mut out = String::new();
    let mut prev_blank = false;
    let lines: Vec<&str> = raw.split('\n').collect();
    // The last segment after the final '\n' is the horizontal indentation on the item's own line.
    let line_count = lines.len();
    for (idx, line) in lines.iter().enumerate() {
        let is_last = idx + 1 == line_count;
        if is_last {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if !prev_blank {
                out.push('\n');
                prev_blank = true;
            }
        } else {
            out.push_str(trimmed);
            out.push('\n');
            prev_blank = false;
        }
    }
    out
}

/// Normalize an inline suffix after a value or table header (before `\n`).
fn normalize_inline_suffix(raw: Option<&str>) -> String {
    let Some(raw) = raw else {
        return String::new();
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        String::new()
    } else {
        format!(" {trimmed}")
    }
}

/// Normalize `doc.trailing()` (comments/whitespace at the end of a document).
fn normalize_doc_trailing(raw: &str) -> String {
    if !raw.contains('#') {
        return String::new();
    }
    let mut out = String::new();
    let mut prev_blank = false;
    for line in raw.split('\n') {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if !prev_blank {
                out.push('\n');
                prev_blank = true;
            }
        } else {
            out.push_str(trimmed);
            out.push('\n');
            prev_blank = false;
        }
    }
    while out.ends_with("\n\n") {
        out.pop();
    }
    out
}

/// Normalize the prefix of an element inside a multiline array or multiline inline table.
fn normalize_multiline_elem_prefix(raw: &str, elem_indent: &str) -> String {
    let mut out = String::new();
    let mut lines = raw.split('\n').peekable();

    if let Some(first) = lines.next() {
        let trimmed = first.trim();
        if trimmed.starts_with('#') {
            out.push(' ');
            out.push_str(trimmed);
            out.push('\n');
        } else if !trimmed.is_empty() {
            out.push('\n');
            out.push_str(elem_indent);
            out.push_str(trimmed);
            out.push('\n');
        } else {
            out.push('\n');
        }
    }

    let remaining: Vec<&str> = lines.collect();
    let mut prev_blank = false;
    for (idx, line) in remaining.iter().enumerate() {
        let is_last = idx + 1 == remaining.len();
        if is_last {
            // Trailing horizontal whitespace before the element itself; replaced by elem_indent.
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                out.push_str(elem_indent);
                out.push_str(trimmed);
                out.push('\n');
            }
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if !prev_blank {
                out.push('\n');
                prev_blank = true;
            }
        } else {
            out.push_str(elem_indent);
            out.push_str(trimmed);
            out.push('\n');
            prev_blank = false;
        }
    }

    out.push_str(elem_indent);
    out
}

/// Normalize the suffix of an element inside a multiline array or inline table (before `,`).
fn normalize_multiline_elem_suffix(raw: &str, elem_indent: &str) -> String {
    if !raw.contains('#') {
        return String::new();
    }
    let mut out = String::new();
    for (idx, line) in raw.split('\n').enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if idx == 0 {
            out.push(' ');
            out.push_str(trimmed);
            out.push('\n');
        } else {
            out.push_str(elem_indent);
            out.push_str(trimmed);
            out.push('\n');
        }
    }
    if !out.is_empty() {
        out.push_str(elem_indent);
    }
    out
}

/// Normalize the `trailing` string of a multiline array or inline table (before `]` / `}`).
fn normalize_multiline_trailing(raw: &str, elem_indent: &str, close_indent: &str) -> String {
    let mut out = String::new();
    let mut lines = raw.split('\n');

    if let Some(first) = lines.next() {
        let trimmed = first.trim();
        if trimmed.starts_with('#') {
            out.push(' ');
            out.push_str(trimmed);
            out.push('\n');
        } else {
            out.push('\n');
        }
    }

    let remaining: Vec<&str> = lines.collect();
    let mut prev_blank = false;
    for (idx, line) in remaining.iter().enumerate() {
        let is_last = idx + 1 == remaining.len();
        let trimmed = line.trim();
        if is_last {
            if !trimmed.is_empty() {
                out.push_str(elem_indent);
                out.push_str(trimmed);
                out.push('\n');
            }
            break;
        }
        if trimmed.is_empty() {
            if !prev_blank && out.len() > 1 {
                out.push('\n');
                prev_blank = true;
            }
        } else {
            out.push_str(elem_indent);
            out.push_str(trimmed);
            out.push('\n');
            prev_blank = false;
        }
    }

    out.push_str(close_indent);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_idempotent(input: &str) -> String {
        let toml = Toml::default();
        let first = toml.format(input).expect("first format failed");
        let second = toml.format(&first).expect("second format failed");
        assert_eq!(first, second, "formatting was not idempotent");
        first
    }

    #[test]
    fn test_empty_and_whitespace() {
        let toml = Toml::default();
        assert_eq!(toml.format("").unwrap(), "");
        assert_eq!(toml.format("   \n\t\r\n  ").unwrap(), "");
    }

    #[test]
    fn test_crlf_normalization() {
        let out = assert_idempotent("a = 1\r\nb = 2\r\n");
        assert_eq!(out, "a = 1\nb = 2\n");
        let out_cr = assert_idempotent("a = 1\rb = 2\r");
        assert_eq!(out_cr, "a = 1\nb = 2\n");
    }

    #[test]
    fn test_key_value_spacing_and_indentation() {
        let input = "  a=1\n   b   =   \"hello\"  \n\n\n  c . d  =  true";
        let out = assert_idempotent(input);
        assert_eq!(out, "a = 1\nb = \"hello\"\n\nc.d = true\n");
    }

    #[test]
    fn test_tables_and_arrays_of_tables() {
        let input = "\
  [ package ]
  name=\"metafmt\"
  version =   \"0.1.0\"
  [ profile . release ]
  lto=true
  [[ bin ]]
  name = \"metafmt\"
";
        let out = assert_idempotent(input);
        assert_eq!(
            out,
            "\
[package]
name = \"metafmt\"
version = \"0.1.0\"

[profile.release]
lto = true

[[bin]]
name = \"metafmt\"
"
        );
    }

    #[test]
    fn test_comments_preserved() {
        let input = "\
# File header
  # Indented comment
a=1   # inline a

# Section comment
[section]   # inline section
  # Key comment
  b = 2  # inline b

# Trailing comment
";
        let out = assert_idempotent(input);
        assert_eq!(
            out,
            "\
# File header
# Indented comment
a = 1 # inline a

# Section comment
[section] # inline section
# Key comment
b = 2 # inline b

# Trailing comment
"
        );
    }

    #[test]
    fn test_comment_only_document() {
        let out = assert_idempotent("  # just a comment  \n\n");
        assert_eq!(out, "# just a comment\n");
    }

    #[test]
    fn test_inline_tables_and_arrays() {
        let input = "\
empty_arr = [   ]
arr = [ 1 ,  2 , 3 , ]
empty_tbl = {   }
dep = {version=\"1.0\",features=[\"a\",\"b\"]}
";
        let out = assert_idempotent(input);
        assert_eq!(
            out,
            "\
empty_arr = []
arr = [1, 2, 3]
empty_tbl = {}
dep = { version = \"1.0\", features = [\"a\", \"b\"] }
"
        );
    }

    #[test]
    fn test_multiline_array_with_comments() {
        let input = "\
items = [
    \"a\",   # first
    # before second
    \"b\",   # second
    # trailing
]
";
        let out = assert_idempotent(input);
        assert_eq!(
            out,
            "\
items = [
  \"a\", # first
  # before second
  \"b\", # second
  # trailing
]
"
        );
    }

    #[test]
    fn test_nested_multiline_arrays() {
        let input = "\
matrix = [
    [ 1 , 2 ],
    [
        3,
        4
    ]
]
";
        let out = assert_idempotent(input);
        assert_eq!(
            out,
            "\
matrix = [
  [1, 2],
  [
    3,
    4,
  ],
]
"
        );
    }

    #[test]
    fn test_inline_table_dotted_keys_and_multiline() {
        let input = "t = { a . b = 1 , c = 2 }\n";
        let out = assert_idempotent(input);
        assert_eq!(out, "t = { a.b = 1, c = 2 }\n");

        let multiline = "\
t = {
    a = 1,   # first
    b = 2
}
";
        let out_multi = assert_idempotent(multiline);
        assert_eq!(
            out_multi,
            "\
t = {
  a = 1, # first
  b = 2,
}
"
        );
    }

    #[test]
    fn test_empty_multiline_array_with_comment() {
        let input = "\
arr = [
    # todo
]
";
        let out = assert_idempotent(input);
        assert_eq!(
            out,
            "\
arr = [
  # todo
]
"
        );
    }

    #[test]
    fn test_multiline_strings_preserved() {
        let input = "msg = \"\"\"\n  indented\n\n  lines\n\"\"\"\n";
        let out = assert_idempotent(input);
        assert_eq!(out, input);
    }

    #[test]
    fn test_root_keys_before_table_and_leading_trailing_newlines() {
        let input = "\n\nroot = 1\n[section]\nkey = 2\n\n\n";
        let out = assert_idempotent(input);
        assert_eq!(out, "root = 1\n\n[section]\nkey = 2\n");
    }

    #[test]
    fn test_quoted_and_implicit_table_keys() {
        let input = "\"foo.bar\"=1\n'lit'=2\n[a . \"b.c\" . d]\nx=3\n";
        let out = assert_idempotent(input);
        assert_eq!(out, "\"foo.bar\" = 1\n'lit' = 2\n\n[a.\"b.c\".d]\nx = 3\n");
    }

    #[test]
    fn test_invalid_toml() {
        let toml = Toml::default();
        assert!(toml.format("a = [1, 2").is_err());
    }

    #[test]
    fn test_repo_cargo_toml() {
        let cargo_toml = include_str!("../../Cargo.toml");
        let out = assert_idempotent(cargo_toml);
        assert!(out.parse::<DocumentMut>().is_ok());
        assert_eq!(out, cargo_toml);
    }
}
