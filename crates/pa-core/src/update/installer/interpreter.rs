// @fork-change: fork-release | MODIFY | symbols=interpreter | why=Carry the fork release-channel changes on the rebased base | ref=base:ed568f8de
use std::path::{Path, PathBuf};

#[cfg(windows)]
use super::ENV_INSTALLER_URL;
use super::{
    installed_base, installed_channel, running_commit, BaseOverride, InstallerOutput,
    UpdateFailure, ENV_DOWNLOAD_BASE_URL, ENV_PREFIX, ENV_RELEASE_CHANNEL, LAUNCHER_PROBE_TIMEOUT,
};

/// The trusted interpreter the funnel's child runs under, resolved before
/// the fetch: the script file the URL serves must match the interpreter's
/// invocation form (the sh scripts ride the child's stdin, the ps1 script
/// rides `-File`).
#[derive(Debug)]
pub(crate) enum InstallerInterpreter {
    /// The interpreter the sh legs run under: the absolute /bin/sh on
    /// unix (the `curl|sh` one-liner's own), Git Bash at a trusted root
    /// on Windows (hardcoded install-dir literals, never PATH).
    Bash(std::path::PathBuf),
    /// The system Windows PowerShell at its fixed install path: the ps1
    /// leg's only permitted interpreter — never `pwsh` and never the
    /// PowerShell 7 install dir (a PATH lookup); System32 is a fixed
    /// path. Constructed on Windows only; the unix build keeps the
    /// variant so the child-form match in [`Self::invocation`] stays
    /// shared.
    #[cfg_attr(not(windows), allow(dead_code))]
    PowerShell(std::path::PathBuf),
}

impl InstallerInterpreter {
    /// The interpreter's program path: the sh legs' `/bin/sh` on unix,
    /// the resolved executable on Windows.
    fn program(&self) -> &std::path::Path {
        match self {
            Self::Bash(shell) | Self::PowerShell(shell) => shell.as_path(),
        }
    }

