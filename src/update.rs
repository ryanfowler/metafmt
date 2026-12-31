use std::io::{self, IsTerminal, Write};

use termcolor::{BufferWriter, Color, ColorChoice, ColorSpec, WriteColor};

#[cfg(feature = "self-update")]
use std::{
    cmp::Ordering,
    env, fs,
    io::Read,
    iter::repeat_with,
    path::{Path, PathBuf},
    time::Duration,
};

#[cfg(feature = "self-update")]
use flate2::read::GzDecoder;
#[cfg(feature = "self-update")]
use serde::Deserialize;
#[cfg(feature = "self-update")]
use tar::Archive;
#[cfg(feature = "self-update")]
use ureq::Agent;

#[cfg(feature = "self-update")]
type Error = Box<dyn std::error::Error>;

#[cfg(feature = "self-update")]
static TARGET: &str = env!("TARGET");
#[cfg(feature = "self-update")]
static VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(feature = "self-update")]
pub fn update() -> i32 {
    let writer = new_writer();
    if let Err(err) = update_in_place(&writer) {
        _ = write_error(&writer, &err.to_string());
        1
    } else {
        0
    }
}

#[cfg(not(feature = "self-update"))]
pub fn update() -> i32 {
    let writer = new_writer();
    _ = write_error(&writer, "self-update was disabled at compile time");
    1
}

#[cfg(feature = "self-update")]
fn update_in_place(writer: &BufferWriter) -> Result<(), Error> {
    let agent = Agent::config_builder()
        .user_agent(format!("metafmt/{VERSION}"))
        .timeout_global(Some(Duration::from_secs(300)))
        .build()
        .into();

    let latest = get_latest_info(writer, &agent)?;
    match compare_versions(VERSION, &latest) {
        Some(Ordering::Equal) => {
            let msg = format!("  already using the latest version (v{VERSION})");
            return write_raw(writer, &msg);
        }
        Some(Ordering::Greater) => {
            let msg = format!(
                "  current version (v{VERSION}) is newer than the latest release ({latest})"
            );
            return write_raw(writer, &msg);
        }
        Some(Ordering::Less) => {}
        None => {
            let latest_stripped = latest.strip_prefix('v').unwrap_or(&latest);
            let current_stripped = VERSION.strip_prefix('v').unwrap_or(VERSION);
            if latest_stripped == current_stripped {
                let msg = format!("  already using the latest version (v{VERSION})");
                return write_raw(writer, &msg);
            }
        }
    }

    let exe_path = fs::canonicalize(env::current_exe()?)?;
    let exe_dir = exe_path
        .parent()
        .ok_or("failed to determine executable parent directory")?;
    let exe_perms = fs::metadata(&exe_path)?.permissions();

    let temp_dir = TempDir::new_in(exe_dir)?;
    let reader = download_artifact(writer, &agent, &latest)?;
    unpack_artifact(&temp_dir.0, reader)?;

    let src = temp_dir.0.join("metafmt");
    fs::set_permissions(&src, exe_perms)?;
    fs::rename(&src, &exe_path)?;

    let msg = format!("  metafmt successfully updated ({latest})");
    write_raw(writer, &msg)
}

#[cfg(feature = "self-update")]
#[derive(Debug, PartialEq, Eq)]
struct SemVer<'a> {
    major: u64,
    minor: u64,
    patch: u64,
    pre: Option<&'a str>,
}

#[cfg(feature = "self-update")]
fn parse_u64_digits(s: &str) -> Option<u64> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

#[cfg(feature = "self-update")]
fn parse_version(version: &str) -> Option<SemVer<'_>> {
    let version = version.strip_prefix('v').unwrap_or(version);
    // Strip build metadata (+...) per SemVer 2.0.0.
    let version = version.split('+').next().unwrap_or(version);
    let (core, pre) = match version.split_once('-') {
        Some((c, p)) if !p.is_empty() => (c, Some(p)),
        Some(_) => return None,
        None => (version, None),
    };
    let mut parts = core.split('.');
    let major = parse_u64_digits(parts.next()?)?;
    let minor = parse_u64_digits(parts.next()?)?;
    let patch = parse_u64_digits(parts.next()?)?;
    if parts.next().is_some() {
        return None;
    }
    Some(SemVer {
        major,
        minor,
        patch,
        pre,
    })
}

