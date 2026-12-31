use std::{
    fmt::Display,
    fs::{self, remove_file, rename, OpenOptions},
    io::{self, IsTerminal, Read, Result, Write},
    iter::repeat_with,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    thread,
};

use clap::ValueEnum;
use diffy::{create_patch, PatchFormatter};
use ignore::{overrides::OverrideBuilder, WalkBuilder, WalkState};
use termcolor::{Buffer, BufferWriter, Color, ColorChoice, ColorSpec, WriteColor};

use crate::types::{json::Json, markdown::Markdown, sql::Sql, toml::Toml, yaml::Yaml, Format};

const DEFAULT_BUF_CAPACITY: usize = 4096;
const MAX_BUF_CAPACITY: usize = 1024 * 1024;
const TEMP_FILE_MAX_ATTEMPTS: usize = 16;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub(crate) enum ColorWhen {
    #[default]
    Auto,
    Always,
    Never,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum FileType {
    Json,
    #[value(alias = "md")]
    Markdown,
    Sql,
    Toml,
    #[value(alias = "yml")]
    Yaml,
}

#[derive(Default, Clone)]
pub(crate) struct Options {
    pub(crate) color: ColorWhen,
    pub(crate) hidden: bool,
    pub(crate) globs: Vec<String>,
    pub(crate) parallel: Option<usize>,
    pub(crate) diff: bool,
    pub(crate) list_all: bool,
    pub(crate) no_ignore: bool,
    pub(crate) quiet: bool,
    pub(crate) types: Vec<FileType>,
    pub(crate) skip_types: Vec<FileType>,
    pub(crate) write: bool,
}

impl Options {
    fn is_type_enabled(&self, file_type: FileType) -> bool {
        if !self.types.is_empty() && !self.types.contains(&file_type) {
            return false;
        }
        if self.skip_types.contains(&file_type) {
            return false;
        }
        true
    }
}

pub(crate) fn format(paths: Vec<PathBuf>, ops: Options) -> i32 {
    let js = Json::default();
    let md = Markdown::default();
    let sql = Sql::default();
    let tm = Toml::default();
    let ym = Yaml::default();

    let color_choice = match ops.color {
        ColorWhen::Always => ColorChoice::Always,
        ColorWhen::Never => ColorChoice::Never,
        ColorWhen::Auto => {
            if io::stderr().is_terminal() {
                ColorChoice::Auto
            } else {
                ColorChoice::Never
            }
        }
    };
    let writer = Arc::new(BufferWriter::stderr(color_choice));
    let counts = Arc::new(AtomicCounts::default());

    let mut valid_paths = Vec::with_capacity(paths.len());
    for path in &paths {
        if let Err(err) = fs::metadata(path) {
            if !ops.quiet {
                let mut buf = writer.buffer();
                print_path_error(&mut buf, path, &err);
                _ = writer.print(&buf);
            }
            counts.incr_err();
        } else {
            valid_paths.push(path.clone());
        }
    }

    if !valid_paths.is_empty() {
        let walkbuilder = match build_walk(&valid_paths, &ops, &writer) {
            Some(walk) => walk,
            None => return 1,
        };
        let roots = Arc::new(valid_paths);
        walkbuilder.build_parallel().run(|| {
            let roots = roots.clone();
            let ops = ops.clone();
            let writer = writer.clone();
            let counts = counts.clone();
            let mut buf = writer.buffer();
            let mut in_buf = String::with_capacity(DEFAULT_BUF_CAPACITY);
            Box::new(move |result| {
                let entry = match result {
                    Ok(entry) => entry,
                    Err(err) => {
                        if !ops.quiet {
                            buf.clear();
                            print_error(&mut buf, err);
                            _ = writer.print(&buf);
                        }
                        counts.incr_err();
                        return WalkState::Continue;
                    }
                };

                let path = entry.path();
                let is_file = match entry.file_type() {
                    Some(ft) if ft.is_file() => true,
                    Some(ft) if ft.is_symlink() => path.is_file(),
                    Some(_) => false,
                    None => path.is_file(),
                };
                if !is_file {
                    return WalkState::Continue;
                }

                let Some(file_type) = file_type_from_path(path) else {
                    return WalkState::Continue;
                };
                if !ops.is_type_enabled(file_type) {
                    return WalkState::Continue;
                }

                buf.clear();
                let outcome = match file_type {
                    FileType::Json => check_file(&roots, path, &mut in_buf, &mut buf, js, &ops),
                    FileType::Markdown => check_file(&roots, path, &mut in_buf, &mut buf, md, &ops),
                    FileType::Sql => check_file(&roots, path, &mut in_buf, &mut buf, sql, &ops),
                    FileType::Toml => check_file(&roots, path, &mut in_buf, &mut buf, tm, &ops),
                    FileType::Yaml => check_file(&roots, path, &mut in_buf, &mut buf, ym, &ops),
                };
                if in_buf.capacity() > MAX_BUF_CAPACITY {
                    in_buf.clear();
                    in_buf.shrink_to(DEFAULT_BUF_CAPACITY);
                }
                counts.incr_outcome(outcome);
                _ = writer.print(&buf);

                WalkState::Continue
            })
        });
    }

    let mut buf = writer.buffer();
    let out = output(&mut buf, counts.snapshot(), &ops);
    _ = writer.print(&buf);
    out
}

fn file_type_from_path(path: &Path) -> Option<FileType> {
    let ext = path.extension()?.to_str()?;
    match ext.to_ascii_lowercase().as_str() {
        "json" | "jsonc" | "hjson" | "jwcc" => Some(FileType::Json),
        "md" => Some(FileType::Markdown),
        "sql" => Some(FileType::Sql),
        "toml" => Some(FileType::Toml),
        "yaml" | "yml" => Some(FileType::Yaml),
        _ => None,
    }
}

fn display_path<'a>(roots: &[PathBuf], path: &'a Path) -> &'a Path {
    if roots.len() == 1 {
        if let Ok(stripped) = path.strip_prefix(&roots[0]) {
            if !stripped.as_os_str().is_empty() {
                return stripped;
            }
        }
    } else if let Ok(stripped) = path.strip_prefix("./") {
        if !stripped.as_os_str().is_empty() {
            return stripped;
        }
    }
    path
}

