// @fork-change: fork-release | MODIFY | symbols=tests | why=Carry the fork release-channel changes on the rebased base | ref=base:ed568f8de
use super::interpreter::*;
use super::*;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .map(Path::to_path_buf)
        .expect("worktree root")
}

/// The installer child runs from the private persistent directory
/// under the agent state dir: created owner-only, owned by this user,
/// reused across runs, and never the caller's cwd, the home directory
/// itself, or the shared temp directory. A missing or non-absolute
/// agent dir, or one another user controls, is refused — never run
/// from.
/// Scratch root under the current user's home directory for resolver tests.
#[cfg(unix)]
fn private_scratch_dir() -> tempfile::TempDir {
    use std::os::unix::fs::PermissionsExt;

    let home = pa_types::platform::home_dir().expect("the home directory resolves");
    let dir = tempfile::TempDir::new_in(home).expect("a private scratch root under home");
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700))
        .expect("tighten the scratch root");
    dir
}

#[cfg(unix)]
#[test]
fn the_installer_child_runs_from_a_private_stable_directory() {
    use std::os::unix::fs::MetadataExt;

    let dir = private_scratch_dir();
    let agent = dir.path().join("agent");
    let pinned = installer_child_cwd(Some(&agent)).expect("resolve the installer cwd");
    // The pin is deterministic and under the agent state dir — the same
    // directory every run, whatever the caller's cwd is — and it is
    // the RESOLVED path (symlink-free), so a later swap of a lexical
    // symlink cannot retarget the child.
    assert_eq!(
        pinned,
        agent
            .join("update-cwd")
            .canonicalize()
            .expect("the canonical pin"),
        "the pinned cwd is the agent state dir's update-cwd subdirectory"
    );
    // The built command pins exactly the resolver's directory. The
    // agent dir is ISOLATED — a scratch dir under the test's own
    // home, never the machine's real state: the resolver creates and
    // restricts `<agent-dir>/update-cwd`, and a test must not write
    // into shared home state. It is passed explicitly (no process-env
    // override), so parallel funnel tests spawning their own installer
    // children never race a swapped global agent dir.
    let isolated = private_scratch_dir();
    let isolated_agent = isolated.path().join("agent");
    let command = installer_child(
        &InstallerInterpreter::Bash(PathBuf::from("/bin/sh")),
        Path::new("/opt/prime-agent"),
        None,
        Some(&isolated_agent),
    )
    .expect("the installer child builds");
    assert_eq!(
        command
            .as_std()
            .get_current_dir()
            .expect("the installer child pins a working directory"),
        &installer_child_cwd(Some(&isolated_agent)).expect("the isolated installer cwd")
    );
    let metadata = std::fs::symlink_metadata(&pinned).expect("stat the pinned cwd");
    assert!(metadata.is_dir(), "the pinned cwd is a real directory");
    assert_eq!(
        metadata.uid(),
        crate::platform::process::current_user_id(),
        "the pinned cwd is owned by the current user"
    );
    assert_eq!(
        metadata.mode() & 0o777,
        0o700,
        "the pinned cwd is owner-only"
    );
    // A repeated resolve reuses the same directory (nothing is swept:
    // the daemon restart inherits the cwd).
    assert_eq!(
        installer_child_cwd(Some(&agent)).expect("re-resolve"),
        pinned
    );
    // No agent dir (no home) is a clean refusal, never a fallback to
    // the caller's cwd, `/`, or the shared temp directory.
    let refused = installer_child_cwd(None).expect_err("no agent dir refuses");
    assert!(
        refused.message.contains("no agent state directory"),
        "the refusal: {}",
        refused.message
    );
    // A relative agent dir never resolves against the caller's cwd.
    assert!(
        installer_child_cwd(Some(Path::new("relative/agent"))).is_err(),
        "a relative agent dir is refused"
    );
}

/// An existing `update-cwd` symlink is refused BEFORE any permission
/// change: `create_dir_all` and `restrict_dir` both follow symlinks,
/// so chmod-first would strip the target directory's access for its
/// other users and only then refuse.
#[cfg(unix)]
#[test]
fn an_update_cwd_symlink_is_refused_without_touching_its_target() {
    use std::os::unix::fs::PermissionsExt;

    let dir = private_scratch_dir();
    let agent = dir.path().join("agent");
    let target = dir.path().join("shared-target");
    std::fs::create_dir_all(&target).expect("create the symlink target");
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755))
        .expect("a shared, non-private mode");
    std::fs::create_dir_all(&agent).expect("create the agent dir");
    std::os::unix::fs::symlink(&target, agent.join("update-cwd"))
        .expect("plant the update-cwd symlink");
    let refused = installer_child_cwd(Some(&agent)).expect_err("a symlink is refused");
    assert!(
        refused.message.contains("is not a directory"),
        "the refusal: {}",
        refused.message
    );
    // The target keeps its shared mode: nothing chmod'd through the
    // symlink before the refusal.
    let mode = std::fs::symlink_metadata(&target)
        .expect("stat the target")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o755, "the symlink target was not restricted");
}

/// A pre-existing 0775 `~/.prime` parent (Ubuntu default umask 002) and
/// a sticky `/tmp` ancestor must not break `prime-agent update`: the
/// installer runs python with `-I` and uv with `--no-config`, and
/// `update-cwd` is still created 0700 under the agent dir.
#[cfg(unix)]
#[test]
fn pre_existing_group_writable_prime_parent_and_sticky_tmp_ancestor_still_resolve() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    let dir = tempfile::Builder::new()
        .prefix("pa-umask002-")
        .tempdir()
        .expect("tempdir under /tmp");
    let prime = dir.path().join(".prime");
    let agent = prime.join("agent");
    std::fs::create_dir_all(&agent).expect("create pre-existing .prime/agent");
    std::fs::set_permissions(&prime, std::fs::Permissions::from_mode(0o775))
        .expect("simulate Ubuntu umask 002 ~/.prime");

    let pinned = installer_child_cwd(Some(&agent))
        .expect("pre-existing 0775 .prime under /tmp must still resolve");
    assert_eq!(
        pinned,
        agent
            .join("update-cwd")
            .canonicalize()
            .expect("canonical update-cwd")
    );
    let leaf_mode = std::fs::symlink_metadata(&pinned)
        .expect("stat update-cwd")
        .mode()
        & 0o777;
    assert_eq!(leaf_mode, 0o700, "update-cwd leaf is owner-only");
    let prime_mode = std::fs::symlink_metadata(&prime)
        .expect("stat .prime")
        .mode()
        & 0o777;
    assert_eq!(
        prime_mode, 0o775,
        "pre-existing .prime parent mode is untouched"
    );
}

