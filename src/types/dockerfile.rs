use std::borrow::Cow;

use super::Format;

const INDENT: &str = "  ";

const INSTRUCTIONS: &[&str] = &[
    "ADD",
    "ARG",
    "CMD",
    "COPY",
    "ENTRYPOINT",
    "ENV",
    "EXPOSE",
    "FROM",
    "HEALTHCHECK",
    "LABEL",
    "MAINTAINER",
    "ONBUILD",
    "RUN",
    "SHELL",
    "STOPSIGNAL",
    "USER",
    "VOLUME",
    "WORKDIR",
];

#[derive(Clone, Copy, Default)]
pub(crate) struct Dockerfile {}

impl Format for Dockerfile {
    fn format(&self, input: &str) -> Result<String, String> {
        let normalized = normalize_line_endings(input);
        if normalized.trim().is_empty() {
            return Ok(String::new());
        }

        let lines: Vec<&str> = normalized.split('\n').collect();
        let mut out_lines: Vec<String> = Vec::with_capacity(lines.len());

        let mut escape_char = '\\';
        let mut in_directives = true;
        let mut in_continuation = false;
        let mut pending_heredocs: Vec<Heredoc> = Vec::new();
        let mut idx = 0;

        while idx < lines.len() {
            // If we are inside one or more heredoc bodies, emit them verbatim.
            if let Some(heredoc) = pending_heredocs.first().cloned() {
                let raw = lines[idx];
                let trimmed_end = raw.trim_end_matches([' ', '\t']);
                let is_end = if heredoc.strip_tabs {
                    raw.trim_start_matches('\t') == heredoc.delimiter
                } else {
                    raw == heredoc.delimiter
                };
                // Preserve heredoc body lines verbatim (only normalizing CRLF already done).
                out_lines.push(if is_end {
                    trimmed_end.to_string()
                } else {
                    raw.to_string()
                });
                if is_end {
                    pending_heredocs.remove(0);
                }
                idx += 1;
                continue;
            }

            let raw = lines[idx];
            let trimmed = raw.trim();

            // Blank line
            if trimmed.is_empty() {
                in_directives = false;
                if !in_continuation {
                    // Collapse consecutive blank lines and skip leading blank lines.
                    if !out_lines.is_empty() && !out_lines.last().is_some_and(String::is_empty) {
                        out_lines.push(String::new());
                    }
                }
                idx += 1;
                continue;
            }

            // Parser directives at the top of the file (# syntax=..., # escape=..., # check=...)
            if in_directives && !in_continuation {
                if let Some((directive, value)) = parse_directive(trimmed) {
                    if directive == "escape" && value.len() == 1 {
                        let ch = value.chars().next().unwrap();
                        if ch == '\\' || ch == '`' {
                            escape_char = ch;
                        }
                    }
                    out_lines.push(format!("# {directive}={value}"));
                    idx += 1;
                    continue;
                }
            }

            // Comment line
            if trimmed.starts_with('#') {
                in_directives = false;
                if in_continuation {
                    out_lines.push(format!("{INDENT}{}", trimmed.trim_end()));
                } else {
                    out_lines.push(trimmed.trim_end().to_string());
                }
                idx += 1;
                continue;
            }

            in_directives = false;

            if in_continuation {
                let (content, continues) = split_continuation(trimmed, escape_char);
                let mut line = String::with_capacity(INDENT.len() + content.len() + 2);
                line.push_str(INDENT);
                line.push_str(content);
                if continues {
                    if !content.is_empty() {
                        line.push(' ');
                    }
                    line.push(escape_char);
                }
                collect_heredocs(content, &mut pending_heredocs);
                out_lines.push(line);
                in_continuation = continues;
                idx += 1;
                continue;
            }

            // Top-level instruction line
            let (content, continues) = split_continuation(trimmed, escape_char);
            let formatted = format_instruction_line(content)?;
            collect_heredocs(&formatted, &mut pending_heredocs);

            let mut line = formatted;
            if continues {
                line.push(' ');
                line.push(escape_char);
            }
            out_lines.push(line);
            in_continuation = continues;
            idx += 1;
        }

        if let Some(heredoc) = pending_heredocs.first() {
            return Err(format!("unterminated heredoc '{}'", heredoc.delimiter));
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

#[derive(Clone, Debug)]
struct Heredoc {
    delimiter: String,
    strip_tabs: bool,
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

fn parse_directive(trimmed: &str) -> Option<(String, &str)> {
    let rest = trimmed.strip_prefix('#')?.trim();
    let (key, val) = rest.split_once('=')?;
    let key_lower = key.trim().to_ascii_lowercase();
    if matches!(key_lower.as_str(), "syntax" | "escape" | "check") {
        let val = val.trim();
        if !val.is_empty() {
            return Some((key_lower, val));
        }
    }
    None
}

fn split_continuation(line: &str, escape_char: char) -> (&str, bool) {
    let trimmed_end = line.trim_end_matches([' ', '\t']);
    if let Some(before) = trimmed_end.strip_suffix(escape_char) {
        // Count consecutive escape chars at the end; odd count means continuation.
        let mut count = 1usize;
        for ch in before.chars().rev() {
            if ch == escape_char {
                count += 1;
            } else {
                break;
            }
        }
        if count % 2 == 1 {
            return (before.trim_end_matches([' ', '\t']), true);
        }
    }
    (trimmed_end, false)
}

fn format_instruction_line(line: &str) -> Result<String, String> {
    let (keyword_raw, rest) = split_first_token(line);
    let keyword_upper = keyword_raw.to_ascii_uppercase();

    if !INSTRUCTIONS.contains(&keyword_upper.as_str()) {
        return Err(format!("unknown Dockerfile instruction '{keyword_raw}'"));
    }

    let args = rest.trim();
    if args.is_empty() {
        return Err(format!(
            "Dockerfile instruction '{keyword_upper}' requires arguments"
        ));
    }

    match keyword_upper.as_str() {
        "FROM" => Ok(format!("FROM {}", format_from_args(args))),
        "ONBUILD" => {
            let inner = format_instruction_line(args)?;
            Ok(format!("ONBUILD {inner}"))
        }
        "HEALTHCHECK" => Ok(format!("HEALTHCHECK {}", format_healthcheck_args(args))),
        "CMD" | "ENTRYPOINT" | "RUN" | "SHELL" | "VOLUME" => {
            if let Some(formatted_json) = try_format_exec_form(args) {
                Ok(format!("{keyword_upper} {formatted_json}"))
            } else {
                Ok(format!("{keyword_upper} {args}"))
            }
        }
        _ => Ok(format!("{keyword_upper} {args}")),
    }
}

fn split_first_token(s: &str) -> (&str, &str) {
    let trimmed = s.trim_start();
    match trimmed.find(|c: char| c.is_ascii_whitespace()) {
        Some(pos) => (&trimmed[..pos], &trimmed[pos..]),
        None => (trimmed, ""),
    }
}

fn format_from_args(args: &str) -> String {
    let tokens: Vec<&str> = args.split_whitespace().collect();
    let mut out: Vec<&str> = Vec::with_capacity(tokens.len());
    let mut i = 0;
    while i < tokens.len() {
        if i + 1 < tokens.len()
            && tokens[i].eq_ignore_ascii_case("as")
            && !tokens[i].starts_with("--")
        {
            out.push("AS");
        } else {
            out.push(tokens[i]);
        }
        i += 1;
    }
    out.join(" ")
}

fn format_healthcheck_args(args: &str) -> String {
    let trimmed = args.trim();
    if trimmed.eq_ignore_ascii_case("none") {
        return "NONE".to_string();
    }

    // Collect leading --options, then normalize CMD keyword if present.
    let mut rest = trimmed;
    let mut parts = Vec::new();
    while rest.starts_with("--") {
        let (tok, after) = split_first_token(rest);
        parts.push(tok.to_string());
        rest = after.trim_start();
    }
    let (sub, after) = split_first_token(rest);
    if sub.eq_ignore_ascii_case("cmd") {
        parts.push("CMD".to_string());
        let cmd_args = after.trim();
        if !cmd_args.is_empty() {
            if let Some(exec_form) = try_format_exec_form(cmd_args) {
                parts.push(exec_form);
            } else {
                parts.push(cmd_args.to_string());
            }
        }
    } else if !rest.is_empty() {
        parts.push(rest.to_string());
    }
    parts.join(" ")
}

/// Formats a single-line JSON string array like `["a","b"]` into `["a", "b"]`.
/// Returns `None` if `s` is not a valid single-line JSON array of strings.
fn try_format_exec_form(s: &str) -> Option<String> {
    let trimmed = s.trim();
    if !trimmed.starts_with('[') || !trimmed.ends_with(']') {
        return None;
    }

    let inner = &trimmed[1..trimmed.len() - 1];
    let bytes = inner.as_bytes();
    let mut items = Vec::new();
    let mut i = 0;

    loop {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i == bytes.len() {
            break;
        }
        if bytes[i] != b'"' {
            return None;
        }
        let start = i;
        i += 1;
        let mut escaped = false;
        let mut closed = false;
        while i < bytes.len() {
            let b = bytes[i];
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                i += 1;
                closed = true;
                break;
            }
            i += 1;
        }
        if !closed {
            return None;
        }
        items.push(&inner[start..i]);

        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i == bytes.len() {
            break;
        }
        if bytes[i] != b',' {
            return None;
        }
        i += 1;
        // Reject trailing comma
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i == bytes.len() {
            return None;
        }
    }

    Some(format!("[{}]", items.join(", ")))
}

/// Scans an instruction line for BuildKit heredoc introductions (`<<EOF`, `<<-EOF`, `<<'EOF'`, `<<"EOF"`).
fn collect_heredocs(line: &str, pending: &mut Vec<Heredoc>) {
    let bytes = line.as_bytes();
    let mut i = 0;
    let mut in_single = false;
    let mut in_double = false;

    while i < bytes.len() {
        let b = bytes[i];
        if in_single {
            if b == b'\'' {
                in_single = false;
            }
            i += 1;
            continue;
        }
        if in_double {
            if b == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_double = false;
            }
            i += 1;
            continue;
        }

        if b == b'\'' {
            in_single = true;
            i += 1;
            continue;
        }
        if b == b'"' {
            in_double = true;
            i += 1;
            continue;
        }

        if b == b'<' && i + 1 < bytes.len() && bytes[i + 1] == b'<' {
            // Avoid matching `<<<` (bash here-string)
            if i + 2 < bytes.len() && bytes[i + 2] == b'<' {
                i += 3;
                continue;
            }
            i += 2;
            let strip_tabs = if i < bytes.len() && bytes[i] == b'-' {
                i += 1;
                true
            } else {
                false
            };

            let quote = if i < bytes.len() && (bytes[i] == b'\'' || bytes[i] == b'"') {
                let q = bytes[i];
                i += 1;
                Some(q)
            } else {
                None
            };

            let start = i;
            if let Some(q) = quote {
                while i < bytes.len() && bytes[i] != q {
                    i += 1;
                }
                if i < bytes.len() && i > start {
                    let delim = &line[start..i];
                    pending.push(Heredoc {
                        delimiter: delim.to_string(),
                        strip_tabs,
                    });
                    i += 1;
                }
            } else {
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'-')
                {
                    i += 1;
                }
                if i > start {
                    let delim = &line[start..i];
                    pending.push(Heredoc {
                        delimiter: delim.to_string(),
                        strip_tabs,
                    });
                }
            }
            continue;
        }

        i += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_empty_and_whitespace() {
        let df = Dockerfile::default();
        assert_eq!(df.format("").unwrap(), "");
        assert_eq!(df.format("   \n\t\r\n").unwrap(), "");
    }

    #[test]
    fn test_basic_dockerfile_and_idempotency() {
        let df = Dockerfile::default();
        let input = "\
# syntax = docker/dockerfile:1

from   rust:1.92-alpine  as  builder
workdir   /app


copy   . .
run  cargo build --release   \\
    && strip target/release/app

from scratch
copy --from=builder /app/target/release/app /app
entrypoint [\"/app\",\"--serve\"]
";
        let expected = "\
# syntax=docker/dockerfile:1

FROM rust:1.92-alpine AS builder
WORKDIR /app

COPY . .
RUN cargo build --release \\
  && strip target/release/app

FROM scratch
COPY --from=builder /app/target/release/app /app
ENTRYPOINT [\"/app\", \"--serve\"]
";
        let formatted = df.format(input).unwrap();
        assert_eq!(formatted, expected);
        assert_eq!(df.format(&formatted).unwrap(), formatted);
    }

    #[test]
    fn test_heredoc_preserved_verbatim() {
        let df = Dockerfile::default();
        let input = "\
from alpine:3.20
run <<EOF
  set -e
  echo \"hello   world\"
EOF
copy <<-SCRIPT /usr/local/bin/run.sh
\t#!/bin/sh
\techo ok
\tSCRIPT
";
        let expected = "\
FROM alpine:3.20
RUN <<EOF
  set -e
  echo \"hello   world\"
EOF
COPY <<-SCRIPT /usr/local/bin/run.sh
\t#!/bin/sh
\techo ok
\tSCRIPT
";
        let formatted = df.format(input).unwrap();
        assert_eq!(formatted, expected);
        assert_eq!(df.format(&formatted).unwrap(), formatted);
    }

    #[test]
    fn test_escape_directive_backtick() {
        let df = Dockerfile::default();
        let input = "\
# escape=`
from mcr.microsoft.com/windows/nanoserver:ltsc2022
run echo hello   `
    && echo world
";
        let expected = "\
# escape=`
FROM mcr.microsoft.com/windows/nanoserver:ltsc2022
RUN echo hello `
  && echo world
";
        let formatted = df.format(input).unwrap();
        assert_eq!(formatted, expected);
        assert_eq!(df.format(&formatted).unwrap(), formatted);
    }

    #[test]
    fn test_onbuild_and_healthcheck() {
        let df = Dockerfile::default();
        let input = "\
from alpine
onbuild   copy  . /app
healthcheck --interval=30s --timeout=3s cmd [\"curl\",\"-f\",\"http://localhost/\"]
healthcheck  none
";
        let expected = "\
FROM alpine
ONBUILD COPY . /app
HEALTHCHECK --interval=30s --timeout=3s CMD [\"curl\", \"-f\", \"http://localhost/\"]
HEALTHCHECK NONE
";
        let formatted = df.format(input).unwrap();
        assert_eq!(formatted, expected);
        assert_eq!(df.format(&formatted).unwrap(), formatted);
    }

    #[test]
    fn test_invalid_dockerfile() {
        let df = Dockerfile::default();
        assert!(df.format("INVALID foo\n").is_err());
        assert!(df.format("FROM\n").is_err());
        assert!(df.format("RUN <<EOF\necho hi\n").is_err());
    }
}
