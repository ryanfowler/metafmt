use std::{
    fs,
    io::{self, Write},
    iter::repeat_with,
    path::PathBuf,
    process::{Command, Output, Stdio},
};

struct TempTestDir(PathBuf);

impl TempTestDir {
    fn new(label: &str) -> Self {
        let suffix: String = repeat_with(fastrand::alphanumeric).take(12).collect();
        let path = std::env::temp_dir().join(format!("metafmt-cli-test-{label}-{suffix}"));
        fs::create_dir_all(&path).expect("failed to create temp test dir");
        Self(path)
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TempTestDir {
    fn drop(&mut self) {
        _ = fs::remove_dir_all(&self.0);
    }
}

fn run_metafmt(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_metafmt"))
        .args(args)
        .output()
        .expect("failed to execute metafmt")
}

fn run_metafmt_stdin(args: &[&str], stdin_data: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_metafmt"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn metafmt");
    if let Some(mut stdin) = child.stdin.take() {
        match stdin.write_all(stdin_data.as_bytes()) {
            Ok(()) => {}
            Err(err) if err.kind() == io::ErrorKind::BrokenPipe => {}
            Err(err) => panic!("failed to write stdin: {err}"),
        }
    }
    child
        .wait_with_output()
        .expect("failed to wait for metafmt")
}

#[test]
fn test_cli_nonexistent_path_exits_nonzero() {
    let dir = TempTestDir::new("nonexistent");
    let missing = dir.path().join("does-not-exist.yaml");
    let out = run_metafmt(&[missing.to_str().unwrap()]);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("error:"), "stderr: {stderr}");
}

#[test]
fn test_cli_dash_with_other_paths_errors() {
    let out = run_metafmt(&["-", "Cargo.toml"]);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("cannot be combined with other paths"),
        "stderr: {stderr}"
    );
}

#[test]
fn test_cli_stdin_filetype_and_filepath() {
    // JSONC via --stdin-filetype (case-insensitive)
    let out = run_metafmt_stdin(
        &["--stdin-filetype", "JSONC", "-"],
        "// comment\n{\"a\":1}\n",
    );
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "// comment\n{\n  \"a\": 1\n}\n"
    );

    // TOML inferred via --stdin-filepath
    let out = run_metafmt_stdin(&["--stdin-filepath", "dir/Cargo.toml", "-"], "a=1\n");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "a = 1\n");

    // Missing both flags errors
    let out = run_metafmt_stdin(&["-"], "a = 1\n");
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("--stdin-filetype") && stderr.contains("--stdin-filepath"),
        "stderr: {stderr}"
    );
}

#[test]
fn test_cli_write_diff_quiet_and_type_filters() {
    let dir = TempTestDir::new("write-diff");
    let json_path = dir.path().join("a.json");
    let toml_path = dir.path().join("b.toml");
    let yaml_path = dir.path().join("c.yaml");
    fs::write(&json_path, "{\"a\":1}\n").unwrap();
    fs::write(&toml_path, "k=1\n").unwrap();
    fs::write(&yaml_path, "x:   1\n").unwrap();

    // Check mode with --diff exits 1 and prints diff
    let out = run_metafmt(&["--diff", "--color", "never", dir.path().to_str().unwrap()]);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("warn:"), "stderr: {stderr}");
    assert!(stderr.contains("-k=1"), "stderr: {stderr}");

    // Quiet mode suppresses all stderr output while still exiting 1
    let out = run_metafmt(&["--quiet", dir.path().to_str().unwrap()]);
    assert!(!out.status.success());
    assert!(
        out.stderr.is_empty(),
        "expected empty stderr in quiet mode, got: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    // Write only json and toml (skip yaml) via --type
    let out = run_metafmt(&["-w", "-t", "json,toml", dir.path().to_str().unwrap()]);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("formatted:"), "stderr: {stderr}");
    assert_eq!(
        fs::read_to_string(&json_path).unwrap(),
        "{\n  \"a\": 1\n}\n"
    );
    assert_eq!(fs::read_to_string(&toml_path).unwrap(), "k = 1\n");
    assert_eq!(fs::read_to_string(&yaml_path).unwrap(), "x:   1\n");

    // Multiple explicit paths with --skip-type
    let out = run_metafmt(&[
        "-w",
        "--skip-type",
        "json",
        json_path.to_str().unwrap(),
        yaml_path.to_str().unwrap(),
    ]);
    assert!(out.status.success());
    assert_eq!(fs::read_to_string(&yaml_path).unwrap(), "x: 1\n");
}

#[test]
fn test_cli_single_file_with_glob_and_ignore() {
    let dir = TempTestDir::new("glob-ignore");
    let json_path = dir.path().join("only.json");
    let ignored_path = dir.path().join("ignored.json");
    let hidden_path = dir.path().join(".secret.json");
    fs::write(&json_path, "{\"a\":1}\n").unwrap();
    fs::write(&ignored_path, "{\"b\":2}\n").unwrap();
    fs::write(&hidden_path, "{\"c\":3}\n").unwrap();
    fs::write(dir.path().join(".metafmtignore"), "ignored.json\n").unwrap();

    // Single file with --glob works
    let out = run_metafmt(&["-g", "*.json", "-w", json_path.to_str().unwrap()]);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        fs::read_to_string(&json_path).unwrap(),
        "{\n  \"a\": 1\n}\n"
    );

    // Default walk respects .metafmtignore and skips hidden files
    let out = run_metafmt(&[dir.path().to_str().unwrap()]);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    // --no-ignore + --hidden sees both ignored.json and .secret.json
    let out = run_metafmt(&["--no-ignore", "--hidden", dir.path().to_str().unwrap()]);
    assert!(!out.status.success());
}