fn build_walk(paths: &[PathBuf], ops: &Options, writer: &BufferWriter) -> Option<WalkBuilder> {
    let mut builder = WalkBuilder::new(&paths[0]);
    for path in &paths[1..] {
        builder.add(path);
    }
    let num_threads = ops
        .parallel
        .unwrap_or_else(|| {
            thread::available_parallelism()
                .map(|v| v.get())
                .unwrap_or(1)
        })
        .max(1);
    builder
        .standard_filters(!ops.no_ignore)
        .hidden(!ops.hidden)
        .threads(num_threads);
    if num_threads == 1 {
        builder.sort_by_file_path(|p1, p2| p1.cmp(p2));
    }
    if !ops.no_ignore {
        builder.add_custom_ignore_filename(".metafmtignore");
    }
    if !ops.globs.is_empty() {
        let override_root = if paths.len() == 1 {
            paths[0].as_path()
        } else {
            Path::new(".")
        };
        let mut override_builder = OverrideBuilder::new(override_root);
        for glob in &ops.globs {
            if let Err(err) = override_builder.add(glob) {
                let mut buf = writer.buffer();
                print_error(&mut buf, err);
                _ = writer.print(&buf);
                return None;
            }
        }
        let overrides = match override_builder.build() {
            Ok(ovr) => ovr,
            Err(err) => {
                let mut buf = writer.buffer();
                print_error(&mut buf, err);
                _ = writer.print(&buf);
                return None;
            }
        };
        builder.overrides(overrides);
    }
    Some(builder)
}

