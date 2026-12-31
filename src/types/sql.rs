use sqlformat::{format, FormatOptions, QueryParams};

use super::Format;

#[derive(Clone, Copy, Default)]
pub(crate) struct Sql {}

impl Format for Sql {
    fn format(&self, input: &str) -> Result<String, String> {
        let opts = FormatOptions {
            uppercase: Some(true),
            ..FormatOptions::default()
        };
        let mut out = format(input, &QueryParams::None, &opts);
        if out.trim().is_empty() {
            return Ok(String::new());
        }
        out.push('\n');
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_empty_and_whitespace() {
        let sql = Sql::default();
        assert_eq!(sql.format("").unwrap(), "");
        assert_eq!(sql.format("   \n\t\r\n  ").unwrap(), "");
    }

    #[test]
    fn test_select_formatting_and_idempotency() {
        let sql = Sql::default();
        let input = "select id, name from users where active = true order by id;";
        let formatted = sql.format(input).unwrap();
        assert!(formatted.contains("SELECT"));
        assert!(formatted.contains("FROM"));
        assert!(formatted.contains("WHERE"));
        assert!(formatted.ends_with('\n'));
        assert!(!formatted.ends_with("\n\n"));
        assert_eq!(sql.format(&formatted).unwrap(), formatted);
    }

    #[test]
    fn test_multiple_statements() {
        let sql = Sql::default();
        let input = "select 1; select 2;";
        let formatted = sql.format(input).unwrap();
        assert_eq!(sql.format(&formatted).unwrap(), formatted);
    }
}
