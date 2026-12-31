use std::{
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use crate::types::FileType;

pub(crate) fn format(filetype: Option<String>) -> i32 {
    format_with_options(filetype, None)
}

pub(crate) fn format_with_options(filetype: Option<String>, filepath: Option<PathBuf>) -> i32 {
    let filetype = match resolve_filetype(filetype.as_deref(), filepath.as_deref()) {
        Ok(ft) => ft,
        Err(err) => {
            eprintln!("error: {err}");
            return 1;
        }
    };

    let mut input = String::new();
    if let Err(err) = io::stdin().read_to_string(&mut input) {
        eprintln!("error: {err}");
        return 1;
    }

    let output = match filetype.format(&input) {
        Ok(output) => output,
        Err(err) => {
            eprintln!("error: {err}");
            return 1;
        }
    };

    if let Err(err) = io::stdout().write_all(output.as_bytes()) {
        eprintln!("error: {err}");
        return 1;
    }

    0
}

fn resolve_filetype(filetype: Option<&str>, filepath: Option<&Path>) -> Result<FileType, String> {
    if let Some(ft) = filetype {
        FileType::from_str_case_insensitive(ft).ok_or_else(|| format!("unknown format '{ft}'"))
    } else if let Some(path) = filepath {
        FileType::from_path(path)
            .ok_or_else(|| format!("unknown format for path '{}'", path.display()))
    } else {
        Err("the '--stdin-filetype' or '--stdin-filepath' flag must be provided".to_string())
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::types::FileType;

    use super::resolve_filetype;

    #[test]
    fn test_resolve_filetype_from_flag() {
        assert_eq!(resolve_filetype(Some("jsonc"), None), Ok(FileType::Json));
        assert_eq!(resolve_filetype(Some("HJSON"), None), Ok(FileType::Json));
        assert_eq!(resolve_filetype(Some("jwcc"), None), Ok(FileType::Json));
        assert_eq!(
            resolve_filetype(Some("Markdown"), None),
            Ok(FileType::Markdown)
        );
        assert_eq!(resolve_filetype(Some("TOML"), None), Ok(FileType::Toml));
        assert!(resolve_filetype(Some("unknown"), None).is_err());
    }

    #[test]
    fn test_resolve_filetype_from_path() {
        assert_eq!(
            resolve_filetype(None, Some(Path::new("Cargo.toml"))),
            Ok(FileType::Toml)
        );
        assert_eq!(
            resolve_filetype(None, Some(Path::new("config.JSONC"))),
            Ok(FileType::Json)
        );
        assert!(resolve_filetype(None, Some(Path::new("main.rs"))).is_err());
    }

    #[test]
    fn test_resolve_filetype_precedence_and_missing() {
        assert_eq!(
            resolve_filetype(Some("yaml"), Some(Path::new("Cargo.toml"))),
            Ok(FileType::Yaml)
        );
        assert!(resolve_filetype(None, None).is_err());
    }
}
