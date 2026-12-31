use super::{json::Json, sql::Sql, toml::Toml, yaml::Yaml, Format};

use cmarkfmt::Formatter;

#[derive(Copy, Clone, Default)]
pub(crate) struct Markdown {
    json: Json,
    sql: Sql,
    toml: Toml,
    yaml: Yaml,
}

impl Format for Markdown {
    fn format(&self, input: &str) -> Result<String, String> {
        let md = *self;
        Formatter::default()
            .code_formatter(move |lang, code| {
                match lang {
                    "json" | "jsonc" | "hjson" | "jwcc" => md.json.format(code),
                    "md" => md.format(code),
                    "sql" => md.sql.format(code),
                    "toml" => md.toml.format(code),
                    "yml" | "yaml" => md.yaml.format(code),
                    _ => return None,
                }
                .ok()
            })
            .format(input)
            .map_err(|err| err.to_string())
    }
}