/// A first run creates the agent state dir and its parent under the
/// process umask: every created ancestor is tightened to owner-only,
/// not just the leaf (umask 002 would otherwise leave them
/// group-writable and the ancestor verification would refuse).
#[cfg(unix)]
#[test]
fn created_ancestors_are_tightened_not_just_the_leaf() {
    use std::os::unix::fs::MetadataExt;

    let dir = private_scratch_dir();
    // A first-run layout: neither `prime` nor `prime/agent` exists yet.
    let prime = dir.path().join("prime");
    let agent = prime.join("agent");
    let pinned = installer_child_cwd(Some(&agent)).expect("resolve the installer cwd");
    for path in [&prime, &agent, &pinned] {
        let mode = std::fs::symlink_metadata(path)
            .expect("stat the created ancestor")
            .mode()
            & 0o777;
        assert_eq!(mode, 0o700, "{} is owner-only", path.display());
    }
}

/// A missing prefix above the product's own directories keeps its umask
/// mode and is never tightened by `installer_child_cwd`.
#[cfg(unix)]
#[test]
fn a_missing_prefix_above_the_product_directories_is_never_tightened() {
    use std::os::unix::fs::MetadataExt;

    let dir = private_scratch_dir();
    // The control: what a plain create gives under this umask.
    let control = dir.path().join("control");
    std::fs::create_dir_all(&control).expect("create the control dir");
    let control_mode = std::fs::symlink_metadata(&control)
        .expect("stat the control")
        .mode()
        & 0o777;
    // A missing prefix above the product's own two directories.
    let agent = dir
        .path()
        .join("missing-prefix")
        .join("prime")
        .join("agent");
    let pinned = installer_child_cwd(Some(&agent)).expect("resolve the installer cwd");
    let prime = dir.path().join("missing-prefix").join("prime");
    // The product's own directories are owner-only...
    for path in [&prime, &pinned] {
        let mode = std::fs::symlink_metadata(path)
            .expect("stat the created ancestor")
            .mode()
            & 0o777;
        assert_eq!(mode, 0o700, "{} is owner-only", path.display());
    }
    // ...while the missing prefix above them keeps its umask shape
    // (never tightened through the product's own directories).
    let prefix_mode = std::fs::symlink_metadata(dir.path().join("missing-prefix"))
        .expect("stat the missing prefix")
        .mode()
        & 0o777;
    assert_eq!(
        prefix_mode, control_mode,
        "the missing prefix was tightened: {prefix_mode:o} vs {control_mode:o}"
    );
}

/// A symlinked agent dir is never restricted through: its target keeps
/// its mode, and the child runs from the RESOLVED path (the canonical
/// pin), so a later swap of the lexical symlink cannot retarget it.
#[cfg(unix)]
#[test]
fn a_symlinked_agent_dir_is_never_restricted_through() {
    use std::os::unix::fs::PermissionsExt;

    let dir = private_scratch_dir();
    let target = dir.path().join("real-agent");
    std::fs::create_dir_all(&target).expect("create the symlink target");
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755))
        .expect("a shared, non-private mode");
    let agent = dir.path().join("linked-agent");
    std::os::unix::fs::symlink(&target, &agent).expect("plant the agent-dir symlink");
    let pinned = installer_child_cwd(Some(&agent)).expect("the resolved cwd");
    assert!(
        pinned.starts_with(target.canonicalize().expect("canonical target")),
        "the child runs from the resolved target: {}",
        pinned.display()
    );
    let mode = std::fs::symlink_metadata(&target)
        .expect("stat the target")
        .permissions()
        .mode();
    assert_eq!(
        mode & 0o777,
        0o755,
        "the symlinked agent dir's target was not restricted"
    );
}

/// A module planted in the SHARED temp directory cannot reach a
/// python running from the private installer cwd: the child's
/// `sys.path` cwd entry resolves inside the owner-only directory,
/// not the shared one the attacker can write.
#[cfg(unix)]
#[test]
fn the_stable_cwd_shields_python_from_the_shared_temp_directory() {
    struct ProbeGuard(PathBuf);
    impl Drop for ProbeGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    // Plant the probe directly in the shared temp ROOT with a name no
    // real package uses: a file in a fresh subdirectory would prove
    // nothing, because python never looks there.
    let module = format!("pa_hijack_probe_{}", uuid::Uuid::now_v7().simple());
    let planted = std::env::temp_dir().join(format!("{module}.py"));
    std::fs::write(&planted, b"import sys; sys.exit(9)\n")
        .expect("plant the shadowing module in the shared temp root");
    let _guard = ProbeGuard(planted);
    let agent = private_scratch_dir();
    let cwd = installer_child_cwd(Some(agent.path())).expect("resolve the installer cwd");
    let run = |current_dir: &Path| {
        std::process::Command::new("python3")
            .arg("-B")
            .arg("-c")
            .arg(format!("import {module}"))
            .env("PYTHONPATH", "")
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .current_dir(current_dir)
            .output()
            .map(|output| output.status.code())
            .ok()
            .flatten()
    };
    // Control: the probe IS importable when the cwd is the shared temp
    // root itself (the pre-fix exposure).
    if let Some(code) = run(std::env::temp_dir().as_path()) {
        assert_eq!(
            code, 9,
            "the control run from the shared temp root must execute the planted module"
        );
    }
    // Shield: the same probe must not be importable from the stable cwd.
    if let Some(code) = run(&cwd) {
        assert_ne!(
            code, 9,
            "python from the stable cwd must not see the shared temp directory's modules"
        );
    }
}

#[test]
fn install_rust_sh_runs_every_python_invocation_isolated() {
    let text =
        std::fs::read_to_string(repo_root().join("install-rust.sh")).expect("read install-rust.sh");
    let mut invocations = 0;
    for (index, line) in text.lines().enumerate() {
        if !line.contains("\"$UVPY\"") {
            continue;
        }
        let interpreter_test =
            line.contains("[ -z \"$UVPY\" ]") || line.contains("[ -n \"$UVPY\" ]");
        assert!(
            interpreter_test || line.contains("\"$UVPY\" -I"),
            "install-rust.sh line {} invokes \"$UVPY\" without -I: {line}",
            index + 1
        );
        if !interpreter_test {
            invocations += 1;
        }
    }
    assert!(
        invocations >= 8,
        "expected every $UVPY invocation to be counted (found {invocations})"
    );
}

/// Every uv invocation in the installer script passes `--no-config`,
/// so no `uv.toml`/`pyproject.toml` discovered from the cwd (or its
/// ancestors) can steer the interpreter resolution.
#[test]
fn install_rust_sh_passes_no_config_to_every_uv_invocation() {
    let text =
        std::fs::read_to_string(repo_root().join("install-rust.sh")).expect("read install-rust.sh");
    let mut invocations = 0;
    for (index, line) in text.lines().enumerate() {
        if !line.contains("\"$uv_bin\"") {
            continue;
        }
        if line.contains("[ -n \"$uv_bin\" ]") || line.contains("[ -z \"$uv_bin\" ]") {
            continue;
        }
        invocations += 1;
        assert!(
            line.contains("--no-config"),
            "install-rust.sh line {} invokes \"$uv_bin\" without --no-config: {line}",
            index + 1
        );
    }
    assert!(
        invocations >= 3,
        "expected the uv resolution calls to be counted (found {invocations})"
    );
}

