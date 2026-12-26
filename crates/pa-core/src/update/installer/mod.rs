// @fork-change: fork-release | MODIFY | symbols=mod | why=Carry the fork release-channel changes on the rebased base | ref=base:ed568f8de
//! The installer-takeover update funnel: `prime-agent update` and the TUI's
//! `/update` download the update channel's installer and run it — the
//! official domain endpoint or the download base's rendered installers,
//! with a recorded GitHub releases base riding the release-asset routes
//! (`latest/download/install.sh`, `download/nightly/install-beta.sh`);
//! never a GitHub raw or workflow URL. The
//! script is the single source of truth for the whole move — it resolves
//! and downloads the latest build, uninstalls the TypeScript version,
//! publishes the payload, and never touches `~/.prime/agent` (the sessions
//! and configuration the products share). The command's contract is "fetch
//! from the official source, run it". This module only fetches and execs
//! the script, then reports what landed; every install/uninstall decision
//! stays in the script the installer-takeover lane owns, so the two
//! surfaces can never drift from it.

use std::io::{Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{anyhow, Context, Result};

use super::release::update_user_agent;

/// `PRIME_AGENT_RUST_PREFIX`: the installer's own prefix knob (the launcher
/// probe reads the same value the script installs under).
pub const ENV_PREFIX: &str = "PRIME_AGENT_RUST_PREFIX";
/// `PRIME_AGENT_RUST_INSTALLER_URL`: the installer script URL override —
/// tests serve their own script, a pinned install can point elsewhere.
pub const ENV_INSTALLER_URL: &str = "PRIME_AGENT_RUST_INSTALLER_URL";
/// The installer's release-channel knob (`stable` | `beta`): the funnel
/// passes the requested channel, else the installed one.
pub const ENV_RELEASE_CHANNEL: &str = "PRIME_AGENT_RELEASE_CHANNEL";
/// The installer's download-base knob (the bucket holding the channel
/// manifests and release archives).
pub const ENV_DOWNLOAD_BASE_URL: &str = "PRIME_AGENT_DOWNLOAD_BASE_URL";
/// `install-rust.sh`'s `DOWNLOAD_BASE_URL_DEFAULT`: where the channel
/// manifests (`latest.json`, `beta.json`) are published.
pub const DEFAULT_DOWNLOAD_BASE_URL: &str = "https://pub-728493de92a943e2a9b2d17b4719f318.r2.dev";

/// The official domain's install endpoint — the stable channel's installer
/// source; never a GitHub raw or workflow URL (the override env var stays
/// for tests and pinned installs).
pub const OFFICIAL_INSTALLER_URL: &str = "https://app.primeintellect.ai/prime-agent/install.sh";
/// The stable installer's file under the download base (the R2 layout's
/// served name; a GitHub releases base serves it at the `latest/download/`
/// redirect).
pub const STABLE_INSTALLER_FILE: &str = "install.sh";
/// The nightly installer's file under the download base (the domain only
/// forwards `install.sh`, so nightly updates fetch it from the base).
pub const BETA_INSTALLER_FILE: &str = "install-beta.sh";

/// The official domain's PowerShell install endpoint — the ps1 route's
/// stable installer source, rendered to the same places the sh pair is
/// (the release pipeline renders `install.ps1` and `install-beta.ps1`
/// beside the sh pair). Windows only: the ps1 leg exists only there.
pub(crate) const OFFICIAL_PS1_INSTALLER_URL: &str =
    "https://app.primeintellect.ai/prime-agent/install.ps1";
/// The stable installer's ps1 file under the download base (the same
/// layout the sh pair rides).
pub(crate) const STABLE_PS1_INSTALLER_FILE: &str = "install.ps1";
/// The nightly installer's ps1 file under the download base.
pub(crate) const BETA_PS1_INSTALLER_FILE: &str = "install-beta.ps1";

/// `install-rust.sh` as this build shipped it. The local operations
/// (`prime-agent update --rollback` and `--archive`) run this copy: they
/// need no network, and the script matches the layout this build was
/// installed with.
const BUNDLED_INSTALLER: &str = include_str!("../../../../../install-rust.sh");

/// The payload binary's file name under `<prefix>/share/prime-agent`.
const PAYLOAD_BINARY: &str = if cfg!(windows) {
    "prime-agent.exe"
} else {
    "prime-agent"
};

/// The small-file budget for the script download (the script is a few KB;
/// a hung fetch must not hang the update).
const SCRIPT_FETCH_TIMEOUT: Duration = Duration::from_secs(30);
/// The launcher `--version` probe budget (the same bound the release
/// probe uses; a hung launcher must not hang the report).
const LAUNCHER_PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// The installer script URL for an installer channel (`stable` | `beta`):
/// `<download base>/install-beta.sh` for beta, the official domain's
/// install endpoint otherwise. `PRIME_AGENT_RUST_INSTALLER_URL` overrides
/// both — tests serve their own script, a pinned install can point
/// elsewhere.
#[must_use]
pub fn installer_script_url(channel: Option<&str>) -> String {
    if let Ok(url) = std::env::var(ENV_INSTALLER_URL) {
        if !url.trim().is_empty() {
            return url;
        }
    }
    match installer_script_route(channel, STABLE_INSTALLER_FILE, BETA_INSTALLER_FILE) {
        Some(url) => url,
        None if channel == Some("beta") => format!(
            "{}/{BETA_INSTALLER_FILE}",
            download_base_url().trim_end_matches('/')
        ),
        None => OFFICIAL_INSTALLER_URL.to_string(),
    }
}

/// The recorded download base's script route, when the base carries one:
/// a GitHub releases base serves the installers as release assets (the
/// `latest/download/` redirect for stable, the rolling `nightly` release
/// for beta — the same file names the R2 layout publishes), so an update
/// installs from its recorded source instead of silently switching back
/// to the official domain. Every other base keeps the official logic: the
/// official stable script (the base answers it through the child's env
/// steer) and the nightly file under the base. `stable_file`/`beta_file`
/// pick the pair the route spells: the sh pair for the bash legs, the ps1
/// pair for the Windows PowerShell leg (the release pipeline renders both
/// pairs to the same places).
#[must_use]
fn installer_script_route(
    channel: Option<&str>,
    stable_file: &str,
    beta_file: &str,
) -> Option<String> {
    let base = download_base_url();
    if !super::release::is_github_releases_base(&base) {
        return None;
    }
    let base = base.trim_end_matches('/');
    Some(match channel {
        Some("beta") => format!("{base}/download/nightly/{beta_file}"),
        _ => format!("{base}/latest/download/{stable_file}"),
    })
}

/// The installer script URL `prime-agent update` will fetch on this
/// machine: the trusted interpreter is resolved exactly as the run resolves
/// it, so the banner names the URL that runs instead of the sh leg's
/// (#131). `None` when no trusted interpreter exists — the run then
/// reports its own refusal, which says far more than a URL would.
#[must_use]
pub fn update_installer_url(channel: Option<&str>) -> Option<String> {
    InstallerInterpreter::trusted()
        .ok()
        .map(|interpreter| installer_url(&interpreter, channel))
}

/// The installer script URL the run under `interpreter` will actually fetch:
/// the sh pair for the bash legs, the ps1 pair for the Windows PowerShell
/// leg. The banner and the fetch share this decision, so the URL a user
/// reads is the URL that runs (#131: the banner named `install.sh` while
/// the ps1 leg fetched `install.ps1`).
#[must_use]
pub(crate) fn installer_url(interpreter: &InstallerInterpreter, channel: Option<&str>) -> String {
    match interpreter {
        InstallerInterpreter::PowerShell(_) => installer_ps1_script_url(channel),
        InstallerInterpreter::Bash(_) => installer_script_url(channel),
    }
}

/// The PowerShell leg's installer URL: the sh leg's route table spelled
/// with the ps1 file names, the same fallback shape (the official domain's
/// ps1 endpoint for stable, the nightly ps1 file under the base). The
/// `PRIME_AGENT_RUST_INSTALLER_URL` override never reaches here: the
/// interpreter decision refuses the ps1 leg while an override pins the
/// script file (a pinned sh script under PowerShell would be misparsed,
/// not refused). Ungated so the unix build's match arm stays complete —
/// the arm is unreachable there (the interpreter decision never answers
/// the PowerShell leg on unix), but it must compile.
#[must_use]
fn installer_ps1_script_url(channel: Option<&str>) -> String {
    match installer_script_route(channel, STABLE_PS1_INSTALLER_FILE, BETA_PS1_INSTALLER_FILE) {
        Some(url) => url,
        None if channel == Some("beta") => format!(
            "{}/{BETA_PS1_INSTALLER_FILE}",
            download_base_url().trim_end_matches('/')
        ),
        None => OFFICIAL_PS1_INSTALLER_URL.to_string(),
    }
}

/// The download base `--check` reads the channel manifest from: the
/// installer's own knob, else the install marker's recorded `base` line
/// (an update follows the source the install came from), else the default.
/// An explicit env override always wins — the escape hatch when the
/// recorded base is gone.
#[must_use]
pub fn download_base_url() -> String {
    if let Some(base) = std::env::var(ENV_DOWNLOAD_BASE_URL)
        .ok()
        .filter(|value| !value.trim().is_empty())
    {
        return base;
    }
    installed_base(&install_prefix()).unwrap_or_else(|| DEFAULT_DOWNLOAD_BASE_URL.to_string())
}

/// Whether this update run carries an explicit download-base override.
#[derive(Clone, Copy, PartialEq, Eq)]
enum BaseOverride {
    /// A set, non-empty `PRIME_AGENT_DOWNLOAD_BASE_URL` — the escape hatch
    /// when the recorded source is gone; the user's own choice.
    Explicit,
    /// No override: the recorded install source (or the default) rides.
    Inherited,
}

impl BaseOverride {
    /// The caller's override state, read from the environment.
    fn from_env() -> Self {
        if std::env::var(ENV_DOWNLOAD_BASE_URL).is_ok_and(|value| !value.trim().is_empty()) {
            Self::Explicit
        } else {
            Self::Inherited
        }
    }
}

/// The effective base's provenance, surfaced for the update report and the
/// adoption event.
#[derive(Clone, Copy)]
pub enum DownloadBaseSource {
    /// The explicit env override.
    Env,
    /// The install marker's recorded `base` line.
    Marker,
    /// The official bucket (no override, no recorded base).
    Default,
}

impl DownloadBaseSource {
    /// The fixed telemetry vocabulary for this provenance.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Env => "env",
            Self::Marker => "marker",
            Self::Default => "default",
        }
    }
}

