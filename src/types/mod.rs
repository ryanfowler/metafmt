use std::path::Path;

use clap::ValueEnum;

pub mod dockerfile;
pub mod ini;
pub mod json;
pub mod markdown;
pub mod sql;
pub mod toml;
pub mod xml;
pub mod yaml;

pub trait Format {
    fn format(&self, input: &str) -> Result<String, String>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum FileType {
    #[value(alias = "docker")]
    Dockerfile,
    #[value(alias = "cfg")]
    Ini,
    Json,
    #[value(alias = "md")]
    Markdown,
    Sql,
    Toml,
    Xml,
    #[value(alias = "yml")]
    Yaml,
}

impl FileType {
    pub fn from_str_case_insensitive(s: &str) -> Option<Self> {
        if s.eq_ignore_ascii_case("dockerfile")
            || s.eq_ignore_ascii_case("docker")
            || s.eq_ignore_ascii_case("containerfile")
        {
            Some(Self::Dockerfile)
        } else if s.eq_ignore_ascii_case("ini")
            || s.eq_ignore_ascii_case("cfg")
            || s.eq_ignore_ascii_case("editorconfig")
        {
            Some(Self::Ini)
        } else if s.eq_ignore_ascii_case("json")
            || s.eq_ignore_ascii_case("jsonc")
            || s.eq_ignore_ascii_case("hjson")
            || s.eq_ignore_ascii_case("jwcc")
        {
            Some(Self::Json)
        } else if s.eq_ignore_ascii_case("md") || s.eq_ignore_ascii_case("markdown") {
            Some(Self::Markdown)
        } else if s.eq_ignore_ascii_case("sql") {
            Some(Self::Sql)
        } else if s.eq_ignore_ascii_case("toml") {
            Some(Self::Toml)
        } else if s.eq_ignore_ascii_case("xml")
            || s.eq_ignore_ascii_case("svg")
            || s.eq_ignore_ascii_case("plist")
            || s.eq_ignore_ascii_case("csproj")
            || s.eq_ignore_ascii_case("xhtml")
            || s.eq_ignore_ascii_case("xsd")
            || s.eq_ignore_ascii_case("xsl")
            || s.eq_ignore_ascii_case("xslt")
        {
            Some(Self::Xml)
        } else if s.eq_ignore_ascii_case("yaml") || s.eq_ignore_ascii_case("yml") {
            Some(Self::Yaml)
        } else {
            None
        }
    }

    pub fn from_path(path: &Path) -> Option<Self> {
        if let Some(file_name) = path.file_name().and_then(std::ffi::OsStr::to_str) {
            if is_dockerfile_name(file_name) {
                return Some(Self::Dockerfile);
            }
            if file_name.eq_ignore_ascii_case(".editorconfig") {
                return Some(Self::Ini);
            }
        }
        path.extension()
            .and_then(std::ffi::OsStr::to_str)
            .and_then(Self::from_str_case_insensitive)
    }