    /// The script file extension the interpreter's invocation form
    /// serves: the stdin legs run the sh pair, the PowerShell leg the
    /// ps1 pair.
    pub(super) fn script_extension(&self) -> &'static str {
        match self {
            Self::PowerShell(_) => "ps1",
            Self::Bash(_) => "sh",
        }
    }

    /// Complete `command` for this interpreter's invocation form: the
    /// stdin legs run `-s --` with the script riding the child's stdin
    /// from the handle [`write_script`] returned; the PowerShell leg
    /// runs `-File <script>`, and the by-name open rides the user-scoped
    /// Windows temp directory (the same trust domain as this process; the
    /// unix shared-temp swap hazard does not exist) with an unguessable
    /// name. The file form is the installer's only faithful one: `-Command
    /// -` reads stdin a LINE at a time, so the installer's functions, here-
    /// strings and loops silently do nothing (measured: a multi-line probe
    /// exited 0 with no output). It does carry `exit N` to the exit code,
    /// which is the one claim the earlier comment here got wrong.
    pub(super) fn invocation(
        &self,
        command: &mut tokio::process::Command,
        script_path: &Path,
        script: &std::fs::File,
        args: &[&std::ffi::OsStr],
    ) -> std::result::Result<(), UpdateFailure> {
        match self {
            Self::PowerShell(_) => {
                command
                    .arg("-NoProfile")
                    .arg("-NonInteractive")
                    .arg("-ExecutionPolicy")
                    .arg("Bypass")
                    .arg("-File")
                    .arg(script_path)
                    .args(args);
                Ok(())
            }
            Self::Bash(_) => {
                let stdin = std::process::Stdio::from(script.try_clone().map_err(|error| {
                    UpdateFailure {
                        message: format!("could not run the installer: {error}"),
                    }
                })?);
                command.arg("-s").arg("--").args(args).stdin(stdin);
                Ok(())
            }
        }
    }

    /// The system Windows PowerShell at its fixed install path:
    /// `%WINDIR%\System32\WindowsPowerShell\v1.0\powershell.exe` — a
    /// hardcoded system location satisfying the funnel's never-PATH trust
    /// rule (the same standard the bash roots and /bin/sh follow).
    #[cfg(windows)]
    pub(super) fn system_power_shell(windir: Option<&std::ffi::OsStr>) -> Option<Self> {
        let windir = windir?;
        let powershell = std::path::PathBuf::from(windir)
            .join("System32")
            .join("WindowsPowerShell")
            .join("v1.0")
            .join("powershell.exe");
        powershell.is_file().then_some(Self::PowerShell(powershell))
    }

    /// The trusted Git Bash root, when the machine has one (the ps1
    /// leg's predecessor in the network decision and the local modes'
    /// only interpreter — the bundled installer is the sh script, and
    /// the ps1 script has no local-mode equivalent).
    ///
    /// # Errors
    /// Returns the failure when no trusted Git Bash root exists.
    #[cfg(windows)]
    pub(super) fn trusted_bash() -> std::result::Result<Self, UpdateFailure> {
        crate::platform::shell::default_kernel_bash_shell()
            .map(|shell| Self::Bash(std::path::PathBuf::from(shell)))
            .ok_or_else(|| UpdateFailure {
                // No shellPath guidance here: the funnel, like its unix
                // side (the hardcoded /bin/sh), resolves only the trusted
                // roots - the settings key serves the kernel shell, not
                // this privileged execution (the promise would lie).
                message: NO_TRUSTED_BASH_MESSAGE.to_string(),
            })
    }

    /// The trusted interpreter for the LOCAL modes (`--rollback`,
    /// `--archive`): /bin/sh on unix, Git Bash at a trusted root on
    /// Windows — the bundled installer is the sh script, and the ps1
    /// script has no local-mode equivalent (no rollback/archive
    /// switches): these modes run under sh or not at all.
    ///
    /// # Errors
    /// Returns the failure when no trusted sh interpreter exists.
    pub(super) fn trusted_sh() -> std::result::Result<Self, UpdateFailure> {
        // The cfg-divergent arms bind a RESULT (never `return Ok(..)`: the
        // unix build's single arm would trip needless_return and, with the
        // shared Result signature, unnecessary_wraps).
        #[cfg(not(windows))]
        let interpreter = Ok(Self::Bash(PathBuf::from("/bin/sh")));
        #[cfg(windows)]
        let interpreter = Self::trusted_bash();
        interpreter
    }

    /// The trusted interpreter for the NETWORK update: /bin/sh on unix;
    /// on Windows Git Bash at a trusted root first (an sh-installed
    /// machine keeps running the sh script), then the system Windows
    /// PowerShell and the ps1 route — hardcoded install-dir literals,
    /// never PATH and never `where bash.exe`/`pwsh` (the
    /// `get_shell_config` fallback that serves the kernel shell would let
    /// a repo-controlled `PATH` place the interpreter that receives the
    /// inherited `GITHUB_TOKEN`; the funnel must not use it).
    ///
    /// # Errors
    /// Returns the failure when neither leg exists.
    pub(super) fn trusted() -> std::result::Result<Self, UpdateFailure> {
        // The same binding pattern [`Self::trusted_sh`] explains. On unix
        // this is the absolute /bin/sh — never PATH-resolved, so a
        // poisoned PATH cannot substitute the interpreter that runs the
        // installer with the inherited credentials.
        #[cfg(not(windows))]
        let interpreter = Ok(Self::Bash(PathBuf::from("/bin/sh")));
        #[cfg(windows)]
        let interpreter = InterpreterCandidates {
            bash: crate::platform::shell::default_kernel_bash_shell()
                .map(std::path::PathBuf::from)
                .as_deref(),
            installer_url_override: std::env::var(ENV_INSTALLER_URL)
                .is_ok_and(|url| !url.trim().is_empty()),
            windir: std::env::var_os("WINDIR")
                .filter(|value| !value.is_empty())
                .as_deref(),
        }
        .trusted();
        interpreter
    }
}

/// The network update's interpreter decision over its raw candidate
/// inputs (the machine's bash probe, the override knob, the system
/// drive root): a named-field seam so the decision matrix is testable
/// without a machine's actual install layout.
#[cfg(windows)]
pub(super) struct InterpreterCandidates<'a> {
    /// The trusted Git Bash root, when the machine has one.
    pub(super) bash: Option<&'a std::path::Path>,
    /// `PRIME_AGENT_RUST_INSTALLER_URL` is set: it pins the script file
    /// itself, which runs under the bash leg or not at all (see
    /// [`installer_ps1_script_url`]).
    pub(super) installer_url_override: bool,
    /// The `%WINDIR%` value, when set and non-empty (the PowerShell
    /// leg's fixed path rides it).
    pub(super) windir: Option<&'a std::ffi::OsStr>,
}