/// The effective base's provenance: the explicit override, else the
/// recorded install source, else the default.
#[must_use]
pub fn download_base_source() -> DownloadBaseSource {
    if BaseOverride::from_env() == BaseOverride::Explicit {
        DownloadBaseSource::Env
    } else if installed_base(&install_prefix()).is_some() {
        DownloadBaseSource::Marker
    } else {
        DownloadBaseSource::Default
    }
}

/// The effective base's transport kind for reports and telemetry: never
/// the URL itself (a base can be a private mirror), only its shape.
#[derive(Clone, Copy)]
pub enum DownloadBaseKind {
    /// A GitHub releases base (the release-asset routes).
    GithubReleases,
    /// Plain http — only ever an explicitly consented source.
    Http,
    /// Any other https base.
    Https,
}

impl DownloadBaseKind {
    /// The fixed telemetry vocabulary for this base kind.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::GithubReleases => "github-releases",
            Self::Http => "http",
            Self::Https => "https",
        }
    }

    /// The kind of one base URL.
    #[must_use]
    pub fn of(base_url: &str) -> Self {
        if super::release::is_github_releases_base(base_url) {
            Self::GithubReleases
        } else if base_url.starts_with("http://") {
            Self::Http
        } else {
            Self::Https
        }
    }
}