#[cfg(unix)]
#[test]
fn isolated_python_ignores_a_planted_cwd_module() {
    let planted = std::env::temp_dir().join(format!(
        "prime-agent-update-hijack-{}.json-check",
        uuid::Uuid::now_v7().simple()
    ));
    std::fs::create_dir(&planted).expect("create the hijack cwd");
    std::fs::write(planted.join("json.py"), b"import sys; sys.exit(9)\n")
        .expect("plant the shadowing module");
    let probe = "import json; sys.exit(0 if json.__name__ == 'json' else 1)";
    let run = |isolated: bool| {
        let mut command = std::process::Command::new("python3");
        if isolated {
            command.arg("-I");
        }
        let output = command
            .arg("-c")
            .arg(format!("import sys; {probe}"))
            .current_dir(&planted)
            .output();
        match output {
            Ok(output) => Some(output.status.code()),
            Err(_) => None,
        }
    };
    if let Some(isolated_status) = run(true) {
        assert_eq!(
            isolated_status,
            Some(0),
            "isolated python ignores the planted module"
        );
        assert_eq!(
            run(false),
            Some(Some(9)),
            "the control run without -I executes the planted module"
        );
    }
    let _ = std::fs::remove_dir_all(&planted);
}

#[tokio::test]
async fn an_insecure_installer_url_is_refused_before_any_request() {
    // A non-http scheme keeps the literal out of CodeQL's plaintext-URL
    // flow into the request; `update::tests` pins which URLs are insecure.
    let error = fetch_script("ftp://example.com/install.sh", "sh")
        .await
        .expect_err("an insecure installer URL is refused");
    assert_eq!(error.to_string(), super::super::INSECURE_UPDATE_URL_MESSAGE);
}

/// The platform map `prime-agent update --check` names on every
/// supported platform pair (the same set install-rust.sh's uname case
/// resolves): the Windows pair ships the MSVC target, and the refusal
/// covers every other pair with the full matrix in the message.
#[test]
fn target_for_covers_the_published_matrix() {
    assert_eq!(target_for("macos", "aarch64"), Some("aarch64-apple-darwin"));
    assert_eq!(target_for("macos", "x86_64"), Some("x86_64-apple-darwin"));
    assert_eq!(
        target_for("linux", "x86_64"),
        Some("x86_64-unknown-linux-gnu")
    );
    assert_eq!(
        target_for("linux", "aarch64"),
        Some("aarch64-unknown-linux-gnu")
    );
    assert_eq!(
        target_for("windows", "x86_64"),
        Some("x86_64-pc-windows-msvc")
    );
    // The unsupported pairs refuse; the message names the machine and
    // the full matrix (the Windows build included, so a refused
    // Windows-adjacent machine sees the MSVC target it needs).
    assert_eq!(target_for("windows", "aarch64"), None);
    assert_eq!(target_for("freebsd", "x86_64"), None);
    let message = no_build_message("windows", "aarch64");
    assert!(message.contains("windows aarch64"), "{message}");
    assert!(message.contains("x86_64-pc-windows-msvc"), "{message}");
}

/// The ps1-era marker encodings read back as their ASCII content: a
/// UTF-16 or BOM-prefixed live marker (install.ps1's Set-Content
/// followed $`PSDefaultParameterValues`) keeps the installer-ownership
/// gate working instead of sending a ps1-updated machine down the
/// managed path.
#[test]
fn installed_channel_reads_the_ps1_encoded_marker() {
    let dir = tempfile::TempDir::new().unwrap();
    let prefix = dir.path().join("prefix");
    let payload = prefix.join("share/prime-agent");
    std::fs::create_dir_all(&payload).unwrap();
    let cases: [(&str, Vec<u8>, &str); 4] = [
        (
            "utf-16le",
            {
                let text: Vec<u16> = "install-rust.sh channel beta\nversion 1\n"
                    .encode_utf16()
                    .collect();
                let mut bytes = vec![0xFF, 0xFE];
                for unit in &text {
                    bytes.extend_from_slice(&unit.to_le_bytes());
                }
                bytes
            },
            "beta",
        ),
        (
            "utf-8-bom",
            {
                let mut bytes = vec![0xEF, 0xBB, 0xBF];
                bytes.extend_from_slice(b"install-rust.sh channel stable\nversion 1\n");
                bytes
            },
            "stable",
        ),
        (
            "utf-16be",
            {
                let text: Vec<u16> = "install-rust.sh channel stable\nversion 1\n"
                    .encode_utf16()
                    .collect();
                let mut bytes = vec![0xFE, 0xFF];
                for unit in &text {
                    bytes.extend_from_slice(&unit.to_be_bytes());
                }
                bytes
            },
            "stable",
        ),
        (
            "ascii",
            b"install-rust.sh channel stable\nversion 1\n".to_vec(),
            "stable",
        ),
    ];
    for (name, bytes, expected) in cases {
        std::fs::write(payload.join(".prime-agent-install"), &bytes).unwrap();
        assert_eq!(
            installed_channel(&prefix),
            Some(expected),
            "{name}: the ps1-era encoding reads back as its ASCII channel"
        );
        assert_eq!(
            installed_version(&prefix).as_deref(),
            Some("1"),
            "{name}: the version line of an encoded marker reads too"
        );
    }
}

/// The installed-marker channel read: a beta install's update must
/// stay on beta (the marker the installer writes at publish carries
/// the channel), a stable or pre-marker install rides the script's
/// own default, and a foreign marker is never treated as a channel.
#[test]
fn installed_channel_reads_the_publish_marker() {
    let dir = tempfile::TempDir::new().unwrap();
    let prefix = dir.path().join("prefix");
    assert_eq!(installed_channel(&prefix), None);
    let share = prefix.join("share/prime-agent");
    std::fs::create_dir_all(&share).unwrap();
    std::fs::write(
        share.join(".prime-agent-install"),
        "install-rust.sh channel beta\nversion 0.10.0\n",
    )
    .unwrap();
    assert_eq!(installed_channel(&prefix), Some("beta"));
    std::fs::write(
        share.join(".prime-agent-install"),
        "install-rust.sh channel stable\nversion 0.10.0\n",
    )
    .unwrap();
    assert_eq!(installed_channel(&prefix), Some("stable"));
    std::fs::write(share.join(".prime-agent-install"), "nightly\n").unwrap();
    assert_eq!(installed_channel(&prefix), None);
    std::fs::write(
        share.join(".prime-agent-install"),
        "other installer channel beta\n",
    )
    .unwrap();
    assert_eq!(installed_channel(&prefix), None);
    std::fs::write(share.join(".prime-agent-install"), "channel beta\n").unwrap();
    assert_eq!(installed_channel(&prefix), None);
}