fn check_file(
    roots: &[PathBuf],
    path: &Path,
    in_buf: &mut String,
    buf: &mut Buffer,
    formatter: impl Format,
    ops: &Options,
) -> Outcome {
    let ppath = display_path(roots, path);
    if let Err(err) = read_file(path, in_buf) {
        if !ops.quiet {
            print_path_error(buf, ppath, &err);
        }
        return Outcome::Err;
    }

    let out = match formatter.format(in_buf) {
        Ok(out) => out,
        Err(err) => {
            if !ops.quiet {
                print_path_error(buf, ppath, &err);
            }
            return Outcome::Err;
        }
    };

    if &out == in_buf {
        if !ops.quiet && ops.list_all {
            _ = buf.set_color(ColorSpec::new().set_fg(Some(Color::Green)).set_bold(true));
            _ = write!(buf, "info:");
            _ = buf.reset();
            _ = writeln!(buf, "  {}", ppath.display());
        }
        return Outcome::Ok;
    }

    if ops.write {
        if let Err(err) = write_file(path, out.as_bytes()) {
            if !ops.quiet {
                print_path_error(buf, ppath, &format!("writing file: {err}"));
            }
            return Outcome::Err;
        }
    }
    if !ops.quiet {
        if ops.write {
            _ = buf.set_color(ColorSpec::new().set_fg(Some(Color::Cyan)).set_bold(true));
            _ = write!(buf, "formatted:");
            _ = buf.reset();
            _ = writeln!(buf, " {}", ppath.display());
        } else {
            _ = buf.set_color(ColorSpec::new().set_fg(Some(Color::Yellow)).set_bold(true));
            _ = write!(buf, "warn:");
            _ = buf.reset();
            _ = writeln!(buf, "  {}", ppath.display());
        }
        if ops.diff {
            let df = if buf.supports_color() {
                PatchFormatter::new().with_color()
            } else {
                PatchFormatter::default()
            };
            print_diffs(buf, &df, in_buf, &out);
        }
    }
    Outcome::Warn
}

fn read_file(path: &Path, buf: &mut String) -> std::io::Result<usize> {
    buf.clear();
    let mut file = std::fs::File::open(path)?;
    file.read_to_string(buf)
}

fn print_error(buf: &mut Buffer, err: impl Display) {
    _ = buf.set_color(ColorSpec::new().set_fg(Some(Color::Red)).set_bold(true));
    _ = write!(buf, "error:");
    _ = buf.reset();
    _ = writeln!(buf, " {err}");
}

fn print_path_error(buf: &mut Buffer, path: &Path, err: &impl Display) {
    _ = buf.set_color(ColorSpec::new().set_fg(Some(Color::Red)).set_bold(true));
    _ = write!(buf, "error:");
    _ = buf.reset();
    _ = write!(buf, " {}: ", path.display());
    _ = buf.set_color(ColorSpec::new().set_dimmed(true));
    _ = writeln!(buf, "{err}");
    _ = buf.reset();
}

fn output(buf: &mut Buffer, counts: Counts, ops: &Options) -> i32 {
    let exit_code = i32::from(counts.err > 0 || (counts.warn > 0 && !ops.write));
    if ops.quiet {
        return exit_code;
    }

    if counts.err == 0 && counts.warn == 0 && counts.ok == 0 {
        _ = writeln!(buf, "No files to format");
        return 0;
    }

    if counts.err > 0 || counts.warn > 0 || ops.list_all {
        _ = writeln!(buf);
    }

    if counts.err > 0 {
        _ = buf.set_color(ColorSpec::new().set_fg(Some(Color::Red)));
        _ = writeln!(
            buf,
            "✗ {} error{}",
            counts.err,
            if counts.err != 1 { "s" } else { "" }
        );
        _ = buf.reset();
    }
    if counts.warn > 0 {
        if ops.write {
            _ = buf.set_color(ColorSpec::new().set_fg(Some(Color::Cyan)));
            _ = writeln!(
                buf,
                "✓ {} file{} (formatted)",
                counts.warn,
                if counts.warn != 1 { "s" } else { "" }
            );
        } else {
            _ = buf.set_color(ColorSpec::new().set_fg(Some(Color::Yellow)));
            _ = writeln!(
                buf,
                "⚠ {} warning{}",
                counts.warn,
                if counts.warn != 1 { "s" } else { "" }
            );
        }
        _ = buf.reset();
    }
    _ = writeln!(buf, "✓ {} okay", counts.ok);
    exit_code
}