/// The installer child's working directory: a private, persistent,
/// user-owned directory under the agent state dir.
///
/// Never the caller's cwd (an untrusted repository checkout can plant
/// the modules and config a child would execute), never the shared temp
/// directory (writable by every local user, and a hostile `TMPDIR` can
/// aim it anywhere), never the home directory itself (commonly
/// world-traversable, and a relative or absent `HOME` must not resolve
/// against the caller's cwd), and never a directory this run deletes:
/// the installer child spawns and waits on the restart CLI
/// (`update_flow/daemon_restart.rs`) from this cwd, so a swept per-run
/// directory would pull the ground out from under the still-running
/// child (the successor supervisor deliberately does not inherit this
/// cwd; it boots from the home directory). `<agent-dir>/update-cwd` is
/// created `0700` (best effort on existing directories), refuses a
/// symlinked or non-directory leaf before restricting anything, resolves
/// to its canonical path, and is never removed.
pub(super) fn installer_child_cwd(
    agent_dir: Option<&Path>,
) -> std::result::Result<PathBuf, UpdateFailure> {
    let failure = |message: String| UpdateFailure {
        message: format!("could not resolve a private installer working directory: {message}"),
    };
    let Some(agent_dir) = agent_dir else {
        return Err(failure(
            "no agent state directory resolves (no home directory)".to_string(),
        ));
    };
    if !agent_dir.is_absolute() {
        return Err(failure(format!(
            "the agent state directory {} is not absolute",
            agent_dir.display()
        )));
    }
    let cwd = agent_dir.join("update-cwd");
    // Record only the product's own directories (`agent_dir` and its
    // `~/.prime`-shaped parent) when this call creates them so they are
    // tightened best-effort without touching missing prefixes above them.
    let mut created: Vec<PathBuf> = Vec::new();
    if let Some(agent_parent) = agent_dir.parent() {
        for candidate in [Some(agent_dir), Some(agent_parent)] {
            let Some(candidate) = candidate else { continue };
            if std::fs::symlink_metadata(candidate).is_err() {
                created.push(candidate.to_path_buf());
            }
        }
    }
    // Reject a non-directory leaf BEFORE creating or restricting
    // anything: `create_dir_all` and `restrict_dir` both follow symlinks,
    // so an `update-cwd` symlink standing in for a directory would have
    // its TARGET chmod'd to 0700 (stripping other users' access) before
    // the symlink check refused it.
    match std::fs::symlink_metadata(&cwd) {
        Ok(metadata) if !metadata.is_dir() => {
            return Err(failure(format!(
                "{} exists and is not a directory",
                cwd.display()
            )));
        }
        Ok(_) => {}
        Err(_) => {
            if let Err(error) = std::fs::create_dir_all(&cwd) {
                return Err(failure(format!(
                    "could not create {}: {error}",
                    cwd.display()
                )));
            }
        }
    }
    for path in &created {
        // Only a real directory is tightened: `restrict_dir` follows
        // symlinks, and nothing but the directory this call just created
        // may be chmod'd.
        if std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir()) {
            let _ = crate::platform::perms::restrict_dir(path);
        }
    }
    // Tighten a pre-existing agent dir only when it is a real directory,
    // never through a symlink.
    if std::fs::symlink_metadata(agent_dir).is_ok_and(|metadata| metadata.is_dir()) {
        let _ = crate::platform::perms::restrict_dir(agent_dir);
    }
    let _ = crate::platform::perms::restrict_dir(&cwd);
    std::fs::canonicalize(&cwd)
        .map_err(|error| failure(format!("could not resolve {}: {error}", cwd.display())))
}

#[cfg(windows)]
impl InterpreterCandidates<'_> {
    pub(super) fn trusted(&self) -> std::result::Result<InstallerInterpreter, UpdateFailure> {
        if let Some(bash) = self.bash {
            return Ok(InstallerInterpreter::Bash(bash.to_path_buf()));
        }
        if self.installer_url_override {
            return Err(UpdateFailure {
                message: NO_TRUSTED_BASH_MESSAGE.to_string(),
            });
        }
        InstallerInterpreter::system_power_shell(self.windir)
            .ok_or_else(no_trusted_interpreter_failure)
    }
}

