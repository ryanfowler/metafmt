use std::borrow::Cow;

use super::Format;

const INDENT: &str = "  ";

#[derive(Clone, Copy, Default)]
pub(crate) struct Ini {}

impl Format for Ini {
    fn format(&self, input: &str) -> Result<String, String> {
        let normalized = normalize_line_endings(input);
        if normalized.trim().is_empty() {
            return Ok(String::new());
        }

        let lines: Vec<&str> = normalized.split('\n').collect();
        let mut out_lines: Vec<String> = Vec::with_capacity(lines.len());

        // Tracks whether the previous line was a key-value entry or continuation,
        // and whether the active key started with an empty value (e.g. `install_requires =`).
        let mut in_kv = false;
        let mut empty_value_kv = false;

        for (line_idx, raw) in lines.iter().enumerate() {
            let trimmed = raw.trim();

            if trimmed.is_empty() {
                in_kv = false;
                empty_value_kv = false;
                if !out_lines.is_empty() && !out_lines.last().is_some_and(String::is_empty) {
                    out_lines.push(String::new());
                }
                continue;
            }

            // Comment line (`;` or `#`)
            if trimmed.starts_with(';') || trimmed.starts_with('#') {
                in_kv = false;
                empty_value_kv = false;
                out_lines.push(trimmed.trim_end().to_string());
                continue;
            }

            // Section header (`[section]`)
            if trimmed.starts_with('[') {
                in_kv = false;
                empty_value_kv = false;

                let header = format_section_header(trimmed, line_idx + 1)?;
                // Insert a blank line before a section header if the previous line was
                // a non-blank, non-comment line (e.g. another section or key-value entry).
                if let Some(prev) = out_lines.last() {
                    if !prev.is_empty() && !prev.starts_with(';') && !prev.starts_with('#') {
                        out_lines.push(String::new());
                    }
                }
                out_lines.push(header);
                continue;
            }

            // Check for multiline continuation values (indented lines following a key-value).
            let is_indented = raw.starts_with(' ') || raw.starts_with('\t');
            if is_indented && in_kv {
                let is_continuation = empty_value_kv || find_kv_separator(trimmed).is_none();
                if is_continuation {
                    out_lines.push(format!("{INDENT}{trimmed}"));
                    continue;
                }
            }

            // Key-value pair
            let (formatted_kv, value_is_empty) = format_kv_line(trimmed, line_idx + 1)?;
            out_lines.push(formatted_kv);
            in_kv = true;
            empty_value_kv = value_is_empty;
        }

        // Trim trailing blank lines
        while out_lines.last().is_some_and(String::is_empty) {
            out_lines.pop();
        }

        if out_lines.is_empty() {
            return Ok(String::new());
        }

        let mut out = out_lines.join("\n");
        out.push('\n');
        Ok(out)
    }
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

fn format_section_header(trimmed: &str, line_num: usize) -> Result<String, String> {
    let rest = &trimmed[1..];
    // Find the last `]` before any inline comment (or last `]` overall if no comment).
    let close_pos = find_section_close(rest)
        .ok_or_else(|| format!("line {line_num}: unclosed INI section header"))?;

    let name = rest[..close_pos].trim();
    if name.is_empty() {
        return Err(format!("line {line_num}: empty INI section header"));
    }

    let trailing = rest[close_pos + 1..].trim();
    if trailing.is_empty() {
        Ok(format!("[{name}]"))
    } else if trailing.starts_with(';') || trailing.starts_with('#') {
        Ok(format!("[{name}] {trailing}"))
    } else {
        Err(format!(
            "line {line_num}: unexpected trailing characters after section header"
        ))
    }
}

/// Finds the closing `]` of a section header, accounting for nested `[...]` globs
/// (such as `.editorconfig`'s `[*.[ch]]` or `[Makefile]`).
fn find_section_close(rest: &str) -> Option<usize> {
    let bytes = rest.as_bytes();
    let mut depth = 1usize;
    let mut i = 0;
    let mut escaped = false;
    let mut last_close = None;

    while i < bytes.len() {
        let b = bytes[i];
        if escaped {
            escaped = false;
            i += 1;
            continue;
        }
        if b == b'\\' {
            escaped = true;
            i += 1;
            continue;
        }
        if b == b'[' {
            depth += 1;
        } else if b == b']' {
            depth -= 1;
            if depth == 0 {
                last_close = Some(i);
                break;
            }
        }
        i += 1;
    }

    last_close
}

/// Finds the first unquoted `=` or `:` key-value separator.
fn find_kv_separator(line: &str) -> Option<(usize, char)> {
    for (idx, ch) in line.char_indices() {
        if ch == '=' || ch == ':' {
            return Some((idx, ch));
        }
    }
    None
}

fn format_kv_line(trimmed: &str, line_num: usize) -> Result<(String, bool), String> {
    let (sep_idx, sep_char) = find_kv_separator(trimmed)
        .ok_or_else(|| format!("line {line_num}: invalid INI entry (expected key = value)"))?;

    let key = trimmed[..sep_idx].trim();
    if key.is_empty() {
        return Err(format!("line {line_num}: empty key in INI entry"));
    }

    let val = trimmed[sep_idx + 1..].trim();
    let formatted = match (sep_char, val.is_empty()) {
        ('=', true) => format!("{key} ="),
        ('=', false) => format!("{key} = {val}"),
        (':', true) => format!("{key}:"),
        (':', false) => format!("{key}: {val}"),
        _ => unreachable!(),
    };

    Ok((formatted, val.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_empty_and_whitespace() {
        let ini = Ini::default();
        assert_eq!(ini.format("").unwrap(), "");
        assert_eq!(ini.format("  \n\t\r\n").unwrap(), "");
    }

    #[test]
    fn test_editorconfig_and_idempotency() {
        let ini = Ini::default();
        let input = "\
# EditorConfig is awesome
root=true


[*]
indent_style =   space
indent_size=2
end_of_line = lf
[*.{rs,toml}]
  charset = utf-8
[*.[ch]] ; C headers and sources
indent_size = 4
";
        let expected = "\
# EditorConfig is awesome
root = true

[*]
indent_style = space
indent_size = 2
end_of_line = lf

[*.{rs,toml}]
charset = utf-8

[*.[ch]] ; C headers and sources
indent_size = 4
";
        let formatted = ini.format(input).unwrap();
        assert_eq!(formatted, expected);
        assert_eq!(ini.format(&formatted).unwrap(), formatted);
    }

    #[test]
    fn test_setup_cfg_multiline_values_and_colon_sep() {
        let ini = Ini::default();
        let input = "\
[metadata]
name:   my-pkg
version = 1.0.0
[options]
install_requires =
    requests>=2.0
    click>=8.0
";
        let expected = "\
[metadata]
name: my-pkg
version = 1.0.0

[options]
install_requires =
  requests>=2.0
  click>=8.0
";
        let formatted = ini.format(input).unwrap();
        assert_eq!(formatted, expected);
        assert_eq!(ini.format(&formatted).unwrap(), formatted);
    }

    #[test]
    fn test_comments_attached_to_sections() {
        let ini = Ini::default();
        let input = "\
[a]
k=1

; Section B comment
[b]
k=2
";
        let expected = "\
[a]
k = 1

; Section B comment
[b]
k = 2
";
        let formatted = ini.format(input).unwrap();
        assert_eq!(formatted, expected);
        assert_eq!(ini.format(&formatted).unwrap(), formatted);
    }

    #[test]
    fn test_crlf_normalization() {
        let ini = Ini::default();
        let input = "[sec]\r\na=1\r\n";
        assert_eq!(ini.format(input).unwrap(), "[sec]\na = 1\n");
    }

    #[test]
    fn test_invalid_ini() {
        let ini = Ini::default();
        assert!(ini.format("[unclosed\na=1\n").is_err());
        assert!(ini.format("[]\na=1\n").is_err());
        assert!(ini.format("=value\n").is_err());
        assert!(ini.format("not a key value\n").is_err());
        assert!(ini.format("[sec] trailing\n").is_err());
    }
}