/// The install prefix the launcher probe reads (`PRIME_AGENT_RUST_PREFIX`,
/// the installer's own `~/.local` default).
#[must_use]
pub fn install_prefix() -> PathBuf {
    if let Some(prefix) = std::env::var_os(ENV_PREFIX) {
        if !prefix.is_empty() {
            return PathBuf::from(prefix);
        }
    }
    if let Some(prefix) = running_installer_prefix() {
        return prefix;
    }
    pa_types::platform::home_dir()
        .unwrap_or_default()
        .join(".local")
}

/// The target triple for one platform pair (`std::env::consts`' vocabulary:
/// the installer's own `uname -s`/`-m` mapping over the same four targets).
#[must_use]
pub fn target_for(os: &str, arch: &str) -> Option<&'static str> {
    match (os, arch) {
        ("macos", "aarch64") => Some("aarch64-apple-darwin"),
        ("macos", "x86_64") => Some("x86_64-apple-darwin"),
        ("linux", "x86_64") => Some("x86_64-unknown-linux-gnu"),
        ("linux", "aarch64") => Some("aarch64-unknown-linux-gnu"),
        ("windows", "x86_64") => Some("x86_64-pc-windows-msvc"),
        _ => None,
    }
}

/// The target triple this machine's update would install.
///
/// # Errors
/// Returns an error naming the machine when no continuous build is published for its platform.
pub fn current_target() -> Result<&'static str> {
    target_for(std::env::consts::OS, std::env::consts::ARCH).ok_or_else(|| {
        anyhow!(
            "{}",
            no_build_message(std::env::consts::OS, std::env::consts::ARCH)
        )
    })
}

/// The refusal `--check` prints for one platform pair: the machine plus the
/// full published matrix, so an unsupported machine sees exactly what the
/// channel builds (the same message install-rust.sh's uname arm dies with).
#[must_use]
pub fn no_build_message(os: &str, arch: &str) -> String {
    format!(
        "no rust build is published for {os} {arch} (the release channel \
         builds aarch64-apple-darwin, x86_64-apple-darwin, \
         aarch64-unknown-linux-gnu, x86_64-unknown-linux-gnu, and \
         x86_64-pc-windows-msvc)"
    )
}