#[cfg(feature = "self-update")]
fn compare_versions(current: &str, latest: &str) -> Option<Ordering> {
    let cur = parse_version(current)?;
    let lat = parse_version(latest)?;
    let core_ord = (cur.major, cur.minor, cur.patch).cmp(&(lat.major, lat.minor, lat.patch));
    if core_ord != Ordering::Equal {
        return Some(core_ord);
    }
    Some(match (cur.pre, lat.pre) {
        (None, None) => Ordering::Equal,
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (Some(a), Some(b)) => compare_prerelease(a, b),
    })
}

#[cfg(feature = "self-update")]
fn compare_prerelease(a: &str, b: &str) -> Ordering {
    let mut a_parts = a.split('.');
    let mut b_parts = b.split('.');
    loop {
        match (a_parts.next(), b_parts.next()) {
            (Some(ap), Some(bp)) => {
                let ord = match (parse_u64_digits(ap), parse_u64_digits(bp)) {
                    (Some(an), Some(bn)) => an.cmp(&bn),
                    (Some(_), None) => Ordering::Less,
                    (None, Some(_)) => Ordering::Greater,
                    (None, None) => ap.cmp(bp),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
        }
    }
}

fn new_writer() -> BufferWriter {
    BufferWriter::stderr(if io::stderr().is_terminal() {
        ColorChoice::Always
    } else {
        ColorChoice::Never
    })
}

#[cfg(feature = "self-update")]
fn get_latest_info(writer: &BufferWriter, agent: &Agent) -> Result<String, Error> {
    #[derive(Deserialize)]
    struct Release {
        tag_name: String,
    }

    _ = write_info(writer, "fetching latest release metadata");
    let res = agent
        .get("https://api.github.com/repos/ryanfowler/metafmt/releases/latest")
        .call()?;

    let status = res.status();
    if status != 200 {
        Err(format!("fetching release metadata: received status: {status}").into())
    } else {
        let out: Release = res.into_body().read_json()?;
        Ok(out.tag_name)
    }
}

#[cfg(feature = "self-update")]
fn download_artifact(writer: &BufferWriter, agent: &Agent, tag: &str) -> Result<impl Read, Error> {
    _ = write_info(writer, &format!("downloading artifact for version: {tag}"));
    let url = format!("https://github.com/ryanfowler/metafmt/releases/download/{tag}/metafmt-{tag}-{TARGET}.tar.gz");
    let response = agent.get(&url).call()?;

    let status = response.status();
    if status != 200 {
        Err(format!("downloading artifact: received status: {status}").into())
    } else {
        Ok(response.into_body().into_reader())
    }
}

#[cfg(feature = "self-update")]
fn unpack_artifact(temp_dir: &Path, r: impl Read) -> Result<(), io::Error> {
    let gz = GzDecoder::new(r);
    let mut archive = Archive::new(gz);
    archive.unpack(temp_dir)
}

#[cfg(feature = "self-update")]
fn write_raw(writer: &BufferWriter, msg: &str) -> Result<(), Error> {
    let mut buf = writer.buffer();
    writeln!(&mut buf, "{msg}")?;
    Ok(writer.print(&buf)?)
}

#[cfg(feature = "self-update")]
fn write_info(writer: &BufferWriter, msg: &str) -> Result<(), Error> {
    let mut buf = writer.buffer();
    buf.set_color(ColorSpec::new().set_fg(Some(Color::Green)).set_bold(true))?;
    write!(buf, "info:")?;
    buf.reset()?;
    writeln!(&mut buf, " {msg}")?;
    Ok(writer.print(&buf)?)
}

fn write_error(writer: &BufferWriter, msg: &str) -> io::Result<()> {
    let mut buf = writer.buffer();
    buf.set_color(ColorSpec::new().set_fg(Some(Color::Red)).set_bold(true))?;
    write!(&mut buf, "error:")?;
    buf.reset()?;
    writeln!(&mut buf, " {msg}")?;
    writer.print(&buf)
}

/// TempDir represents a new temporary directory created with a random name.
/// Upon being dropped, the directory is removed.
#[cfg(feature = "self-update")]
struct TempDir(PathBuf);

#[cfg(feature = "self-update")]
impl TempDir {
    fn new_in(parent: &Path) -> Result<Self, io::Error> {
        let sample: String = repeat_with(fastrand::alphanumeric).take(16).collect();
        let dir = parent.join(format!(".metafmt-update-{sample}"));
        fs::create_dir(&dir)?;
        Ok(Self(dir))
    }
}

#[cfg(feature = "self-update")]
impl Drop for TempDir {
    fn drop(&mut self) {
        _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(all(test, feature = "self-update"))]
mod tests {
    use super::*;

    #[test]
    fn test_parse_version() {
        assert_eq!(
            parse_version("0.1.9"),
            Some(SemVer {
                major: 0,
                minor: 1,
                patch: 9,
                pre: None,
            })
        );
        assert_eq!(
            parse_version("v0.1.9"),
            Some(SemVer {
                major: 0,
                minor: 1,
                patch: 9,
                pre: None,
            })
        );
        assert_eq!(
            parse_version("v10.20.30"),
            Some(SemVer {
                major: 10,
                minor: 20,
                patch: 30,
                pre: None,
            })
        );
        assert_eq!(
            parse_version("0.0.0"),
            Some(SemVer {
                major: 0,
                minor: 0,
                patch: 0,
                pre: None,
            })
        );
        assert_eq!(
            parse_version("v1.2.3-beta.1+build.42"),
            Some(SemVer {
                major: 1,
                minor: 2,
                patch: 3,
                pre: Some("beta.1"),
            })
        );

        assert_eq!(parse_version(""), None);
        assert_eq!(parse_version("v"), None);
        assert_eq!(parse_version("1.2"), None);
        assert_eq!(parse_version("1.2.3.4"), None);
        assert_eq!(parse_version("1.2.a"), None);
        assert_eq!(parse_version("vv1.2.3"), None);
        assert_eq!(parse_version("+1.2.3"), None);
        assert_eq!(parse_version("1.2.3-"), None);
    }

    #[test]
    fn test_compare_versions() {
        assert_eq!(compare_versions("0.1.9", "v0.1.9"), Some(Ordering::Equal));
        assert_eq!(compare_versions("v0.1.9", "0.1.9"), Some(Ordering::Equal));

        // Numeric ordering (not lexicographic)
        assert_eq!(compare_versions("0.1.9", "v0.1.10"), Some(Ordering::Less));
        assert_eq!(
            compare_versions("0.1.10", "v0.1.9"),
            Some(Ordering::Greater)
        );
        assert_eq!(compare_versions("0.9.0", "v0.10.0"), Some(Ordering::Less));
        assert_eq!(
            compare_versions("0.10.0", "v0.9.0"),
            Some(Ordering::Greater)
        );
        assert_eq!(compare_versions("1.9.9", "v2.0.0"), Some(Ordering::Less));
        assert_eq!(compare_versions("2.0.0", "v1.9.9"), Some(Ordering::Greater));

        // Newer local/dev and pre-release builds are not downgraded
        assert_eq!(compare_versions("0.2.0", "v0.1.9"), Some(Ordering::Greater));
        assert_eq!(
            compare_versions("0.2.0-rc.1", "v0.1.9"),
            Some(Ordering::Greater)
        );
        assert_eq!(
            compare_versions("0.2.0-rc.1", "v0.2.0"),
            Some(Ordering::Less)
        );
        assert_eq!(
            compare_versions("0.2.0", "v0.2.0-rc.1"),
            Some(Ordering::Greater)
        );
        assert_eq!(
            compare_versions("0.2.0-rc.2", "v0.2.0-rc.10"),
            Some(Ordering::Less)
        );
        assert_eq!(
            compare_versions("0.2.0-alpha", "v0.2.0-alpha.1"),
            Some(Ordering::Less)
        );

        // Invalid versions return None
        assert_eq!(compare_versions("0.1.9", "nightly"), None);
        assert_eq!(compare_versions("dev", "v0.1.9"), None);
    }
}
