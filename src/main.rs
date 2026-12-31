use std::path::PathBuf;

use clap::Parser;

use metafmt::{
    fmt::{self, ColorWhen},
    stdin,
    types::FileType,
    update,
};

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// Files or directories to format.
    #[arg(default_value = "./")]
    paths: Vec<PathBuf>,

    /// Controls when to use color.
    #[arg(long, value_enum, default_value_t = ColorWhen::Auto)]
    color: ColorWhen,

    /// Show a diff for each non-formatted file.
    #[arg(short, long)]
    diff: bool,

    /// Include or exclude files to format.
    #[arg(short, long)]
    glob: Vec<String>,

    /// Include hidden files and directories.
    #[arg(short = '.', long)]
    hidden: bool,

    /// List all files processed, including formatted ones.
    #[arg(short, long)]
    list_all: bool,

    /// Disable all ignore-related filtering.
    #[arg(long)]
    no_ignore: bool,

    /// The approximate number of threads to use.
    #[arg(short, long)]
    parallel: Option<usize>,

    /// Do not print info to stderr.
    #[arg(short, long)]
    quiet: bool,

    /// Skip formatting files of the given type.
    #[arg(long = "skip-type", value_enum, value_delimiter = ',')]
    skip_types: Vec<FileType>,

    /// The filepath of the data provided via stdin (used to infer filetype).
    #[arg(long)]
    stdin_filepath: Option<PathBuf>,

    /// The filetype of the data provided via stdin.
    #[arg(long)]
    stdin_filetype: Option<String>,

    /// Only format files of the given type.
    #[arg(short = 't', long = "type", value_enum, value_delimiter = ',')]
    types: Vec<FileType>,

    /// Update metafmt to the latest version.
    #[arg(short, long)]
    update: bool,

    /// Rewrite files in-place.
    #[arg(short, long)]
    write: bool,
}

fn main() {
    let cli = Cli::parse();

    let exit_code = if cli.update {
        update::update()
    } else if cli.paths.len() == 1 && cli.paths[0].as_os_str() == "-" {
        stdin::format_with_options(cli.stdin_filetype, cli.stdin_filepath)
    } else if cli.paths.iter().any(|p| p.as_os_str() == "-") {
        eprintln!("error: '-' cannot be combined with other paths");
        1
    } else {
        fmt::format(
            cli.paths,
            fmt::Options {
                color: cli.color,
                hidden: cli.hidden,
                globs: cli.glob,
                parallel: cli.parallel,
                diff: cli.diff,
                list_all: cli.list_all,
                no_ignore: cli.no_ignore,
                quiet: cli.quiet,
                types: cli.types,
                skip_types: cli.skip_types,
                write: cli.write,
            },
        )
    };

    std::process::exit(exit_code);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cli_defaults() {
        let cli = Cli::parse_from(["metafmt"]);
        assert_eq!(cli.paths, vec![PathBuf::from("./")]);
        assert_eq!(cli.color, ColorWhen::Auto);
        assert!(!cli.diff);
        assert!(!cli.hidden);
        assert!(!cli.list_all);
        assert!(!cli.no_ignore);
        assert!(!cli.quiet);
        assert!(!cli.update);
        assert!(!cli.write);
        assert!(cli.types.is_empty());
        assert!(cli.skip_types.is_empty());
    }

    #[test]
    fn test_cli_multiple_paths_and_flags() {
        let cli = Cli::parse_from([
            "metafmt",
            "--color",
            "always",
            "-t",
            "json",
            "--type",
            "md",
            "--skip-type",
            "yml",
            "-w",
            "a.json",
            "b.toml",
        ]);
        assert_eq!(
            cli.paths,
            vec![PathBuf::from("a.json"), PathBuf::from("b.toml")]
        );
        assert_eq!(cli.color, ColorWhen::Always);
        assert_eq!(cli.types, vec![FileType::Json, FileType::Markdown]);
        assert_eq!(cli.skip_types, vec![FileType::Yaml]);
        assert!(cli.write);
    }

    #[test]
    fn test_cli_stdin_dash() {
        let cli = Cli::parse_from(["metafmt", "--stdin-filetype", "json", "-"]);
        assert_eq!(cli.paths, vec![PathBuf::from("-")]);
        assert_eq!(cli.stdin_filetype.as_deref(), Some("json"));
    }
}