/// The commit a running version's `-continuous.<sha>` stamp names — the
/// identity `--check` compares against the latest run's `head_sha`.
#[must_use]
pub fn running_commit(version: &str) -> Option<&str> {
    let (_, commit) = version.trim().rsplit_once("-continuous.")?;
    let hex =
        (7..=40).contains(&commit.len()) && commit.bytes().all(|byte| byte.is_ascii_hexdigit());
    hex.then_some(commit)
}

/// Where the installer's output goes while it runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallerOutput {
    /// The CLI's run: the installer's own progress streams to the user's terminal.
    Inherit,
    /// The TUI's run: the output is captured (the live frame stays intact)
    /// and the failure tail becomes the message; the run is detached from
    /// the terminal (it can never prompt).
    Capture,
}

/// What a completed installer run landed: the new build's version line, when the probe found one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub version: Option<String>,
}

/// Why an update run failed: the actionable message the surfaces print
/// (the CLI as its `Error:` line, the TUI as the error row).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateFailure {
    pub message: String,
}

/// Run the takeover update with the environment's knobs (the install
/// prefix and the channel's script URL): the composition root's entry.
/// `channel` is the requested release channel (`stable` | `beta`); `None`
/// keeps the installed one.
///
/// # Errors
/// Returns the failure message for every non-installing outcome (see
/// [`run_installer_from`]).
pub async fn run_installer(
    channel: Option<&'static str>,
    output: InstallerOutput,
) -> std::result::Result<Installed, UpdateFailure> {
    let prefix = install_prefix();
    let channel = channel.or_else(|| installed_channel(&prefix));
    // The base this run installs from, remembered across the script's
    // publish: the official stable script's v1 marker would otherwise
    // erase it (see [`re_record_base`]).
    let installed_from = std::env::var(ENV_DOWNLOAD_BASE_URL)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| installed_base(&prefix));
    // The interpreter is resolved BEFORE the fetch: the script file the
    // URL serves must match the interpreter's invocation form (the sh
    // scripts ride stdin, the ps1 script rides -File). Git Bash keeps the
    // sh route (an sh-installed machine runs the same script it was
    // installed with); no trusted Git Bash takes the system PowerShell
    // and the ps1 route (#41).
    let interpreter = InstallerInterpreter::trusted()?;
    let url = installer_url(&interpreter, channel);
    let result = run_installer_from(&url, &interpreter, &prefix, channel, output).await;
    if result.is_ok() {
        if let Some(base) = &installed_from {
            re_record_base(&prefix, base);
        }
    }
    result
}

/// Re-record the download base this funnel just installed from, into the
/// marker the installer script wrote: the official stable script still
/// writes a v1 marker (no `base` line), so without this a mirror-base
/// install loses its recorded source to the FIRST successful update —
/// the exact silent reversion issue #17 opens with. A script that already
/// writes the base itself (this fork's scripts) passes through untouched,
/// and an encoded (ps1-written) marker is left alone — appending ASCII to
/// UTF-16 would corrupt it, and this funnel's scripts never write one.
fn re_record_base(prefix: &Path, base: &str) {
    use std::fmt::Write as _;
    let path = prefix.join("share/prime-agent/.prime-agent-install");
    let Ok(bytes) = std::fs::read(&path) else {
        return;
    };
    if bytes.contains(&0) || bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return;
    }
    let Ok(mut marker) = String::from_utf8(bytes) else {
        return;
    };
    if marker.lines().any(|line| line.trim().starts_with("base ")) {
        return;
    }
    if !marker.ends_with('\n') {
        marker.push('\n');
    }
    let _ = writeln!(marker, "base {base}");
    if base.starts_with("http://") {
        let _ = writeln!(marker, "allow-http 1");
    }
    // The install already succeeded; a failed provenance patch must never
    // turn it into a reported failure, so the write error is dropped by
    // design (the next run re-records).
    let _ = std::fs::write(&path, marker);
}