/// The marker's recorded download base: a v2 marker carries the source
/// the install came from (http and https alike — the transport warning
/// is the update's to print), a pre-base marker reads as `None` (the
/// update then rides the default bucket), and a foreign or corrupt
/// marker never steers the funnel onto another base.
#[test]
fn installed_base_reads_the_publish_marker() {
    let dir = tempfile::TempDir::new().unwrap();
    let prefix = dir.path().join("prefix");
    let share = prefix.join("share/prime-agent");
    std::fs::create_dir_all(&share).unwrap();
    let write = |text: &str| std::fs::write(share.join(".prime-agent-install"), text).unwrap();
    write("install-rust.sh channel stable\nversion 0.10.3\n");
    assert_eq!(installed_base(&prefix), None, "a v1 marker records no base");
    write("install-rust.sh channel stable\nversion 0.10.3\nbase https://mirror.example/releases\n");
    assert_eq!(
        installed_base(&prefix).as_deref(),
        Some("https://mirror.example/releases")
    );
    write(
        "install-rust.sh channel stable\nversion 0.10.3\nbase http://intranet.example/dl\nallow-http 1\nprefix /opt/prime\n",
    );
    assert_eq!(
        installed_base(&prefix).as_deref(),
        Some("http://intranet.example/dl"),
        "an http base reads back (the transport warning is the update's)"
    );
    write("install-rust.sh channel stable\nversion 0.10.3\nbase ftp://attacker.example\n");
    assert_eq!(
        installed_base(&prefix),
        None,
        "a non-http scheme is a corrupt marker, not a base"
    );
    write("other installer channel stable\nversion 1\nbase https://attacker.example\n");
    assert_eq!(
        installed_base(&prefix),
        None,
        "a foreign marker never steers the base"
    );
    // A ps1-encoded v2 marker reads back through the normalization.
    let text: Vec<u16> = "install-rust.sh channel stable\nversion 1\nbase https://mirror.example\n"
        .encode_utf16()
        .collect();
    let mut bytes = vec![0xFF, 0xFE];
    for unit in &text {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    std::fs::write(share.join(".prime-agent-install"), bytes).unwrap();
    assert_eq!(
        installed_base(&prefix).as_deref(),
        Some("https://mirror.example"),
        "the ps1-era encoding reads back as its ASCII base"
    );
}

/// Only the payload binary of a marked installer tree is
/// installer-owned; the marker's version line is the installed
/// version.
#[test]
fn installer_prefix_of_needs_the_payload_path_and_the_marker() {
    let dir = tempfile::TempDir::new().unwrap();
    let prefix = dir.path().join("prefix");
    let payload = prefix.join("share/prime-agent");
    std::fs::create_dir_all(&payload).unwrap();
    let exe = payload.join(PAYLOAD_BINARY);
    assert_eq!(installer_prefix_of(&exe), None, "no marker: not owned");
    std::fs::write(
        payload.join(".prime-agent-install"),
        "install-rust.sh channel beta\nversion 0.9.9-beta.10\n",
    )
    .unwrap();
    assert_eq!(installer_prefix_of(&exe), Some(prefix.clone()));
    assert_eq!(installed_version(&prefix).as_deref(), Some("0.9.9-beta.10"));
    // A binary elsewhere in the tree, or a managed release, is not.
    assert_eq!(installer_prefix_of(&payload.join("other")), None);
    assert_eq!(
        installer_prefix_of(&prefix.join("releases/0.9.8/prime-agent")),
        None
    );
}

/// The handoff gate never opens on unix: a rename never fights a
/// running image, so the local operations always wait for the
/// installer — even a fully staged, marker-bearing payload prefix
/// stays closed (the platform alone decides).
#[test]
#[cfg(not(windows))]
fn caller_owns_payload_stays_false_for_a_staged_prefix_on_unix() {
    let dir = tempfile::TempDir::new().unwrap();
    let prefix = dir.path().join("prefix");
    let payload = prefix.join("share/prime-agent");
    std::fs::create_dir_all(&payload).unwrap();
    std::fs::write(
        payload.join(".prime-agent-install"),
        "install-rust.sh channel beta\nversion 0.9.9-beta.10\n",
    )
    .unwrap();
    assert!(
        !caller_owns_payload(&prefix),
        "unix renames never fight a running image"
    );
}

/// The handoff gate opens only when the marker-bearing payload path
/// IS this process's own image: the test binary never runs from a
/// payload dir, so even a fully staged prefix stays closed on
/// Windows — the true arm needs a real self-installed run (the e2e
/// covers the wait path).
#[test]
#[cfg(windows)]
fn caller_owns_payload_needs_the_running_image_on_windows() {
    let dir = tempfile::TempDir::new().unwrap();
    let prefix = dir.path().join("prefix");
    let payload = prefix.join("share/prime-agent");
    std::fs::create_dir_all(&payload).unwrap();
    std::fs::write(
        payload.join(".prime-agent-install"),
        "install-rust.sh channel beta\nversion 0.9.9-beta.10\n",
    )
    .unwrap();
    assert!(
        !caller_owns_payload(&prefix),
        "a staged prefix never names this process's own image"
    );
}

/// Serve `body` over one plain HTTP request (the hermetic source the
/// funnel fetches its mock installer from): bind an ephemeral loopback
/// socket, answer the first request, return the URL the funnel uses.
/// Unix only: its callers are the unix shell-installer tests.
#[cfg(unix)]
fn serve(body: &'static str) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let address = listener.local_addr().expect("local address");
    std::thread::spawn(move || {
        use std::io::Write as _;
        if let Ok((mut stream, _)) = listener.accept() {
            // Read the request head first: answering before the request is drained can
            // reset the connection mid-write (the client then reports a broken response).
            let mut head = Vec::new();
            let mut byte = [0_u8; 1];
            while !head.ends_with(b"\r\n\r\n") {
                match std::io::Read::read(&mut stream, &mut byte) {
                    Ok(0) | Err(_) => return,
                    Ok(_) => head.push(byte[0]),
                }
            }
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        }
    });
    format!("http://{address}/install.sh")
}

/// The sandboxed preserve fixture: a session file under a home the installer
/// world shares, with its exact bytes snapshotted for the byte-identity assert.
struct Preserve {
    // The byte-identity readers are the unix `assert_untouched`
    // checks; on other platforms the fixture only stages the file.
    #[cfg_attr(not(unix), allow(dead_code))]
    session_file: PathBuf,
    #[cfg_attr(not(unix), allow(dead_code))]
    bytes: Vec<u8>,
}

impl Preserve {
    fn new(root: &Path) -> Self {
        let session_file = root
            .join("home")
            .join(".prime/agent/sessions/session.jsonl");
        std::fs::create_dir_all(session_file.parent().expect("session dir")).expect("session dir");
        let bytes =
            b"{\"type\":\"user_message\",\"content\":\"the session the update must preserve\"}\n"
                .to_vec();
        std::fs::write(&session_file, &bytes).expect("write session file");
        Self {
            session_file,
            bytes,
        }
    }

    /// Unix only: the update-flow tests that read the snapshot sit behind the unix gate.
    #[cfg(unix)]
    fn assert_untouched(&self) {
        let observed = std::fs::read(&self.session_file).expect("session file survives the update");
        assert_eq!(
            observed, self.bytes,
            "the session store is byte-identical after the update"
        );
    }
}

/// The mock installer the funnel downloads in the tests: it installs a launcher
/// that answers a stamped `--version`, exactly the takeover's contract. Unix only.
#[cfg(unix)]
const MOCK_INSTALLER: &str = r#"#!/bin/sh
set -eu
# Fails only under a controlling terminal (a developer run or `script`); headless CI has none.
if ( : <>/dev/tty ) 2>/dev/null || [ -t 0 ]; then echo "the captured installer reached the terminal" >&2; exit 9; fi
mkdir -p "${PRIME_AGENT_RUST_PREFIX}/bin"
printf '#!/bin/sh\necho "9.9.9-continuous.0123456789abcdef"\n' > "${PRIME_AGENT_RUST_PREFIX}/bin/prime-agent"
chmod 0755 "${PRIME_AGENT_RUST_PREFIX}/bin/prime-agent"
printf '%s' "${PRIME_AGENT_RELEASE_CHANNEL:-}" > "${PRIME_AGENT_RUST_PREFIX}/channel"
echo "installed: 9.9.9-continuous.0123456789abcdef"
"#;

/// The pre-takeover installer: the launcher carries the legacy `prime-agent-rust`
/// name the probe still accepts. Unix only: same sh-script class as [`MOCK_INSTALLER`].
#[cfg(unix)]
const LEGACY_INSTALLER: &str = r#"#!/bin/sh
set -eu
mkdir -p "${PRIME_AGENT_RUST_PREFIX}/bin"
printf '#!/bin/sh\necho "9.9.8-continuous.fedcba9876543210"\n' > "${PRIME_AGENT_RUST_PREFIX}/bin/prime-agent-rust"
chmod 0755 "${PRIME_AGENT_RUST_PREFIX}/bin/prime-agent-rust"
echo "installed: 9.9.8-continuous.fedcba9876543210"
"#;

fn sandbox() -> (tempfile::TempDir, Preserve, PathBuf) {
    let root = tempfile::tempdir().expect("sandbox root");
    let preserve = Preserve::new(root.path());
    let prefix = root.path().join("prefix/.local");
    std::fs::create_dir_all(&prefix).expect("prefix");
    (root, preserve, prefix)
}

/// The update knobs follow the channel, the override, and the recorded
/// source: stable fetches the official domain's install endpoint,
/// nightly (beta) fetches `install-beta.sh` from the download base (the
/// domain forwards only `install.sh`), the override pins both — and the
/// download base itself rides the install marker's recorded `base`
/// line, with the explicit override as the escape hatch and the
/// installer child carrying the recorded base to the script it execs.
/// The knob probes read process env (the download base, the prefix,
/// the override); the tests that touch it serialize on one lock.
fn env_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[test]
fn the_update_knobs_follow_the_channel_and_the_recorded_source() {
    let _env = env_lock();
    // The knobs are SAVED and RESTORED around the probe: the env is
    // process-global, so a pinned value in the surrounding
    // environment must survive it.
    let prior_override = std::env::var_os(ENV_INSTALLER_URL);
    let prior_base = std::env::var_os(ENV_DOWNLOAD_BASE_URL);
    let prior_prefix = std::env::var_os(ENV_PREFIX);
    std::env::remove_var(ENV_INSTALLER_URL);
    std::env::remove_var(ENV_DOWNLOAD_BASE_URL);
    // The prefix is pinned to a SANDBOX from the start: the download
    // base now reads the install marker through the prefix, so an
    // unpinned probe would consult the real home's marker and depend
    // on the machine it runs on.
    let (root, _preserve, prefix) = sandbox();
    std::env::set_var(ENV_PREFIX, &prefix);
    assert_eq!(
        installer_script_url(Some("stable")),
        "https://app.primeintellect.ai/prime-agent/install.sh"
    );
    assert_eq!(installer_script_url(None), OFFICIAL_INSTALLER_URL);
    assert_eq!(
        installer_script_url(Some("beta")),
        "https://pub-728493de92a943e2a9b2d17b4719f318.r2.dev/install-beta.sh"
    );
    std::env::set_var(ENV_DOWNLOAD_BASE_URL, "https://mirror.example/");
    assert_eq!(
        installer_script_url(Some("beta")),
        "https://mirror.example/install-beta.sh"
    );
    assert_eq!(installer_script_url(Some("stable")), OFFICIAL_INSTALLER_URL);
    std::env::set_var(ENV_INSTALLER_URL, "http://127.0.0.1:9/pinned.sh");
    assert_eq!(
        installer_script_url(Some("beta")),
        "http://127.0.0.1:9/pinned.sh"
    );
    assert_eq!(
        installer_script_url(Some("stable")),
        "http://127.0.0.1:9/pinned.sh"
    );
    // The download base follows the recorded source: with the knobs
    // clean, a v2 marker's `base` line is the effective base, and the
    // installer child carries it to the script it execs (the child's
    // explicit env, not the inherited one).
    std::env::remove_var(ENV_INSTALLER_URL);
    std::env::remove_var(ENV_DOWNLOAD_BASE_URL);
    let share = prefix.join("share/prime-agent");
    std::fs::create_dir_all(&share).unwrap();
    std::fs::write(
        share.join(".prime-agent-install"),
        "install-rust.sh channel stable\nversion 0.10.3\nbase https://mirror.example/dl\n",
    )
    .unwrap();
    std::env::set_var(ENV_PREFIX, &prefix);
    assert_eq!(
        download_base_url(),
        "https://mirror.example/dl",
        "without an override the recorded source rides"
    );
    let child_base = || {
        installer_child(
            &InstallerInterpreter::Bash(PathBuf::from("/bin/sh")),
            &prefix,
            None,
            Some(&prefix),
        )
        .expect("the installer child builds")
        .as_std()
        .get_envs()
        .find(|(key, _)| *key == ENV_DOWNLOAD_BASE_URL)
        .and_then(|(_, value)| value)
        .map(std::ffi::OsStr::to_string_lossy)
        .map(|value| value.to_string())
    };
    assert_eq!(
        child_base().as_deref(),
        Some("https://mirror.example/dl"),
        "the recorded base rides the child's env"
    );
    // The explicit override wins for the base too, and the child then
    // inherits the caller's choice instead of pinning the marker's.
    std::env::set_var(ENV_DOWNLOAD_BASE_URL, "https://explicit.example/");
    assert_eq!(
        download_base_url(),
        "https://explicit.example/",
        "the explicit override is the escape hatch"
    );
    assert_eq!(
        child_base(),
        None,
        "an overridden base is inherited, never re-pinned from the marker"
    );
    // A recorded GitHub releases base serves the installer script from
    // its release assets: the `latest/download/` redirect for stable,
    // the rolling `nightly` release for beta — the funnel installs
    // from the recorded source, never silently back to the official
    // domain (issue #17's PR-2).
    std::env::remove_var(ENV_DOWNLOAD_BASE_URL);
    std::fs::write(
        share.join(".prime-agent-install"),
        "install-rust.sh channel stable\nversion 0.10.3\nbase https://github.com/jinnnyang/prime-agent/releases\n",
    )
    .unwrap();
    assert_eq!(
        installer_script_url(Some("stable")),
        "https://github.com/jinnnyang/prime-agent/releases/latest/download/install.sh"
    );
    assert_eq!(
        installer_script_url(Some("beta")),
        "https://github.com/jinnnyang/prime-agent/releases/download/nightly/install-beta.sh"
    );
    // An explicit installer pin still wins over the recorded base's
    // routes (the pinned URL is what runs).
    std::env::set_var(ENV_INSTALLER_URL, "http://127.0.0.1:9/pinned.sh");
    assert_eq!(installer_script_url(None), "http://127.0.0.1:9/pinned.sh");
    drop(root);
    for (name, prior) in [
        (ENV_INSTALLER_URL, prior_override),
        (ENV_DOWNLOAD_BASE_URL, prior_base),
        (ENV_PREFIX, prior_prefix),
    ] {
        match prior {
            Some(value) => std::env::set_var(name, value),
            None => std::env::remove_var(name),
        }
    }
}

/// The PowerShell leg's route table mirrors the sh leg's: the GitHub
/// releases bases serve the ps1 pair as release assets at the same
/// paths, and every other base keeps the official/beta-file fallback.
#[test]
#[cfg(windows)]
fn the_ps1_route_mirrors_the_sh_route_table() {
    let _env = env_lock();
    let prior_base = std::env::var_os(ENV_DOWNLOAD_BASE_URL);
    let prior_prefix = std::env::var_os(ENV_PREFIX);
    let (root, _preserve, prefix) = sandbox();
    std::env::set_var(ENV_PREFIX, &prefix);
    std::env::set_var(
        ENV_DOWNLOAD_BASE_URL,
        "https://github.com/jinnnyang/prime-agent/releases",
    );
    assert_eq!(
        installer_ps1_script_url(None),
        "https://github.com/jinnnyang/prime-agent/releases/latest/download/install.ps1"
    );
    assert_eq!(
        installer_ps1_script_url(Some("beta")),
        "https://github.com/jinnnyang/prime-agent/releases/download/nightly/install-beta.ps1"
    );
    std::env::set_var(ENV_DOWNLOAD_BASE_URL, "https://mirror.example/");
    assert_eq!(
        installer_ps1_script_url(Some("beta")),
        "https://mirror.example/install-beta.ps1"
    );
    assert_eq!(installer_ps1_script_url(None), OFFICIAL_PS1_INSTALLER_URL);
    drop(root);
    for (name, prior) in [
        (ENV_DOWNLOAD_BASE_URL, prior_base),
        (ENV_PREFIX, prior_prefix),
    ] {
        match prior {
            Some(value) => std::env::set_var(name, value),
            None => std::env::remove_var(name),
        }
    }
}

/// The system PowerShell leg resolves only at its fixed System32
/// path, and only when the file exists there.
#[test]
#[cfg(windows)]
fn the_system_power_shell_resolves_only_at_the_fixed_file() {
    assert!(InstallerInterpreter::system_power_shell(None).is_none());
    let root = tempfile::tempdir().expect("windir sandbox");
    let v1 = root.path().join("System32/WindowsPowerShell/v1.0");
    std::fs::create_dir_all(&v1).expect("the v1.0 dir");
    assert!(InstallerInterpreter::system_power_shell(Some(root.path().as_os_str())).is_none());
    std::fs::write(v1.join("powershell.exe"), b"stub").expect("the exe");
    let expected = v1.join("powershell.exe");
    match InstallerInterpreter::system_power_shell(Some(root.path().as_os_str())) {
        Some(InstallerInterpreter::PowerShell(resolved)) if resolved == expected => {}
        other => panic!("the fixed path answers exactly once: {other:?}"),
    }
}

/// The network decision's matrix: bash wins whenever it exists (an
/// sh-installed machine keeps the sh script, override or not); with
/// no bash, the override knob refuses the ps1 leg while a real
/// WINDIR answers the system PowerShell.
#[test]
#[cfg(windows)]
fn the_network_decision_matrix_orders_the_legs() {
    let bash = PathBuf::from("C:/Program Files/Git/bin/bash.exe");
    // (a) bash present: the sh leg wins, override or not.
    for override_pinned in [false, true] {
        let candidates = InterpreterCandidates {
            bash: Some(&bash),
            installer_url_override: override_pinned,
            windir: None,
        };
        match candidates.trusted().expect("the bash leg resolves") {
            InstallerInterpreter::Bash(resolved) => {
                assert_eq!(resolved, bash);
            }
            other @ InstallerInterpreter::PowerShell(_) => {
                panic!("the bash leg answers first: {other:?}")
            }
        }
    }
    // (b) no bash + override: refused (a pinned script runs under sh
    // or not at all), even when a PowerShell would be available.
    let sandbox = tempfile::tempdir().expect("the windir sandbox");
    let v1 = sandbox.path().join("System32/WindowsPowerShell/v1.0");
    std::fs::create_dir_all(&v1).expect("the v1.0 dir");
    std::fs::write(v1.join("powershell.exe"), b"stub").expect("the exe");
    let refused = InterpreterCandidates {
        bash: None,
        installer_url_override: true,
        windir: Some(sandbox.path().as_os_str()),
    }
    .trusted()
    .expect_err("the override refuses the ps1 leg");
    assert!(
        refused.message.contains("no Git Bash found"),
        "the refusal names the bash roots: {}",
        refused.message
    );
    // (c) no bash + no override: the system PowerShell leg answers.
    let candidates = InterpreterCandidates {
        bash: None,
        installer_url_override: false,
        windir: Some(sandbox.path().as_os_str()),
    };
    match candidates.trusted().expect("the ps1 leg resolves") {
        InstallerInterpreter::PowerShell(resolved) => {
            assert_eq!(resolved, v1.join("powershell.exe"));
        }
        other @ InstallerInterpreter::Bash(_) => {
            panic!("the ps1 leg answers without bash: {other:?}")
        }
    }
}

/// The PowerShell child runs the FILE form: `-File` with the temp
/// script's path, no stdin, the interpreter's program (the fixed
/// System32 exe — never a PATH name).
#[test]
#[cfg(windows)]
fn the_power_shell_child_runs_the_file_form() {
    let program = PathBuf::from("C:/Windows/System32/WindowsPowerShell/v1.0/powershell.exe");
    let interpreter = InstallerInterpreter::PowerShell(program.clone());
    // A sandboxed dir instead of the shared temp directory: the fixed
    // test name cannot collide with a concurrent run, and the file is
    // swept even when an assert panics (the tempdir drops with the
    // unwinding locals).
    let sandbox = tempfile::tempdir().expect("the form sandbox");
    let script_path = sandbox.path().join("form-test.ps1");
    let script = std::fs::File::options()
        .create_new(true)
        .read(true)
        .write(true)
        .open(&script_path)
        .expect("the temp script");
    let mut command = installer_child(
        &interpreter,
        Path::new("prefix"),
        None,
        Some(sandbox.path()),
    )
    .expect("the installer child builds");
    interpreter
        .invocation(&mut command, &script_path, &script, &[])
        .expect("the form applies");
    let std_command = command.as_std();
    assert_eq!(std_command.get_program(), program.as_os_str());
    let args: Vec<_> = std_command
        .get_args()
        .map(std::ffi::OsStr::to_string_lossy)
        .collect();
    assert_eq!(
        args,
        vec![
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            script_path.to_string_lossy().as_ref(),
        ],
        "the ps1 leg runs the file form with no stdin"
    );
}

/// The banner and the fetch share one decision: the URL reported for an
/// interpreter is the URL that run fetches (issue #131: the banner named
/// `install.sh` while the ps1 leg fetched `install.ps1`).
#[test]
fn the_reported_url_follows_the_resolved_interpreter() {
    // The URL builders read the process-global download base (env knob
    // and recorded marker) per call; hold the env lock so the mutating
    // tests around here cannot flip that global between the two calls
    // of the same chain inside one assertion.
    use std::path::PathBuf;
    let _env = env_lock();
    let bash = InstallerInterpreter::Bash(PathBuf::from("/bin/sh"));
    let power_shell = InstallerInterpreter::PowerShell(PathBuf::from("C:/Windows/powershell.exe"));
    for channel in [None, Some("stable"), Some("beta")] {
        assert_eq!(
            installer_url(&bash, channel),
            installer_script_url(channel),
            "the bash legs report the sh script"
        );
        assert_eq!(
            installer_url(&power_shell, channel),
            installer_ps1_script_url(channel),
            "the PowerShell leg reports the ps1 script"
        );
    }
}

/// RED-FIRST (issue #131): the ps1 leg re-opens the script BY NAME, and
/// PowerShell shares read only on that open — a live write handle makes
/// it fail with `ERROR_SHARING_VIOLATION`, which Windows PowerShell
/// reports as a missing file and exits 1 without running one line. This
/// test runs the real interpreter over the handle [`write_script`]
/// returned, so the fix that made the pin read-only is the only thing
/// that lets the script's own exit code and output through.
#[test]
#[cfg(windows)]
fn the_power_shell_leg_runs_a_script_the_funnel_wrote() {
    let windir = std::env::var_os("WINDIR").filter(|value| !value.is_empty());
    let interpreter = InstallerInterpreter::system_power_shell(windir.as_deref())
        .expect("this Windows machine has its system PowerShell");
    // The script both prints and exits nonzero, so one run proves it
    // started AND that `exit N` reached the process exit code.
    let (script, handle) = write_script(b"Write-Output 'the funnel script ran'\nexit 7\n", "ps1")
        .expect("the temp script");
    let agent = tempfile::tempdir().expect("the child cwd sandbox");
    let mut command = installer_child(&interpreter, Path::new("prefix"), None, Some(agent.path()))
        .expect("the installer child builds");
    interpreter
        .invocation(&mut command, &script, &handle, &[])
        .expect("the form applies");
    let captured = command.as_std_mut().output().expect("powershell starts");
    let _ = std::fs::remove_file(&script);
    let stdout = String::from_utf8_lossy(&captured.stdout);
    assert!(
        stdout.contains("the funnel script ran"),
        "the ps1 leg ran the script (a sharing violation leaves stdout empty); stderr: {}",
        String::from_utf8_lossy(&captured.stderr)
    );
    assert_eq!(
        captured.status.code(),
        Some(7),
        "the script's own exit code survives -File; stderr: {}",
        String::from_utf8_lossy(&captured.stderr)
    );
}

/// The bash child keeps the stdin form: `-s --` with the script
/// riding stdin (the curl|sh one-liner's own invocation), so the
/// fallback never displaces the sh-installed machine's continuity.
#[test]
#[cfg(windows)]
fn the_bash_child_keeps_the_stdin_form() {
    let interpreter =
        InstallerInterpreter::Bash(PathBuf::from("C:/Program Files/Git/bin/bash.exe"));
    let (script, handle) = write_script(b"stub", "sh").expect("the temp script");
    let agent = tempfile::tempdir().expect("the child cwd sandbox");
    let mut command = installer_child(&interpreter, Path::new("prefix"), None, Some(agent.path()))
        .expect("the installer child builds");
    interpreter
        .invocation(&mut command, &script, &handle, &[])
        .expect("the form applies");
    let args: Vec<_> = command
        .as_std()
        .get_args()
        .map(std::ffi::OsStr::to_string_lossy)
        .collect();
    assert_eq!(
        args,
        vec!["-s", "--"],
        "the bash leg rides stdin (the script is never opened by name)"
    );
    let _ = std::fs::remove_file(&script);
}

#[test]
fn the_target_matrix_covers_the_published_builds() {
    assert_eq!(target_for("macos", "aarch64"), Some("aarch64-apple-darwin"));
    assert_eq!(target_for("macos", "x86_64"), Some("x86_64-apple-darwin"));
    assert_eq!(
        target_for("linux", "x86_64"),
        Some("x86_64-unknown-linux-gnu")
    );
    assert_eq!(
        target_for("linux", "aarch64"),
        Some("aarch64-unknown-linux-gnu")
    );
    // The Windows pair ships the MSVC build (the release channel's
    // fifth target since the windows ship).
    assert_eq!(
        target_for("windows", "x86_64"),
        Some("x86_64-pc-windows-msvc")
    );
    // Windows ARM64 (the only unsupported Windows shape) and every
    // other OS refuse.
    assert_eq!(target_for("windows", "aarch64"), None);
    assert!(
        current_target().is_ok(),
        "the test matrix runs on a supported platform"
    );
}

#[test]
fn running_commit_reads_the_continuous_stamp() {
    assert_eq!(
        running_commit("0.5.2-continuous.07f42eaa3a6159f942c6c24beb0352ce120a192c"),
        Some("07f42eaa3a6159f942c6c24beb0352ce120a192c")
    );
    assert_eq!(
        running_commit(" 9.9.9-continuous.0123456 "),
        Some("0123456")
    );
    assert_eq!(
        running_commit("0.5.2"),
        None,
        "a dev build carries no stamp"
    );
    assert_eq!(
        running_commit("2.31.4"),
        None,
        "the TypeScript product's version never reads as a rust commit"
    );
}

/// The post-install provenance patch: the official stable script's v1
/// write (no `base` line) gets the run's base re-recorded — the
/// silent-reversion bug the spec review caught — while a script that
/// already writes the base, an http source's consent line, and an
/// encoded marker each behave as designed.
#[test]
fn re_record_base_restores_the_source_the_official_script_erased() {
    let dir = tempfile::TempDir::new().unwrap();
    let prefix = dir.path().join("prefix");
    let share = prefix.join("share/prime-agent");
    std::fs::create_dir_all(&share).unwrap();
    let marker = share.join(".prime-agent-install");
    // The v1 marker the official stable script wrote over the recorded
    // source.
    std::fs::write(&marker, "install-rust.sh channel stable\nversion 9.9.9\n").unwrap();
    re_record_base(&prefix, "https://mirror.example/dl");
    assert_eq!(
        std::fs::read_to_string(&marker).unwrap(),
        "install-rust.sh channel stable\nversion 9.9.9\nbase https://mirror.example/dl\n",
        "the erased source is re-recorded after the v1 write"
    );
    // An http source records its transport consent too.
    std::fs::write(&marker, "install-rust.sh channel stable\nversion 9.9.9\n").unwrap();
    re_record_base(&prefix, "http://intranet.example/dl");
    assert_eq!(
        std::fs::read_to_string(&marker).unwrap(),
        "install-rust.sh channel stable\nversion 9.9.9\nbase http://intranet.example/dl\nallow-http 1\n",
        "an http source re-records with its consent line"
    );
    // A script-written v2 marker passes through untouched.
    std::fs::write(
        &marker,
        "install-rust.sh channel stable\nversion 9.9.9\nbase https://fork.example/releases\n",
    )
    .unwrap();
    re_record_base(&prefix, "https://mirror.example/dl");
    assert_eq!(
        std::fs::read_to_string(&marker).unwrap(),
        "install-rust.sh channel stable\nversion 9.9.9\nbase https://fork.example/releases\n",
        "a script that recorded its own base is never overwritten"
    );
    // An encoded (ps1-written) marker is left alone: appending ASCII to
    // UTF-16 would corrupt it.
    let text: Vec<u16> = "install-rust.sh channel stable\nversion 1\n"
        .encode_utf16()
        .collect();
    let mut bytes = vec![0xFF, 0xFE];
    for unit in &text {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    std::fs::write(&marker, &bytes).unwrap();
    re_record_base(&prefix, "https://mirror.example/dl");
    assert_eq!(
        std::fs::read(&marker).unwrap(),
        bytes,
        "an encoded marker is never patched"
    );
}

/// The requested channel (an explicit flag or the saved setting) wins
/// over the install marker; without one the marker's channel rides.
#[tokio::test]
#[cfg(unix)]
async fn the_requested_channel_wins_over_the_install_marker() {
    let (root, _preserve, prefix) = sandbox();
    let share = prefix.join("share/prime-agent");
    std::fs::create_dir_all(&share).unwrap();
    std::fs::write(
        share.join(".prime-agent-install"),
        "install-rust.sh channel beta\nversion 0.10.0\n",
    )
    .unwrap();
    let url = serve(MOCK_INSTALLER);
    run_installer_from(
        &url,
        &mock_interpreter(),
        &prefix,
        Some("stable"),
        InstallerOutput::Capture,
    )
    .await
    .expect("the funnel installs");
    assert_eq!(
        std::fs::read_to_string(prefix.join("channel")).unwrap(),
        "stable"
    );
    let url = serve(MOCK_INSTALLER);
    run_installer_from(
        &url,
        &mock_interpreter(),
        &prefix,
        None,
        InstallerOutput::Capture,
    )
    .await
    .expect("the funnel installs");
    assert_eq!(
        std::fs::read_to_string(prefix.join("channel")).unwrap(),
        "beta"
    );
    drop(root);
}

#[tokio::test]
#[cfg(unix)]
async fn the_funnel_runs_the_downloaded_installer_and_preserves_the_session_store() {
    let (root, preserve, prefix) = sandbox();
    let installed = run_installer_from(
        &serve(MOCK_INSTALLER),
        &mock_interpreter(),
        &prefix,
        None,
        InstallerOutput::Capture,
    )
    .await
    .expect("the funnel installs the mock build");
    assert_eq!(
        installed.version.as_deref(),
        Some("9.9.9-continuous.0123456789abcdef"),
        "the probe reads the launcher's own --version answer"
    );
    let launcher = prefix.join("bin/prime-agent");
    assert!(launcher.is_file(), "the launcher landed");
    let mode = std::fs::metadata(&launcher).expect("launcher metadata");
    assert!(unix_mode_is_executable(&mode), "the launcher is executable");
    preserve.assert_untouched();
    drop(root);
}

#[tokio::test]
#[cfg(unix)]
async fn the_probe_still_reads_a_pre_takeover_launchers_version() {
    let (root, _preserve, prefix) = sandbox();
    let installed = run_installer_from(
        &serve(LEGACY_INSTALLER),
        &mock_interpreter(),
        &prefix,
        None,
        InstallerOutput::Capture,
    )
    .await
    .expect("the funnel installs the legacy-named build");
    assert_eq!(
        installed.version.as_deref(),
        Some("9.9.8-continuous.fedcba9876543210"),
        "the pre-takeover launcher answers through the probe"
    );
    drop(root);
}

#[tokio::test]
#[cfg(unix)]
async fn a_failed_installer_keeps_the_previous_install_and_reports_the_error() {
    let (root, preserve, prefix) = sandbox();
    std::fs::create_dir_all(prefix.join("bin")).expect("bin dir");
    let previous = prefix.join("bin/prime-agent");
    std::fs::write(&previous, "#!/bin/sh\necho 9.9.7-continuous.0000001\n")
        .expect("previous launcher");
    make_executable(&previous);

    let failure = run_installer_from(
        &serve("#!/bin/sh\necho 'install-rust.sh: the artifact download failed' >&2\nexit 3\n"),
        &mock_interpreter(),
        &prefix,
        None,
        InstallerOutput::Capture,
    )
    .await
    .expect_err("the failing script fails the update");
    assert!(
        failure.message.contains("the artifact download failed"),
        "the failure carries the script's own die message: {}",
        failure.message
    );
    assert!(failure.message.contains("code 3"), "{}", failure.message);
    let version = launcher_version(&prefix).await;
    assert_eq!(version.as_deref(), Some("9.9.7-continuous.0000001"));
    preserve.assert_untouched();
    drop(root);
}

#[tokio::test]
async fn an_unfetchable_script_fails_without_installing() {
    let (_root, _preserve, prefix) = sandbox();
    let failure = run_installer_from(
        "http://127.0.0.1:9/install-rust.sh",
        &mock_interpreter(),
        &prefix,
        None,
        InstallerOutput::Capture,
    )
    .await
    .expect_err("the unreachable URL fails the update");
    assert!(
        failure.message.contains("could not download the installer"),
        "the failure names the fetch: {}",
        failure.message
    );
    assert!(
        !prefix.join("bin").exists(),
        "nothing landed from a failed fetch"
    );
}

/// The interpreter the unix funnel tests run under: the tests' mock
/// scripts are sh. Windows callers never execute (their fetches fail
/// first), but the parameter still needs a value.
fn mock_interpreter() -> InstallerInterpreter {
    #[cfg(not(windows))]
    {
        InstallerInterpreter::Bash(PathBuf::from("/bin/sh"))
    }
    #[cfg(windows)]
    {
        // Never executed (the mock fetches fail first); the value only
        // satisfies the interpreter parameter.
        InstallerInterpreter::Bash(PathBuf::from("bash"))
    }
}

#[cfg(unix)]
fn unix_mode_is_executable(metadata: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    metadata.permissions().mode() & 0o111 != 0
}

#[cfg(unix)]
fn make_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt as _;
    let mut permissions = std::fs::metadata(path).expect("metadata").permissions();
    permissions.set_mode(permissions.mode() | 0o755);
    std::fs::set_permissions(path, permissions).expect("chmod");
}