/// The local modes' refusal (the bundled sh installer has no ps1
/// equivalent): no trusted Git Bash root exists.
#[cfg(windows)]
const NO_TRUSTED_BASH_MESSAGE: &str = "could not run the installer: no Git Bash found at \
      the trusted install roots \
      (C:\\Program Files\\Git\\bin\\bash.exe); install \
      Git for Windows (https://git-scm.com/download/win) \
      to update from this machine";

/// The network update's refusal: neither the bash leg nor the PowerShell
/// fallback exists on this machine.
#[cfg(windows)]
fn no_trusted_interpreter_failure() -> UpdateFailure {
    UpdateFailure {
        message: "could not run the installer: no trusted interpreter found \
              (Git Bash at C:\\Program Files\\Git\\bin\\bash.exe, Windows \
              PowerShell at %WINDIR%\\System32\\WindowsPowerShell\\v1.0\\ \
              powershell.exe); install Git for Windows \
              (https://git-scm.com/download/win) to update from this machine"
            .to_string(),
    }
}

/// Build the installer's child command: [`InstallerInterpreter::program`]'s
/// interpreter running from [`installer_child_cwd`]'s private persistent
/// directory (never the caller's cwd and never the shared temp directory),
/// with the installer's env knobs (the caller completes the invocation
/// form through [`InstallerInterpreter::invocation`] — the stdin legs'
/// `-s --` form where the script rides the child's stdin from the handle
/// [`write_script`] returned, or the PowerShell leg's `-File` — and
/// `args` stay the child's positional parameters), so both wait modes
/// ([`execute_script`]) and the Windows handoff spawn this same command:
/// the install prefix riding the child's environment as the installer's
/// own knob, so the script publishes exactly where the probe looks —
/// every other `PRIME_AGENT_RUST_*` knob passes through untouched.
pub(super) fn installer_child(
    interpreter: &InstallerInterpreter,
    prefix: &Path,
    channel: Option<&'static str>,
    agent_dir: Option<&Path>,
) -> std::result::Result<tokio::process::Command, UpdateFailure> {
    let mut command = tokio::process::Command::new(interpreter.program());
    command.current_dir(installer_child_cwd(agent_dir)?);
    command.env(ENV_PREFIX, prefix);
    // The check knobs are the PRE-FLIGHT's alone: a user shell carrying
    // either would make the real run validate and exit without
    // publishing, so the shared builder strips both (the pre-flight sets
    // its own back after this).
    command.env_remove("PRIME_AGENT_ROLLBACK_CHECK");
    command.env_remove("PRIME_AGENT_ARCHIVE_CHECK");
    // The requested channel wins; otherwise the update stays on the channel
    // the install marker records (the fetched script's own default is the
    // stable render, so a beta install would silently switch channels).
    if let Some(channel) = channel.or_else(|| installed_channel(prefix)) {
        command.env(ENV_RELEASE_CHANNEL, channel);
    }
    // The same stickiness for the download base: when the caller's shell
    // did not choose one, the script installs from the source the install
    // marker records (every base is servable: the GitHub releases bases
    // ride the funnel's release-asset script routes, the rest answer the
    // official or base-rendered scripts the child steers by env).
    if BaseOverride::from_env() == BaseOverride::Inherited {
        if let Some(base) = installed_base(prefix) {
            command.env(ENV_DOWNLOAD_BASE_URL, base);
        }
    }
    Ok(command)
}