/// Run the takeover update from one explicit script URL and install
/// prefix: platform preflight, fetch the branch's installer script, and
/// exec it with the environment passed through (the installer's own
/// `PRIME_AGENT_RUST_*` knobs ride the process environment; the script
/// owns download, the TypeScript uninstall, the publish, and the
/// `~/.prime/agent` preserve). On success the
/// launcher's `--version` answers the new version; on failure the
/// previous install is kept (the script's own rollback covers a
/// mid-publish crash).
///
/// # Errors
/// Returns the failure message for every non-installing outcome.
pub(crate) async fn run_installer_from(
    url: &str,
    interpreter: &InstallerInterpreter,
    prefix: &Path,
    channel: Option<&'static str>,
    output: InstallerOutput,
) -> std::result::Result<Installed, UpdateFailure> {
    current_target().map_err(|error| UpdateFailure {
        message: format!("{error:#}"),
    })?;
    let (script, handle) = fetch_script(url, interpreter.script_extension())
        .await
        .map_err(|error| {
        let mut failure = UpdateFailure {
            message: format!("could not download the installer from {url}: {error:#}"),
        };
        // A release-asset route serves the installer the release pipeline
        // renders: stable rides the `latest/download/` redirect, beta the
        // rolling `nightly` release — route misses carry the rerun source
        // and the override knob the old refusal gate named (the beta route
        // 404s until the first nightly release exists).
        if url.contains("/latest/download/") || url.contains("/download/nightly/") {
            failure.message.push_str(
                "; the recorded release base serves the rendered installer pair itself (stable at the release's `latest/download/` assets, beta at the rolling `nightly` release) — rerun the installer from that source, or set PRIME_AGENT_DOWNLOAD_BASE_URL to override",
            );
        }
        failure
    })?;
    let result = execute_script(&script, &handle, &[], prefix, channel, output, interpreter).await;
    let _ = std::fs::remove_file(&script);
    result?;
    let version = launcher_version(prefix).await;
    Ok(Installed { version })
}

/// Run the bundled `install-rust.sh` with `args` (`--rollback`, or `--archive
/// <path>`) against the install under `prefix`. On success the version is
/// the one the published payload's install marker records — except on the
/// Windows payload handoff, where the caller IS the locked payload: the
/// child is spawned detached and no version is read (the installer's own
/// streamed output carries the outcome).
///
/// # Errors
/// Returns the failure message when the script cannot be written or run,
/// or exits nonzero (its own message already streamed to the terminal).
pub async fn run_bundled_installer(
    prefix: &Path,
    args: &[&std::ffi::OsStr],
) -> std::result::Result<Installed, UpdateFailure> {
    // The local modes run under the sh interpreter or not at all: the
    // bundled installer is the sh script, resolved before the write (the
    // script file's name rides the interpreter's form). On unix this is
    // /bin/sh — the interpreter [`InstallerInterpreter::trusted`]
    // resolves there too.
    let interpreter = InstallerInterpreter::trusted_sh()?;
    // `mut` serves the Windows handoff's post-pre-flight rewind; the
    // unix path only ever borrows the handle.
    #[cfg_attr(not(windows), allow(unused_mut))]
    let (script, mut handle) =
        write_script(BUNDLED_INSTALLER.as_bytes(), interpreter.script_extension()).map_err(
            |error| UpdateFailure {
                message: format!("could not write the bundled installer: {error:#}"),
            },
        )?;
    #[cfg(windows)]
    if caller_owns_payload(prefix) {
        // THE HANDOFF (Windows rename rule): this process's image sits inside
        // <prefix>/share/prime-agent and Windows refuses to rename a directory
        // that contains a running image, so the script's publish step can only
        // succeed after this process exits. The child is spawned without
        // waiting and inherits the terminal, so the installer's own steps and
        // error messages still print there. The script rides the child's stdin
        // (`bash -s --`, the curl|sh one-liner's own invocation form), so the
        // temp file's name is removed the moment the child holds its handle —
        // nothing of this run outlives the process, not even on a failed
        // spawn (std opens with FILE_SHARE_DELETE; a failure leaves nobody
        // reading and the removal is the same). The caller returns
        // immediately; the outcome rides the installer's own output.
        // The local-mode pre-flight (the exact-equivalence source): the
        // rollback's generations record rides the script's OWN prefix
        // spelling (cygpath + physical_path), and the archive's checks
        // (name, tar, payload, the version the packaged package.json
        // reports) are the script's staged run's own — no native mirror
        // can answer either faithfully, so the script itself answers, in
        // its PRIME_AGENT_ROLLBACK_CHECK / PRIME_AGENT_ARCHIVE_CHECK
        // modes, synchronously. Neither mode claims the lock or renames
        // the live tree (the rollback check only reads; the archive
        // check's extraction rides a temporary stage swept on its own
        // exit), so waiting never fights this process's locked image,
        // and the refusal they print is the one the handed-off run
        // would die with — the caller exits with the real status, and
        // only the publication itself stays async (the platform-
        // inherent residue).
        if let Err(error) = local_mode_preflight(&handle, prefix, args).await {
            let _ = std::fs::remove_file(&script);
            return Err(error);
        }
        // The pre-flight child read the script to EOF through its own
        // descriptor — a clone shares this handle's file position, so the
        // real child must start from the first byte again.
        handle.seek(SeekFrom::Start(0)).map_err(|error| {
            let _ = std::fs::remove_file(&script);
            UpdateFailure {
                message: format!("could not run the installer: {error}"),
            }
        })?;
        let mut command = installer_child(
            &interpreter,
            prefix,
            None,
            pa_types::platform::agent_dir().as_deref(),
        )
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&script);
        })?;
        command
            .arg("-s")
            .arg("--")
            .args(args)
            .stdin(std::process::Stdio::from(handle));
        // THE PROCESS-CONTROL WALL (the in-house detached-spawn wrapper:
        // CREATE_NEW_PROCESS_GROUP | DETACHED_PROCESS | CREATE_NO_WINDOW,
        // the product's own detached-survives-parent mapping): a console-
        // attached child dies with the caller's terminal close (the
        // CTRL_CLOSE broadcast) — mid-publish, exactly when the handoff
        // exists to let it finish — and Ctrl+C at the caller's terminal
        // must not reach the installer either. The inherited stdio
        // handles keep the installer's own steps printing to the
        // caller's window for as long as that window lives.
        crate::platform::process::set_new_process_group(command.as_std_mut());
        // THE PARENT EXIT: the payload unlock this whole handoff exists
        // for happens only when THIS process dies — the child gets the
        // pid and the script's head waits for it (bounded) before any
        // step touches the payload, so the release-before-publish
        // ordering is explicit instead of a spawn-timing coincidence.
        command.env(
            "PRIME_AGENT_INSTALLER_PARENT_PID",
            std::process::id().to_string(),
        );
        let spawned = command.spawn();
        let _ = std::fs::remove_file(&script);
        spawned.map_err(|error| UpdateFailure {
            message: format!("could not run the installer: {error}"),
        })?;
        return Ok(Installed { version: None });
    }
    let result = execute_script(
        &script,
        &handle,
        args,
        prefix,
        None,
        InstallerOutput::Inherit,
        &interpreter,
    )
    .await;
    let _ = std::fs::remove_file(&script);
    result?;
    Ok(Installed {
        version: installed_version(prefix),
    })
}