    pub fn format(&self, input: &str) -> Result<String, String> {
        match self {
            Self::Dockerfile => dockerfile::Dockerfile::default().format(input),
            Self::Ini => ini::Ini::default().format(input),
            Self::Json => json::Json::default().format(input),
            Self::Markdown => markdown::Markdown::default().format(input),
            Self::Sql => sql::Sql::default().format(input),
            Self::Toml => toml::Toml::default().format(input),
            Self::Xml => xml::Xml::default().format(input),
            Self::Yaml => yaml::Yaml::default().format(input),
        }
    }
}

fn is_dockerfile_name(name: &str) -> bool {
    name.eq_ignore_ascii_case("dockerfile")
        || name.eq_ignore_ascii_case("containerfile")
        || (name.starts_with("Dockerfile.") && name.len() > "Dockerfile.".len())
        || (name.starts_with("Containerfile.") && name.len() > "Containerfile.".len())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::FileType;

    #[test]
    fn test_from_str_case_insensitive() {
        for ext in [
            "dockerfile",
            "Dockerfile",
            "docker",
            "DOCKER",
            "containerfile",
            "Containerfile",
        ] {
            assert_eq!(
                FileType::from_str_case_insensitive(ext),
                Some(FileType::Dockerfile)
            );
        }
        for ext in ["ini", "INI", "cfg", "CFG", "editorconfig", "EditorConfig"] {
            assert_eq!(
                FileType::from_str_case_insensitive(ext),
                Some(FileType::Ini)
            );
        }
        for ext in [
            "json", "JSON", "jsonc", "JsonC", "hjson", "HJSON", "jwcc", "JWCC",
        ] {
            assert_eq!(
                FileType::from_str_case_insensitive(ext),
                Some(FileType::Json)
            );
        }
        for ext in ["md", "MD", "markdown", "Markdown", "MARKDOWN"] {
            assert_eq!(
                FileType::from_str_case_insensitive(ext),
                Some(FileType::Markdown)
            );
        }
        for ext in ["sql", "SQL", "Sql"] {
            assert_eq!(
                FileType::from_str_case_insensitive(ext),
                Some(FileType::Sql)
            );
        }
        for ext in ["toml", "TOML", "Toml"] {
            assert_eq!(
                FileType::from_str_case_insensitive(ext),
                Some(FileType::Toml)
            );
        }
        for ext in [
            "xml", "XML", "svg", "SVG", "plist", "csproj", "xhtml", "xsd", "xsl", "xslt",
        ] {
            assert_eq!(
                FileType::from_str_case_insensitive(ext),
                Some(FileType::Xml)
            );
        }
        for ext in ["yaml", "YAML", "yml", "YML", "Yaml"] {
            assert_eq!(
                FileType::from_str_case_insensitive(ext),
                Some(FileType::Yaml)
            );
        }
        for ext in ["", "rs", "txt"] {
            assert_eq!(FileType::from_str_case_insensitive(ext), None);
        }
    }

    #[test]
    fn test_from_path() {
        assert_eq!(
            FileType::from_path(Path::new("Dockerfile")),
            Some(FileType::Dockerfile)
        );
        assert_eq!(
            FileType::from_path(Path::new("docker/Dockerfile.prod")),
            Some(FileType::Dockerfile)
        );
        assert_eq!(
            FileType::from_path(Path::new("app.dockerfile")),
            Some(FileType::Dockerfile)
        );
        assert_eq!(
            FileType::from_path(Path::new("Containerfile")),
            Some(FileType::Dockerfile)
        );
        assert_eq!(
            FileType::from_path(Path::new("Containerfile.dev")),
            Some(FileType::Dockerfile)
        );
        assert_eq!(
            FileType::from_path(Path::new("src/types/dockerfile.rs")),
            None
        );
        assert_eq!(
            FileType::from_path(Path::new(".editorconfig")),
            Some(FileType::Ini)
        );
        assert_eq!(
            FileType::from_path(Path::new("setup.cfg")),
            Some(FileType::Ini)
        );
        assert_eq!(
            FileType::from_path(Path::new("config.INI")),
            Some(FileType::Ini)
        );
        assert_eq!(
            FileType::from_path(Path::new("dir/config.JSONC")),
            Some(FileType::Json)
        );
        assert_eq!(
            FileType::from_path(Path::new("README.MD")),
            Some(FileType::Markdown)
        );
        assert_eq!(
            FileType::from_path(Path::new("docs/guide.markdown")),
            Some(FileType::Markdown)
        );
        assert_eq!(
            FileType::from_path(Path::new("migrations/001.sql")),
            Some(FileType::Sql)
        );
        assert_eq!(
            FileType::from_path(Path::new("Cargo.toml")),
            Some(FileType::Toml)
        );
        assert_eq!(
            FileType::from_path(Path::new("pom.xml")),
            Some(FileType::Xml)
        );
        assert_eq!(
            FileType::from_path(Path::new("icon.SVG")),
            Some(FileType::Xml)
        );
        assert_eq!(
            FileType::from_path(Path::new(".github/workflows/ci.YML")),
            Some(FileType::Yaml)
        );
        assert_eq!(FileType::from_path(Path::new("Makefile")), None);
        assert_eq!(FileType::from_path(Path::new("src/main.rs")), None);
    }

    #[test]
    fn test_format_dispatch() {
        assert_eq!(
            FileType::Dockerfile.format("from  alpine").unwrap(),
            "FROM alpine\n"
        );
        assert_eq!(
            FileType::Ini.format("[sec]\na=1").unwrap(),
            "[sec]\na = 1\n"
        );
        assert_eq!(
            FileType::Json.format("{\"a\":1}").unwrap(),
            "{\n  \"a\": 1\n}\n"
        );
        assert_eq!(FileType::Sql.format("select 1").unwrap(), "SELECT\n  1\n");
        assert_eq!(FileType::Toml.format("a=1").unwrap(), "a = 1\n");
        assert_eq!(
            FileType::Xml.format("<a ><b/></a>").unwrap(),
            "<a>\n  <b />\n</a>\n"
        );
        assert_eq!(FileType::Yaml.format("a:   1").unwrap(), "a: 1\n");
        assert_eq!(
            FileType::Markdown.format("#  Title\n").unwrap(),
            "# Title\n"
        );
    }
}
