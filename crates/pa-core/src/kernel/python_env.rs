//! Python subprocess environment: inherited path overrides must not turn a
//! repository into interpreter startup code before the user has acted.

use std::collections::HashMap;
#[cfg(any(not(windows), test))]
use std::ffi::OsStr;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Reject executable search paths inside the opened repository, even when the
/// session cwd is a subdirectory. An ancestor can also expose project files.
fn path_starts_with(path: &Path, project: &Path) -> bool {
    #[cfg(windows)]
    {
        // Windows paths are case-insensitive, including when the input uses
        // different casing from the spelling returned by canonicalize.
        let project = project.to_string_lossy().to_lowercase();
        let path = path.to_string_lossy().to_lowercase();
        let project = Path::new(&project);
        let path = Path::new(&path);
        path.starts_with(project)
    }
    #[cfg(not(windows))]
    {
        path.starts_with(project)
    }
}

fn paths_overlap(path: &Path, project: &Path) -> bool {
    path_starts_with(path, project) || path_starts_with(project, path)
}

pub(crate) fn safe_path(path: &Path, project: Option<&Path>) -> bool {
    safe_path_with_mode(path, project, false)
}

/// An ancestor PATH entry is safe for direct executable lookup only when the
/// selected executable itself resolves outside the project.
pub(crate) fn safe_executable_path(path: &Path, project: Option<&Path>) -> bool {
    safe_path_with_mode(path, project, true)
}

fn paths_equal(left: &Path, right: &Path) -> bool {
    path_starts_with(left, right) && path_starts_with(right, left)
}

// @fork-change: isolate-kernel-venv | ADD | symbols=resolve_project | why=Resolve the project boundary on the canonical path even when it vanished | ref=issue#54
/// The canonical form of `project`, also when the directory no longer exists:
/// the nearest existing ancestor, canonicalized, with the missing components
/// re-joined. Every project check runs on this path, so a link or junction
/// cannot hide a repository behind a vanished directory.
fn resolve_project(project: &Path) -> Option<PathBuf> {
    if let Ok(canonical) = project.canonicalize() {
        return Some(canonical);
    }
    let existing = project.ancestors().find(|ancestor| ancestor.exists())?;
    let missing = project.strip_prefix(existing).ok()?;
    Some(existing.canonicalize().ok()?.join(missing))
}

fn safe_path_with_mode(path: &Path, project: Option<&Path>, allow_ancestor: bool) -> bool {
    let Some(project) = project else {
        return false;
    };
    if !path.is_absolute() {
        return false;
    }
    let Ok(canonical_path) = path.canonicalize() else {
        return false;
    };
    // @fork-change: isolate-kernel-venv | MODIFY | symbols=safe_path_with_mode | why=Resolve the project boundary even when the project directory vanished | ref=issue#54
    let Some(project) = resolve_project(project) else {
        return false;
    };
    let repository_roots: Vec<_> = project
        .ancestors()
        .filter(|ancestor| ancestor.join(".git").exists())
        .collect();
    // An unmarked filesystem root is not a repository. Requiring a candidate
    // outside it would reject every installed executable on that volume.
    if repository_roots.is_empty() && project.parent().is_none() {
        return true;
    }
    let boundaries = if repository_roots.is_empty() {
        vec![project.as_path()]
    } else {
        repository_roots
    };
    // @fork-change: isolate-kernel-venv | MODIFY | symbols=safe_path_with_mode,reaches_boundary | why=Move the boundary reach test into reaches_boundary | ref=issue#54
    !boundaries
        .into_iter()
        .any(|boundary| reaches_boundary(path, &canonical_path, boundary, allow_ancestor))
}

// @fork-change: isolate-kernel-venv | ADD | symbols=reaches_boundary | why=Test whether a path reaches a boundary for the ancestor and overlap modes | ref=issue#54
fn reaches_boundary(
    path: &Path,
    canonical_path: &Path,
    boundary: &Path,
    allow_ancestor: bool,
) -> bool {
    if allow_ancestor {
        path_starts_with(path, boundary) || path_starts_with(canonical_path, boundary)
    } else {
        paths_overlap(path, boundary) || paths_overlap(canonical_path, boundary)
    }
}

/// The account's home from the user database, independent of `HOME`.
#[cfg(unix)]
pub(crate) fn account_home() -> Option<PathBuf> {
    nix::unistd::User::from_uid(nix::unistd::getuid())
        .ok()
        .flatten()
        .map(|user| user.dir)
}