/// The install prefix of an installer-owned binary: `exe` is
/// `<prefix>/share/prime-agent/prime-agent` (`prime-agent.exe` on Windows)
/// and that payload carries the installer's marker. `None` for any other
/// binary (a managed release, a development build).
#[must_use]
fn installer_prefix_of(exe: &Path) -> Option<PathBuf> {
    let payload = exe.parent()?;
    let share = payload.parent()?;
    let owned = exe.file_name()? == PAYLOAD_BINARY
        && payload.file_name()? == "prime-agent"
        && share.file_name()? == "share";
    let prefix = share.parent()?;
    (owned && installed_channel(prefix).is_some()).then(|| prefix.to_path_buf())
}

/// The install prefix of the running binary when the installer owns it
/// (`<prefix>/share/prime-agent/prime-agent` in a marked payload).
#[must_use]
pub fn running_installer_prefix() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    // Windows answers the module path already absolute; its canonical form
    // is the \\?\ verbatim spelling, which the installer cannot take as a
    // prefix.
    #[cfg(not(windows))]
    let exe = exe.canonicalize().ok()?;
    installer_prefix_of(&exe)
}

/// True when this process's own image is the payload binary of `prefix`
/// (`<prefix>/share/prime-agent/prime-agent.exe` with the install marker):
/// the Windows rename rule — a running image locks its directory, so an
/// installer child can only publish this payload after this process exits.
/// On unix a rename never fights a running image, so the answer is false.
#[must_use]
pub fn caller_owns_payload(prefix: &Path) -> bool {
    #[cfg(not(windows))]
    {
        let _ = prefix;
        false
    }
    #[cfg(windows)]
    {
        // The same helper the CLI read its prefix from: both sides then
        // spell the path identically (canonicalizing here would answer
        // the \\?\ verbatim form the prefix never equals).
        running_installer_prefix().is_some_and(|self_prefix| self_prefix == prefix)
    }
}

/// The synchronous local-mode pre-flight for the Windows handoff: run the
/// bundled installer ITSELF in its check mode — `PRIME_AGENT_ROLLBACK_CHECK`
/// or `PRIME_AGENT_ARCHIVE_CHECK` by the requested mode — and fail with the
/// script's own refusal when the operation cannot run. Neither mode ever
/// claims the publication lock or renames the live tree — the rollback
/// check only reads, and the archive check's extraction lives in a
/// temporary stage swept on its own exit — so waiting never fights the
/// locked image; and the answer is the script's OWN scan, the exact
/// equivalence the caller's exit code needs (once handed off, the
/// outcome can no longer be this process's exit status).
///
/// # Errors
/// Returns the pre-flight's captured refusal tail or the spawn failure.
#[cfg(windows)]
async fn local_mode_preflight(
    script: &std::fs::File,
    prefix: &Path,
    args: &[&std::ffi::OsStr],
) -> std::result::Result<(), UpdateFailure> {
    let interpreter = InstallerInterpreter::trusted_bash()?;
    let mut command = installer_child(
        &interpreter,
        prefix,
        None,
        pa_types::platform::agent_dir().as_deref(),
    )?;
    command
        .arg("-s")
        .arg("--")
        .args(args)
        .stdin(std::process::Stdio::from(script.try_clone().map_err(
            |error| UpdateFailure {
                message: format!("could not run the installer: {error}"),
            },
        )?));
    if args.first().copied() == Some(std::ffi::OsStr::new("--rollback")) {
        command.env("PRIME_AGENT_ROLLBACK_CHECK", "1");
    } else {
        command.env("PRIME_AGENT_ARCHIVE_CHECK", "1");
    }
    let output = command.output().await.map_err(|error| UpdateFailure {
        message: format!("could not run the installer: {error}"),
    })?;
    if output.status.success() {
        return Ok(());
    }
    let refusal =
        output_tail(&output).unwrap_or_else(|| "the installer refused the request".to_string());
    Err(UpdateFailure { message: refusal })
}