#[derive(Copy, Clone, Debug)]
enum Outcome {
    Ok,
    Warn,
    Err,
}

#[derive(Default)]
struct AtomicCounts {
    ok: AtomicUsize,
    warn: AtomicUsize,
    err: AtomicUsize,
}

impl AtomicCounts {
    fn incr_outcome(&self, outcome: Outcome) {
        match outcome {
            Outcome::Ok => self.ok.fetch_add(1, Ordering::Relaxed),
            Outcome::Warn => self.warn.fetch_add(1, Ordering::Relaxed),
            Outcome::Err => self.err.fetch_add(1, Ordering::Relaxed),
        };
    }

    fn incr_err(&self) {
        self.err.fetch_add(1, Ordering::Relaxed);
    }

    fn snapshot(&self) -> Counts {
        Counts {
            ok: self.ok.load(Ordering::Relaxed),
            warn: self.warn.load(Ordering::Relaxed),
            err: self.err.load(Ordering::Relaxed),
        }
    }
}

#[derive(Clone, Debug, Default)]
struct Counts {
    ok: usize,
    warn: usize,
    err: usize,
}

fn print_diffs(buf: &mut Buffer, f: &PatchFormatter, orig: &str, out: &str) {
    _ = buf.set_color(ColorSpec::new().set_dimmed(true));
    _ = writeln!(buf, "{:-^1$}", "-", 40);
    _ = buf.reset();
    let patch = create_patch(orig, out);
    _ = writeln!(buf, "{}", f.fmt_patch(&patch));
}

fn write_file(path: &Path, content: &[u8]) -> Result<()> {
    let target_path = fs::canonicalize(path)?;
    let metadata = fs::metadata(&target_path)?;
    let parent = target_path.parent().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "target path has no parent directory",
        )
    })?;
    let temp_path = write_to_temp_file(parent, content, metadata.permissions())?;
    if let Err(err) = rename(&temp_path, &target_path) {
        _ = remove_file(&temp_path);
        Err(err)
    } else {
        Ok(())
    }
}