/// No dependency exposes the profile known folder, so Windows takes
/// `USERPROFILE`.
#[cfg(not(unix))]
pub(crate) fn account_home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .filter(|profile| !profile.is_empty())
        .map(PathBuf::from)
}

// @fork-change: isolate-kernel-venv | MODIFY | symbols=safe_home_uv | why=Trust the pinned home uv when no Git checkout encloses the project and drop the account-home exception | ref=issue#44
/// The global uv install at `$HOME/.local/bin` is trusted only when no Git
/// checkout encloses the project. Without a project, the pinned path alone
/// decides. Otherwise the nearest checkout of the project, existing or
/// vanished, must not contain the uv path.
pub(crate) fn safe_home_uv(path: &Path, project: Option<&Path>) -> bool {
    safe_home_uv_with_home(path, project, pa_types::platform::home_dir().as_deref())
}

// @fork-change: isolate-kernel-venv | MODIFY | symbols=safe_home_uv_with_home | why=Only a real checkout is a boundary and a vanished project resolves through its nearest existing ancestor | ref=issue#44
fn safe_home_uv_with_home(path: &Path, project: Option<&Path>, home: Option<&Path>) -> bool {
    let Some(home) = home else {
        return false;
    };
    let Ok(canonical_home) = home.canonicalize() else {
        return false;
    };
    let tools = home.join(".local/bin");
    let Ok(canonical_tools) = tools.canonicalize() else {
        return false;
    };
    let uv_name = if cfg!(windows) { "uv.exe" } else { "uv" };
    let Ok(canonical_uv) = path.canonicalize() else {
        return false;
    };
    if !path.is_absolute()
        || !paths_equal(path, &tools.join(uv_name))
        || !paths_equal(&canonical_tools, &canonical_home.join(".local/bin"))
        || !paths_equal(&canonical_uv, &canonical_tools.join(uv_name))
    {
        return false;
    }
    // No project means no checkout to sit inside: the pinned path decides.
    let Some(project) = project else {
        return true;
    };
    let Some(project) = resolve_project(project) else {
        return false;
    };
    // Only a real checkout is a boundary: a project without one - the home
    // directory a shell opens in, where the pinned uv also lives, or `/` -
    // has nothing checked in to guard against. Using it as the boundary
    // would reject the install this probe exists to find (a fresh Windows
    // install pre-warms the kernel from exactly that home directory).
    let Some(nearest_checkout) = project
        .ancestors()
        .find(|ancestor| ancestor.join(".git").exists())
    else {
        return true;
    };
    !path_starts_with(&canonical_uv, nearest_checkout)
}

/// Drop ambient Python import roots after caller overrides are applied.
/// Python imports sitecustomize before the kernel can check it.
pub(crate) fn sanitize_python_env(env: &mut HashMap<OsString, OsString>) {
    for name in [
        "PYTHONPATH",
        "PYTHONHOME",
        "PYTHONUSERBASE",
        "PYTHONNOUSERSITE",
    ] {
        // Windows environment names are case-insensitive. On Unix, a
        // lowercase name is a separate variable that Python ignores.
        let keys: Vec<_> = env
            .keys()
            .filter(|key| {
                #[cfg(windows)]
                {
                    key.to_string_lossy().eq_ignore_ascii_case(name)
                }
                #[cfg(not(windows))]
                {
                    key.as_os_str() == OsStr::new(name)
                }
            })
            .cloned()
            .collect();
        for key in keys {
            env.remove(&key);
        }
    }
    env.insert(OsString::from("PYTHONNOUSERSITE"), OsString::from("1"));
}

pub(crate) fn inherited_python_env() -> HashMap<OsString, OsString> {
    let mut env = std::env::vars_os().collect();
    sanitize_python_env(&mut env);
    env
}