/// Flatten an install marker's ps1-era encodings to plain bytes: strip a
/// leading UTF-8 or UTF-16 BOM, then drop the NULs (UTF-16's interleave;
/// this script's own ASCII markers contain none). UTF-16BE text loses its
/// byte pairing, but the marker content is ASCII, so both UTF-16 orders
/// read back as the same ASCII bytes.
fn normalize_marker_bytes(bytes: &[u8]) -> std::borrow::Cow<'_, [u8]> {
    let bytes = match bytes {
        [0xEF, 0xBB, 0xBF, rest @ ..] | [0xFF, 0xFE, rest @ ..] | [0xFE, 0xFF, rest @ ..] => rest,
        _ => bytes,
    };
    if bytes.contains(&0) {
        std::borrow::Cow::Owned(
            bytes
                .iter()
                .copied()
                .filter(|byte| *byte != 0)
                .collect::<Vec<u8>>(),
        )
    } else {
        std::borrow::Cow::Borrowed(bytes)
    }
}

/// The installed payload's version, read from the install marker's
/// "version <v>" line — through the same encoding normalization as
/// [`installed_channel`]: a ps1-written marker can be UTF-16 or
/// BOM-prefixed, and the version line of an encoded marker must read too.
fn installed_version(prefix: &Path) -> Option<String> {
    let bytes = std::fs::read(prefix.join("share/prime-agent/.prime-agent-install")).ok()?;
    let normalized = normalize_marker_bytes(&bytes).into_owned();
    let marker = String::from_utf8_lossy(&normalized);
    let version = marker.lines().nth(1)?.strip_prefix("version ")?.trim();
    (!version.is_empty()).then(|| version.to_string())
}

/// The installed payload's download base, read from the install marker's
/// "base <url>" line (the installer records the base it resolved — the env
/// override or its own default — so updates can follow the install source
/// instead of silently switching to the official bucket). `None` when the
/// marker is absent, predates the line, or fails the same ownership gate
/// as [`installed_channel`]: a foreign marker must never steer the update
/// onto an attacker's download base. The value must carry an http(s)
/// scheme — anything else is a corrupt marker, not a base.
#[must_use]
pub fn installed_base(prefix: &Path) -> Option<String> {
    let bytes = std::fs::read(prefix.join("share/prime-agent/.prime-agent-install")).ok()?;
    let bytes = normalize_marker_bytes(&bytes);
    let marker = String::from_utf8_lossy(&bytes);
    // The same ownership proof as the channel read: a foreign marker never
    // steers the update onto an attacker's download base.
    installed_channel(prefix)?;
    let base = marker
        .lines()
        .find_map(|line| line.trim().strip_prefix("base "))?
        .trim();
    (base.starts_with("https://") || base.starts_with("http://")).then(|| base.to_string())
}

/// The installed payload's channel, read from the install marker (the
/// installer's own `.prime-agent-install` under the prefix's share dir;
/// its first line is "channel <name>"). `None` when the marker is absent
/// (a pre-marker install or a foreign tree) or carries no known channel —
/// the update then rides the fetched script's own default.
#[must_use]
pub fn installed_channel(prefix: &Path) -> Option<&'static str> {
    // The marker read mirrors install-rust.sh's marker_text: install.ps1's
    // Set-Content follows $PSDefaultParameterValues['*:Encoding'], so a
    // ps1-published live marker can be UTF-16 (NUL-interleaved, and its
    // BOM is not valid UTF-8, failing the whole read) or BOM-prefixed.
    // Flattening the NULs and stripping a leading BOM keeps the exact
    // prefix check working for this script's own ASCII writes and for the
    // ps1-written ones alike (a plain marker passes through untouched).
    let bytes = std::fs::read(prefix.join("share/prime-agent/.prime-agent-install")).ok()?;
    let bytes = normalize_marker_bytes(&bytes);
    let marker = String::from_utf8_lossy(&bytes);
    // The marker's first line must be the installer's OWN write shape —
    // "install-rust.sh channel <name>" — the exact prefix is the ownership
    // proof, so a foreign marker never steers the update onto a channel.
    let channel = marker
        .lines()
        .next()?
        .trim()
        .strip_prefix("install-rust.sh channel ")?
        .trim();
    match channel {
        "stable" => Some("stable"),
        "beta" => Some("beta"),
        _ => None,
    }
}