fn write_to_temp_file(dir: &Path, content: &[u8], permissions: fs::Permissions) -> Result<PathBuf> {
    let mut last_err = None;
    for _ in 0..TEMP_FILE_MAX_ATTEMPTS {
        let name: String = repeat_with(fastrand::alphanumeric).take(16).collect();
        let temp_path = dir.join(format!(".metafmt.{name}.tmp"));
        match OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temp_path)
        {
            Ok(mut file) => {
                if let Err(err) = file
                    .write_all(content)
                    .and_then(|()| fs::set_permissions(&temp_path, permissions))
                {
                    drop(file);
                    _ = remove_file(&temp_path);
                    return Err(err);
                }
                return Ok(temp_path);
            }
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
                last_err = Some(err);
            }
            Err(err) => return Err(err),
        }
    }
    Err(last_err.unwrap_or_else(|| {
        io::Error::new(io::ErrorKind::AlreadyExists, "failed to create temp file")
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_temp_dir(label: &str) -> PathBuf {
        let suffix: String = repeat_with(fastrand::alphanumeric).take(10).collect();
        let dir = std::env::temp_dir().join(format!("metafmt-test-{label}-{suffix}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn test_file_type_case_insensitive() {
        assert_eq!(
            file_type_from_path(Path::new("foo.JSON")),
            Some(FileType::Json)
        );
        assert_eq!(
            file_type_from_path(Path::new("foo.JsonC")),
            Some(FileType::Json)
        );
        assert_eq!(
            file_type_from_path(Path::new("README.MD")),
            Some(FileType::Markdown)
        );
        assert_eq!(
            file_type_from_path(Path::new("query.SQL")),
            Some(FileType::Sql)
        );
        assert_eq!(
            file_type_from_path(Path::new("Cargo.TOML")),
            Some(FileType::Toml)
        );
        assert_eq!(
            file_type_from_path(Path::new("config.YML")),
            Some(FileType::Yaml)
        );
        assert_eq!(
            file_type_from_path(Path::new("config.YAML")),
            Some(FileType::Yaml)
        );
        assert_eq!(file_type_from_path(Path::new("notes.txt")), None);
    }

    #[test]
    fn test_type_filtering() {
        let ops = Options {
            types: vec![FileType::Json, FileType::Toml],
            skip_types: vec![FileType::Toml],
            ..Options::default()
        };
        assert!(ops.is_type_enabled(FileType::Json));
        assert!(!ops.is_type_enabled(FileType::Toml));
        assert!(!ops.is_type_enabled(FileType::Yaml));
    }

    #[test]
    fn test_print_error_has_newline_and_no_trailing_colon() {
        let mut buf = Buffer::no_color();
        print_error(&mut buf, "something went wrong");
        assert_eq!(
            String::from_utf8(buf.into_inner()).unwrap(),
            "error: something went wrong\n"
        );
    }

    #[test]
    fn test_output_quiet_suppresses_summary() {
        let mut buf = Buffer::no_color();
        let ops = Options {
            quiet: true,
            ..Options::default()
        };
        let code = output(
            &mut buf,
            Counts {
                ok: 1,
                warn: 2,
                err: 0,
            },
            &ops,
        );
        assert_eq!(code, 1);
        assert!(buf.into_inner().is_empty());
    }

    #[test]
    fn test_output_write_mode_prints_formatted() {
        let mut buf = Buffer::no_color();
        let ops = Options {
            write: true,
            ..Options::default()
        };
        let code = output(
            &mut buf,
            Counts {
                ok: 1,
                warn: 2,
                err: 0,
            },
            &ops,
        );
        assert_eq!(code, 0);
        let text = String::from_utf8(buf.into_inner()).unwrap();
        assert!(text.contains("(formatted)"), "unexpected output: {text}");
        assert!(!text.contains("warning"), "unexpected output: {text}");
    }

    #[test]
    fn test_nonexistent_path_returns_error() {
        let dir = unique_temp_dir("nonexistent");
        let missing = dir.join("does-not-exist.json");
        let code = format(
            vec![missing],
            Options {
                quiet: true,
                ..Options::default()
            },
        );
        assert_eq!(code, 1);
        _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn test_write_file_preserves_symlink_and_permissions() {
        use std::os::unix::fs::{symlink, PermissionsExt};

        let dir = unique_temp_dir("symlink");
        let target = dir.join("target.json");
        let link = dir.join("link.json");
        fs::write(&target, b"{\"a\":1}\n").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o640)).unwrap();
        symlink(&target, &link).unwrap();

        write_file(&link, b"{\n  \"a\": 1\n}\n").unwrap();

        // Symlink must still be a symlink, not replaced by a regular file.
        assert!(fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        // Target file must have updated contents and preserved permissions.
        assert_eq!(fs::read_to_string(&target).unwrap(), "{\n  \"a\": 1\n}\n");
        let mode = fs::metadata(&target).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o640);

        _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_format_multiple_paths_and_type_filter() {
        let dir = unique_temp_dir("multi");
        let json_file = dir.join("a.JSON");
        let toml_file = dir.join("b.toml");
        fs::write(&json_file, b"{\"a\":1}\n").unwrap();
        fs::write(&toml_file, b"a=1\n").unwrap();

        // Only format JSON with --write: json_file is formatted, toml_file untouched.
        let code = format(
            vec![json_file.clone(), toml_file.clone()],
            Options {
                write: true,
                quiet: true,
                types: vec![FileType::Json],
                ..Options::default()
            },
        );
        assert_eq!(code, 0);
        assert_eq!(
            fs::read_to_string(&json_file).unwrap(),
            "{\n  \"a\": 1\n}\n"
        );
        assert_eq!(fs::read_to_string(&toml_file).unwrap(), "a=1\n");

        _ = fs::remove_dir_all(&dir);
    }
}