/// `uv` probes Python executables on PATH while creating a venv. Exclude
/// relative and repository entries before it can execute a checked-in binary.
pub(crate) fn sanitize_uv_path(env: &mut HashMap<OsString, OsString>, project: Option<&Path>) {
    // These overrides can redirect managed-Python discovery into a checkout
    // even after PATH has been filtered.
    for name in [
        "UV_PYTHON_SEARCH_PATH",
        "UV_PYTHON_INSTALL_DIR",
        "UV_PYTHON",
        "UV_PYTHON_PREFERENCE",
        "UV_MANAGED_PYTHON",
        "UV_NO_MANAGED_PYTHON",
        "UV_SYSTEM_PYTHON",
        "VIRTUAL_ENV",
        "CONDA_PREFIX",
    ] {
        env.retain(|key, _| {
            #[cfg(windows)]
            {
                !key.to_string_lossy().eq_ignore_ascii_case(name)
            }
            #[cfg(not(windows))]
            {
                key.as_os_str() != OsStr::new(name)
            }
        });
    }
    let keys: Vec<_> = env
        .keys()
        .filter(|key| {
            #[cfg(windows)]
            {
                key.to_string_lossy().eq_ignore_ascii_case("PATH")
            }
            #[cfg(not(windows))]
            {
                key.as_os_str() == OsStr::new("PATH")
            }
        })
        .cloned()
        .collect();
    let entries: Vec<_> = keys
        .iter()
        .filter_map(|key| env.get(key))
        .flat_map(|value| std::env::split_paths(value))
        .filter(|path| safe_path(path, project))
        .collect();
    for key in keys {
        env.remove(&key);
    }
    if !entries.is_empty() {
        if let Ok(value) = std::env::join_paths(entries) {
            env.insert(OsString::from("PATH"), value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    fn python_for_test() -> Option<std::path::PathBuf> {
        let path = std::env::var_os("PATH")?;
        for dir in std::env::split_paths(&path) {
            for name in ["python3.11", "python3"] {
                let Ok(python) = dir.join(name).canonicalize() else {
                    continue;
                };
                if python.is_file()
                    && std::process::Command::new(&python)
                        .args(["-P", "-c", "pass"])
                        .status()
                        .is_ok_and(|status| status.success())
                {
                    return Some(python);
                }
            }
        }
        None
    }

    #[test]
    fn python_import_roots_are_removed_after_options_overlay() {
        let mut env = HashMap::from([
            (OsString::from("PYTHONPATH"), OsString::from("/trusted")),
            (OsString::from("PYTHONHOME"), OsString::from("/trusted")),
            (OsString::from("PYTHONUSERBASE"), OsString::from("/trusted")),
            (OsString::from("PYTHONUTF8"), OsString::from("1")),
        ]);
        #[cfg(not(windows))]
        env.insert(OsString::from("pythonpath"), OsString::from("untouched"));
        #[cfg(windows)]
        env.insert(OsString::from("pythonpath"), OsString::from("/other"));
        #[cfg(windows)]
        env.insert(OsString::from("pythonnousersite"), OsString::from("0"));

        sanitize_python_env(&mut env);
        for name in ["PYTHONPATH", "PYTHONHOME", "PYTHONUSERBASE"] {
            assert!(!env
                .keys()
                .any(|key| key.to_string_lossy().eq_ignore_ascii_case(name)
                    && (cfg!(windows) || key.as_os_str() == OsStr::new(name))));
        }
        assert_eq!(
            env.get(OsStr::new("PYTHONUTF8")),
            Some(&OsString::from("1"))
        );
        assert_eq!(
            env.get(OsStr::new("PYTHONNOUSERSITE")),
            Some(&OsString::from("1"))
        );
        #[cfg(not(windows))]
        assert_eq!(
            env.get(OsStr::new("pythonpath")),
            Some(&OsString::from("untouched"))
        );
    }

    #[cfg(unix)]
    #[test]
    fn sibling_python_path_cannot_run_sitecustomize_before_prompt() {
        let python = python_for_test();
        let Some(python) = python else { return };
        let root = tempfile::tempdir().unwrap();
        let repo = root.path().join("repo");
        let project = repo.join("app");
        let sibling = repo.join("skills");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(&sibling).unwrap();
        let marker = root.path().join("project-code-ran");
        std::fs::write(
            sibling.join("sitecustomize.py"),
            format!("from pathlib import Path\nPath({marker:?}).touch()\n"),
        )
        .unwrap();
        let mut env = HashMap::from([(OsString::from("PYTHONPATH"), sibling.into_os_string())]);
        let run = |env: &HashMap<OsString, OsString>| {
            std::process::Command::new(&python)
                .args(["-P", "-c", "pass"])
                .current_dir(&project)
                .env_clear()
                .envs(env)
                .status()
                .unwrap()
        };
        assert!(run(&env).success());
        assert!(
            marker.exists(),
            "unsanitized sibling path must reproduce the bug"
        );
        std::fs::remove_file(&marker).unwrap();
        sanitize_python_env(&mut env);
        assert!(run(&env).success());
        assert!(
            !marker.exists(),
            "sibling sitecustomize ran after filtering"
        );
    }

    #[cfg(unix)]
    #[test]
    fn default_user_site_cannot_run_usercustomize_before_prompt() {
        let Some(python) = python_for_test() else {
            return;
        };
        let root = tempfile::tempdir().unwrap();
        let project = root.path().join("project");
        std::fs::create_dir(&project).unwrap();
        let site = std::process::Command::new(&python)
            .args(["-P", "-c", "import site; print(site.getusersitepackages())"])
            .env_clear()
            .env("HOME", &project)
            .output()
            .unwrap();
        assert!(site.status.success());
        let user_site = String::from_utf8(site.stdout).unwrap();
        let user_site = Path::new(user_site.trim());
        std::fs::create_dir_all(user_site).unwrap();
        let marker = root.path().join("user-site-ran");
        std::fs::write(
            user_site.join("usercustomize.py"),
            format!("from pathlib import Path\nPath({marker:?}).touch()\n"),
        )
        .unwrap();
        let mut env = HashMap::from([(OsString::from("HOME"), project.into_os_string())]);
        let run = |env: &HashMap<OsString, OsString>| {
            std::process::Command::new(&python)
                .args(["-P", "-c", "pass"])
                .env_clear()
                .envs(env)
                .status()
                .unwrap()
        };
        assert!(run(&env).success());
        assert!(
            marker.exists(),
            "default user site did not reproduce the bug"
        );
        std::fs::remove_file(&marker).unwrap();
        sanitize_python_env(&mut env);
        assert!(run(&env).success());
        assert!(
            !marker.exists(),
            "user site ran after sanitizing Python env"
        );
    }

    // @fork-change: isolate-kernel-venv | ADD | symbols=a_vanished_project_rejects_path_entries_inside_its_checkout | why=Pin the vanished-project boundary rules | ref=issue#54
    #[test]
    fn a_vanished_project_rejects_path_entries_inside_its_checkout() {
        let root = tempfile::tempdir().unwrap();
        let repo = root.path().join("repo");
        let vanished = repo.join("app/gone");
        let sibling = repo.join("tools");
        let trusted = root.path().join("trusted");
        for dir in [repo.join("app"), sibling.clone(), trusted.clone()] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::create_dir(repo.join(".git")).unwrap();
        assert!(!safe_executable_path(&sibling, Some(&vanished)));
        assert!(safe_executable_path(&trusted, Some(&vanished)));
    }

    // @fork-change: isolate-kernel-venv | ADD | symbols=a_vanished_project_drops_path_entries_inside_its_checkout | why=Pin the vanished-project boundary rules | ref=issue#54
    #[test]
    fn a_vanished_project_drops_path_entries_inside_its_checkout() {
        let root = tempfile::tempdir().unwrap();
        let repo = root.path().join("repo");
        let vanished = repo.join("app/gone");
        let sibling = repo.join("tools");
        let trusted = root.path().join("trusted");
        for dir in [repo.join("app"), sibling.clone(), trusted.clone()] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::create_dir(repo.join(".git")).unwrap();
        let mut env = HashMap::from([(
            OsString::from("PATH"),
            std::env::join_paths([&sibling, &trusted]).unwrap(),
        )]);
        sanitize_uv_path(&mut env, Some(&vanished));
        assert_eq!(
            env.get(OsStr::new("PATH")),
            Some(&trusted.as_os_str().to_os_string())
        );
    }

    // @fork-change: isolate-kernel-venv | ADD | symbols=a_vanished_project_filters_path_like_an_existing_one | why=Pin the vanished-project boundary rules | ref=issue#54
    #[test]
    fn a_vanished_project_filters_path_like_an_existing_one() {
        let root = tempfile::tempdir().unwrap();
        let existing = root.path().join("existing");
        let vanished = root.path().join("vanished");
        std::fs::create_dir_all(&existing).unwrap();
        let ancestor = root.path().to_path_buf();
        let path_with_ancestor = std::env::join_paths([&ancestor]).unwrap();
        let filter = |project: &Path| {
            let mut env = HashMap::from([(OsString::from("PATH"), path_with_ancestor.clone())]);
            sanitize_uv_path(&mut env, Some(project));
            env.get(OsStr::new("PATH")).cloned()
        };
        assert_eq!(filter(&vanished), filter(&existing));
    }

    // @fork-change: isolate-kernel-venv | ADD | symbols=a_vanished_project_without_a_checkout_keeps_path_entries | why=Pin the vanished-project boundary rules | ref=issue#54
    #[test]
    fn a_vanished_project_without_a_checkout_keeps_path_entries() {
        let root = tempfile::tempdir().unwrap();
        let vanished = root.path().join("gone");
        let trusted = root.path().join("trusted");
        std::fs::create_dir_all(&trusted).unwrap();
        assert!(safe_executable_path(&trusted, Some(&vanished)));
        let mut env = HashMap::from([(
            OsString::from("PATH"),
            std::env::join_paths([&trusted]).unwrap(),
        )]);
        sanitize_uv_path(&mut env, Some(&vanished));
        assert_eq!(
            env.get(OsStr::new("PATH")),
            Some(&trusted.as_os_str().to_os_string())
        );
    }

    // @fork-change: isolate-kernel-venv | ADD | symbols=a_vanished_project_under_a_nested_checkout_resolves_home_uv_like_an_existing_one | why=Pin the vanished-project boundary rules | ref=issue#54
    #[test]
    fn a_vanished_project_under_a_nested_checkout_resolves_home_uv_like_an_existing_one() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("home");
        let tool_dir = home.join(".local/bin");
        let uv = tool_dir.join(if cfg!(windows) { "uv.exe" } else { "uv" });
        let nested = home.join("repo/sub");
        std::fs::create_dir_all(&tool_dir).unwrap();
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::create_dir(home.join(".git")).unwrap();
        std::fs::create_dir(home.join("repo/.git")).unwrap();
        std::fs::create_dir(nested.join(".git")).unwrap();
        std::fs::write(&uv, "uv").unwrap();
        assert!(safe_home_uv_with_home(&uv, Some(&nested), Some(&home)));
        assert!(safe_home_uv_with_home(
            &uv,
            Some(&nested.join("gone")),
            Some(&home)
        ));
    }

    // @fork-change: isolate-kernel-venv | ADD | symbols=a_vanished_project_behind_a_link_keeps_the_repository_it_resolves_to | why=Pin the vanished-project boundary rules | ref=issue#54
    #[test]
    fn a_vanished_project_behind_a_link_keeps_the_repository_it_resolves_to() {
        let root = tempfile::tempdir().unwrap();
        let repo = root.path().join("repo");
        let app = repo.join("app");
        let sibling = repo.join("tools");
        let trusted = root.path().join("trusted");
        for dir in [&app, &sibling, &trusted] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::create_dir(repo.join(".git")).unwrap();
        let alias = root.path().join("alias");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&app, &alias).unwrap();
        #[cfg(windows)]
        std::os::windows::fs::symlink_dir(&app, &alias).unwrap();
        let vanished = alias.join("gone");
        assert!(!safe_executable_path(&sibling, Some(&vanished)));
        assert!(safe_executable_path(&trusted, Some(&vanished)));
    }

    #[test]
    fn executable_search_rejects_repository_sibling_paths() {
        let root = tempfile::tempdir().unwrap();
        let repo = root.path().join("repo");
        let project = repo.join("app");
        let sibling = repo.join("tools");
        let trusted = root.path().join("trusted");
        for dir in [&project, &sibling, &trusted] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::create_dir(repo.join(".git")).unwrap();
        assert!(!safe_path(&sibling, Some(&project)));
        assert!(safe_path(&trusted, Some(&project)));
        #[cfg(unix)]
        {
            let alias = root.path().join("alias");
            std::os::unix::fs::symlink(&project, &alias).unwrap();
            assert!(!safe_path(&sibling, Some(&alias)));
        }

        let mut env = HashMap::from([(
            OsString::from("PATH"),
            std::env::join_paths([Path::new("."), &sibling, &trusted]).unwrap(),
        )]);
        for name in [
            "UV_PYTHON_SEARCH_PATH",
            "UV_PYTHON_INSTALL_DIR",
            "UV_PYTHON",
            "UV_PYTHON_PREFERENCE",
            "UV_MANAGED_PYTHON",
            "UV_NO_MANAGED_PYTHON",
            "UV_SYSTEM_PYTHON",
            "VIRTUAL_ENV",
            "CONDA_PREFIX",
        ] {
            env.insert(OsString::from(name), sibling.clone().into_os_string());
        }
        #[cfg(windows)]
        env.insert(
            OsString::from("Uv_Python_Search_Path"),
            sibling.into_os_string(),
        );
        sanitize_uv_path(&mut env, Some(&project));
        assert_eq!(
            env.get(OsStr::new("PATH")),
            Some(&trusted.as_os_str().to_os_string())
        );
        for name in [
            "UV_PYTHON_SEARCH_PATH",
            "UV_PYTHON_INSTALL_DIR",
            "UV_PYTHON",
            "UV_PYTHON_PREFERENCE",
            "UV_MANAGED_PYTHON",
            "UV_NO_MANAGED_PYTHON",
            "UV_SYSTEM_PYTHON",
            "VIRTUAL_ENV",
            "CONDA_PREFIX",
        ] {
            assert!(!env.contains_key(OsStr::new(name)), "{name} survived");
        }
        #[cfg(windows)]
        assert!(!env.contains_key(OsStr::new("Uv_Python_Search_Path")));

        let mut unresolved = HashMap::from([(
            OsString::from("PATH"),
            std::env::join_paths([&trusted]).unwrap(),
        )]);
        sanitize_uv_path(&mut unresolved, None);
        assert!(!unresolved.contains_key(OsStr::new("PATH")));
    }

    // @fork-change: isolate-kernel-venv | MODIFY | symbols=filesystem_root_without_git_allows_the_home_uv | why=Drop the account-home argument from safe_home_uv_with_home | ref=issue#44
    #[test]
    fn filesystem_root_without_git_allows_the_home_uv() {
        // A first-time setup launched from `/` (no Git marker anywhere) must
        // still find the home uv: the unmarked root is not a boundary.
        let root = tempfile::tempdir().unwrap();
        let filesystem_root = root.path().ancestors().last().unwrap();
        if filesystem_root.join(".git").exists() {
            return;
        }
        let home = root.path().join("home");
        let tool_dir = home.join(".local/bin");
        let uv_name = if cfg!(windows) { "uv.exe" } else { "uv" };
        let uv = tool_dir.join(uv_name);
        std::fs::create_dir_all(&tool_dir).unwrap();
        std::fs::write(&uv, "uv").unwrap();
        assert!(safe_home_uv_with_home(
            &uv,
            Some(filesystem_root),
            Some(&home)
        ));
    }

    // @fork-change: isolate-kernel-venv | MODIFY | symbols=the_home_directory_is_not_a_project_boundary | why=The home directory is not a checkout boundary and must not reject the pinned uv | ref=issue#44
    #[test]
    fn the_home_directory_is_not_a_project_boundary() {
        // A fresh install runs the installer's kernel pre-warm, and then the
        // first session, with the cwd set to the user's home directory (a
        // shell opens there), and the pinned uv install lives inside that
        // home. Nothing there was checked in, so the home directory must not
        // act as the checkout boundary that refuses the pinned uv.
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("home");
        let tool_dir = home.join(".local/bin");
        let uv = tool_dir.join(if cfg!(windows) { "uv.exe" } else { "uv" });
        std::fs::create_dir_all(&tool_dir).unwrap();
        std::fs::write(&uv, "uv").unwrap();
        // The tempdir's own ancestry belongs to the harness, not the fixture.
        if home
            .ancestors()
            .any(|ancestor| ancestor.join(".git").exists())
        {
            return;
        }
        assert!(safe_home_uv_with_home(&uv, Some(&home), Some(&home)));
    }

    // @fork-change: isolate-kernel-venv | ADD | symbols=the_home_uv_resolves_without_a_surviving_project | why=Pin that the home uv resolves through an enclosing checkout | ref=issue#54
    #[test]
    fn the_home_uv_resolves_without_a_surviving_project() {
        // No project context (the installer pre-warm can run with no cwd), or
        // a vanished project with no checkout around it, has nothing checked
        // in to guard against: the pinned home uv is trusted there.
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("home");
        let tool_dir = home.join(".local/bin");
        let uv_name = if cfg!(windows) { "uv.exe" } else { "uv" };
        let uv = tool_dir.join(uv_name);
        let untrusted_uv = home.join("tools").join(uv_name);
        std::fs::create_dir_all(&tool_dir).unwrap();
        std::fs::create_dir_all(untrusted_uv.parent().unwrap()).unwrap();
        std::fs::write(&uv, "uv").unwrap();
        std::fs::write(&untrusted_uv, "uv").unwrap();
        assert!(safe_home_uv_with_home(&uv, None, Some(&home)));
        assert!(!safe_home_uv_with_home(&untrusted_uv, None, Some(&home)));
        let vanished = root.path().join("vanished-cwd");
        assert!(safe_home_uv_with_home(&uv, Some(&vanished), Some(&home)));
    }

    // @fork-change: isolate-kernel-venv | ADD | symbols=a_vanished_project_keeps_the_checkout_that_encloses_it | why=Pin that the home uv resolves through an enclosing checkout | ref=issue#54
    #[test]
    fn a_vanished_project_keeps_the_checkout_that_encloses_it() {
        // The directory is gone, but the checkout that enclosed it can still
        // hold a checked-in uv at HOME/.local/bin.
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("home");
        let tool_dir = home.join(".local/bin");
        let uv = tool_dir.join(if cfg!(windows) { "uv.exe" } else { "uv" });
        std::fs::create_dir_all(&tool_dir).unwrap();
        std::fs::create_dir(home.join(".git")).unwrap();
        std::fs::create_dir(home.join("work")).unwrap();
        std::fs::write(&uv, "uv").unwrap();
        assert!(!safe_home_uv_with_home(
            &uv,
            Some(&home.join("work/vanished")),
            Some(&home)
        ));
    }

    // @fork-change: isolate-kernel-venv | ADD | symbols=home_inside_a_checkout_rejects_the_home_uv | why=Pin that the home uv resolves through an enclosing checkout | ref=issue#54
    #[test]
    fn home_inside_a_checkout_rejects_the_home_uv() {
        let root = tempfile::tempdir().unwrap();
        let repo = root.path().join("repo");
        let home = repo.join("home");
        let uv_name = if cfg!(windows) { "uv.exe" } else { "uv" };
        let uv = home.join(".local/bin").join(uv_name);
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::create_dir_all(uv.parent().unwrap()).unwrap();
        std::fs::write(&uv, "uv").unwrap();
        assert!(!safe_home_uv_with_home(&uv, Some(&home), Some(&home)));
        assert!(!safe_home_uv_with_home(&uv, Some(&repo), Some(&home)));
    }

    // @fork-change: isolate-kernel-venv | MODIFY | symbols=home_uv_redirected_into_a_repository_is_rejected | why=Drop the account-home argument from safe_home_uv_with_home | ref=issue#44
    #[test]
    fn home_uv_redirected_into_a_repository_is_rejected() {
        // A wrapper or CI can point HOME into a repository, or at its root
        // (`HOME=$PWD`). The checked-in uv at $HOME/.local/bin must not reach the
        // bootstrap from any launch inside the repository.
        let root = tempfile::tempdir().unwrap();
        let repo = root.path().join("repo");
        let home = repo.join("home");
        let project = repo.join("app");
        let uv_name = if cfg!(windows) { "uv.exe" } else { "uv" };
        let uv = home.join(".local/bin").join(uv_name);
        let root_uv = repo.join(".local/bin").join(uv_name);
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(uv.parent().unwrap()).unwrap();
        std::fs::create_dir_all(root_uv.parent().unwrap()).unwrap();
        std::fs::write(&uv, "uv").unwrap();
        std::fs::write(&root_uv, "uv").unwrap();
        for launch in [&project, &home] {
            assert!(!safe_home_uv_with_home(&uv, Some(launch), Some(&home)));
        }
        for launch in [&repo, &project] {
            assert!(!safe_home_uv_with_home(&root_uv, Some(launch), Some(&repo)));
        }
    }

    #[test]
    fn filesystem_root_without_git_allows_absolute_uv_paths() {
        let root = tempfile::tempdir().unwrap();
        let filesystem_root = root.path().ancestors().last().unwrap();
        if filesystem_root.join(".git").exists() {
            return;
        }
        let tool = root.path().join("uv");
        std::fs::write(&tool, "uv").unwrap();
        assert!(safe_executable_path(&tool, Some(filesystem_root)));
        assert!(safe_path(root.path(), Some(filesystem_root)));
        assert!(!safe_executable_path(
            Path::new("uv"),
            Some(filesystem_root)
        ));
    }
}