/// Fetch the installer script into a per-run temp file (the small-file
/// budget; the file is the exact bytes the branch serves) — the path with
/// the held handle [`write_script`] created it through.
///
/// # Errors
/// Returns an error when the request fails, answers a non-success status,
/// or the body cannot be read or written.
async fn fetch_script(url: &str, extension: &str) -> Result<(PathBuf, std::fs::File)> {
    // The script runs with this user's credentials: a plaintext fetch would
    // hand the run to anyone on the path.
    anyhow::ensure!(
        super::is_secure_update_url(url),
        "{}",
        super::INSECURE_UPDATE_URL_MESSAGE
    );
    let response = super::update_client()
        .get(url)
        .header("User-Agent", update_user_agent(env!("CARGO_PKG_VERSION")))
        .timeout(SCRIPT_FETCH_TIMEOUT)
        .send()
        .await
        .with_context(|| format!("request {url}"))?;
    let status = response.status();
    let bytes = response
        .bytes()
        .await
        .with_context(|| "read the installer script")?;
    if !status.is_success() {
        anyhow::bail!("download {url} returned {status}");
    }
    if bytes.is_empty() {
        anyhow::bail!("the installer script at {url} was empty");
    }
    write_script(&bytes, extension)
}
/// Write installer script bytes to a per-run temp file, created fresh
/// under an unguessable name and returned together with the OPEN HANDLE
/// the bytes were written through. The temp directory is writable by
/// every process of this user (and, under a permissive umask, by every
/// local user), so a script the child later re-opens BY NAME could be
/// swapped between this write and the run — executing the swap with the
/// credentials this funnel is hardened to guard. The stdin legs are
/// therefore given the handle only (as their stdin, the `curl|sh`
/// one-liner's own invocation form): the bytes that run are the bytes
/// written here, and the name only serves the post-run cleanup. The
/// PowerShell leg re-opens the file BY NAME (`-File`, the invocation
/// whose trust-domain difference [`InstallerInterpreter::invocation`]
/// argues): on Windows the temp directory is user-scoped — the same
/// trust domain as this process — and the unix shared-temp swap hazard
/// does not exist there.
///
/// Windows hands out a READ-ONLY handle: PowerShell's `-File` open shares
/// read only, so any live handle carrying write access makes it fail the
/// open with `ERROR_SHARING_VIOLATION` — reported as a missing file, exit
/// 1, installer never run (issue #131). The unix build keeps the writable
/// handle it has always handed out; both legs read the same bytes.
fn write_script(bytes: &[u8], extension: &str) -> Result<(PathBuf, std::fs::File)> {
    let script = std::env::temp_dir().join(format!(
        "prime-agent-update-{}.{}",
        uuid::Uuid::now_v7().simple(),
        extension
    ));
    let mut options = std::fs::OpenOptions::new();
    options.create_new(true).read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        // Owner-only: the default umask would leave the shared temp
        // directory's other users a write window into the file the
        // child is about to run.
        options.mode(0o600);
    }
    let mut script_file = options
        .open(&script)
        .with_context(|| format!("create {}", script.display()))?;
    script_file
        .write_all(bytes)
        .with_context(|| format!("write {}", script.display()))?;
    // Every consumer hands a clone of this handle to the child as its
    // stdin, and a clone shares the file position: start them all from
    // the first byte.
    script_file
        .seek(SeekFrom::Start(0))
        .with_context(|| format!("rewind {}", script.display()))?;
    // Windows: PowerShell's `-File` re-opens this file by name and shares
    // read only, so the child gets a read-only handle (issue #131). The
    // writer is dropped first — Windows admits a restrictive share mask only
    // once no live handle holds write access — and that ordering costs
    // nothing here: the Windows temp directory is this user's own trust
    // domain, so the by-name swap the write-then-hold order guards against
    // is out of scope on that platform (see the doc comment above).
    #[cfg(windows)]
    let script_file =
        std::fs::File::open(&script).with_context(|| format!("reopen {}", script.display()))?;
    Ok((script, script_file))
}

mod interpreter;

use interpreter::{execute_script, launcher_version, InstallerInterpreter};
#[cfg(windows)]
use interpreter::{installer_child, output_tail};

#[cfg(test)]
mod tests;
