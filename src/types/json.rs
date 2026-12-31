use fjson::to_jsonc;

use super::Format;

#[derive(Clone, Copy, Default)]
pub(crate) struct Json {}

impl Format for Json {
    fn format(&self, input: &str) -> Result<String, String> {
        to_jsonc(input).map_err(|err| err.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_basic_json_and_idempotency() {
        let json = Json::default();
        let input = "{\"b\":1,\"a\":[1,2,3]}";
        let formatted = json.format(input).unwrap();
        assert_eq!(formatted, "{\n  \"b\": 1,\n  \"a\": [1, 2, 3]\n}\n");
        assert_eq!(json.format(&formatted).unwrap(), formatted);
    }

    #[test]
    fn test_jsonc_comments() {
        let json = Json::default();
        let input = "{\n// comment\n\"a\":1,\n}\n";
        let formatted = json.format(input).unwrap();
        assert!(formatted.contains("// comment"));
        assert!(formatted.contains("\"a\": 1"));
        assert_eq!(json.format(&formatted).unwrap(), formatted);
    }

    #[test]
    fn test_invalid_json() {
        let json = Json::default();
        assert!(json.format("{invalid").is_err());
    }
}