/// Exec the script and wait for it: `interpreter`'s invocation form
/// ([`InstallerInterpreter::invocation`]) under [`installer_child`]'s
/// env wiring and `args` as the child's positional parameters. The
/// script's own die messages already streamed with
/// [`InstallerOutput::Inherit`]; with [`InstallerOutput::Capture`] the
/// tail becomes the failure message.
///
/// # Errors
/// Returns the failure when the script cannot start or exits nonzero.
pub(super) async fn execute_script(
    script_path: &Path,
    script: &std::fs::File,
    args: &[&std::ffi::OsStr],
    prefix: &Path,
    channel: Option<&'static str>,
    output: InstallerOutput,
    interpreter: &InstallerInterpreter,
) -> std::result::Result<(), UpdateFailure> {
    let mut command = installer_child(
        interpreter,
        prefix,
        channel,
        pa_types::platform::agent_dir().as_deref(),
    )?;
    interpreter.invocation(&mut command, script_path, script, args)?;
    match output {
        InstallerOutput::Inherit => {
            let status = command.status().await.map_err(|error| UpdateFailure {
                message: format!("could not run the installer: {error}"),
            })?;
            if status.success() {
                return Ok(());
            }
            Err(UpdateFailure {
                message: match status.code() {
                    Some(code) => format!(
                        "the installer exited with code {code}; the current install was kept"
                    ),
                    None => {
                        "the installer was terminated by a signal; the current install was kept"
                            .to_string()
                    }
                },
            })
        }
        InstallerOutput::Capture => {
            // The TUI owns the terminal: no controlling tty, and the
            // stdin legs' child stdin is the script itself — so the
            // script cannot open /dev/tty to prompt and never reads a
            // terminal; the PowerShell leg is -NonInteractive on top.
            #[cfg(unix)]
            crate::platform::process::set_new_session(command.as_std_mut());
            let captured = command.output().await.map_err(|error| UpdateFailure {
                message: format!("could not run the installer: {error}"),
            })?;
            if captured.status.success() {
                return Ok(());
            }
            let tail = output_tail(&captured);
            let detail = tail.map_or_else(String::new, |tail| format!(":\n{tail}"));
            Err(UpdateFailure {
                message: match captured.status.code() {
                    Some(code) => {
                        format!("the installer exited with code {code}{detail}")
                    }
                    None => {
                        format!("the installer was terminated by a signal{detail}")
                    }
                },
            })
        }
    }
}

/// The last informative lines of a captured installer run (die messages go
/// to stderr; a silent failure falls back to stdout's last line).
pub(super) fn output_tail(captured: &std::process::Output) -> Option<String> {
    let stderr = String::from_utf8_lossy(&captured.stderr);
    let mut last_stderr: Vec<String> = stderr
        .lines()
        .rev()
        .map(|line| line.trim().to_string())
        .filter(|line| !line.is_empty())
        .take(3)
        .collect();
    if last_stderr.is_empty() {
        let stdout = String::from_utf8_lossy(&captured.stdout);
        last_stderr = stdout
            .lines()
            .rev()
            .map(|line| line.trim().to_string())
            .filter(|line| !line.is_empty())
            .take(1)
            .collect();
    }
    last_stderr.reverse();
    let joined = last_stderr.join("\n");
    (!joined.is_empty()).then_some(joined)
}

/// The installed launcher's `--version` answer: the takeover layout's `bin/prime-agent` first, the
/// pre-takeover `bin/prime-agent-rust` second, and only answers stamped `-continuous.<commit>`
/// count (the TS product's launcher never matches).
pub(super) async fn launcher_version(prefix: &Path) -> Option<String> {
    // The launcher names: the .cmd twin on Windows (the sh-script launcher
    // cannot be exec'd by CreateProcess; Rust runs .cmd through cmd.exe),
    // the sh launcher pair on unix (the pre-takeover name second).
    #[cfg(windows)]
    const LAUNCHER_NAMES: [&str; 2] = ["prime-agent.cmd", "prime-agent"];
    #[cfg(not(windows))]
    const LAUNCHER_NAMES: [&str; 2] = ["prime-agent", "prime-agent-rust"];
    for name in LAUNCHER_NAMES {
        let launcher = prefix.join("bin").join(name);
        if !launcher.is_file() {
            continue;
        }
        let probe = tokio::process::Command::new(&launcher)
            .arg("--version")
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .output();
        let Ok(output) = tokio::time::timeout(LAUNCHER_PROBE_TIMEOUT, probe).await else {
            continue;
        };
        let Ok(output) = output else {
            continue;
        };
        let first = String::from_utf8_lossy(&output.stdout);
        let version = first.lines().next().map(str::trim).unwrap_or_default();
        if running_commit(version).is_some() {
            return Some(version.to_string());
        }
    }
    None
}
