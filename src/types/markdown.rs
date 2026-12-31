use super::{FileType, Format};

use cmarkfmt::Formatter;

#[derive(Copy, Clone, Default)]
pub(crate) struct Markdown {}

impl Format for Markdown {
    fn format(&self, input: &str) -> Result<String, String> {
        Formatter::default()
            .code_formatter(|lang, code| {
                FileType::from_str_case_insensitive(lang).and_then(|ft| ft.format(code).ok())
            })
            .format(input)
            .map_err(|err| err.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_basic_markdown_and_idempotency() {
        let md = Markdown::default();
        let input = "#  Heading\n\n*  item 1\n*  item 2\n";
        let formatted = md.format(input).unwrap();
        assert_eq!(md.format(&formatted).unwrap(), formatted);
    }

    #[test]
    fn test_fenced_code_blocks_all_languages() {
        let md = Markdown::default();
        let input = "\
```json
{\"a\":1,\"b\":2}
```

```JSONC
{\"c\":3}
```

```toml
name=\"metafmt\"
```

```sql
select id from users where id = 1;
```

```yaml
a:   1
b:   2
```

```xml
<root><item id=\"1\"/></root>
```

```dockerfile
from   alpine:3.20
```

```ini
[core]
indent_size=2
```

```markdown
#  Nested
```

```unknown
  leave   me   alone
```
";
        let formatted = md.format(input).unwrap();
        assert!(formatted.contains("\"a\": 1"));
        assert!(formatted.contains("\"c\": 3"));
        assert!(formatted.contains("name = \"metafmt\""));
        assert!(formatted.contains("SELECT"));
        assert!(formatted.contains("a: 1"));
        assert!(formatted.contains("<root>\n  <item id=\"1\" />\n</root>"));
        assert!(formatted.contains("FROM alpine:3.20"));
        assert!(formatted.contains("[core]\nindent_size = 2"));
        assert!(formatted.contains("# Nested"));
        assert!(formatted.contains("  leave   me   alone"));
        assert_eq!(md.format(&formatted).unwrap(), formatted);
    }
}
