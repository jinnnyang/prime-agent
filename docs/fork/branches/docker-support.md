# docker-support

## Status
Planned; adds the currently untracked `Dockerfile` and `.dockerignore` to a dedicated branch. No commits in the 188-commit audit.

## Purpose
Provide a reproducible Docker build and test environment for the fork with the pinned Rust toolchain and kernel dependencies.

## Related issues
- No existing issue or historical commits; the local working tree currently carries the untracked Docker files.

## Behavior contract
- `Dockerfile` builds from `rust:1.98.1-bookworm` and installs the build/test dependencies: git, node, npm, python3, python3-pip, python3-venv, clippy, rustfmt, uv, and xdg-utils.
- The image installs Python 3.11 through uv and sets `/src` as the working directory so kernel bootstrap and Python tests have a consistent environment.
- `.dockerignore` excludes `.git`, `.gitnexus`, `target`, and `*.log` from the build context.
- The container can run `cargo fmt --all --check`, `cargo check --workspace --all-targets`, `cargo clippy --workspace --all-targets -- -D warnings`, and workspace tests without host-specific setup.

## Replaced upstream behavior
- No tracked container definition or ignore file in upstream; builds and tests depended on host-installed Rust, Python, uv, Node, and system tools.

## Implementation boundaries
- Code areas: `Dockerfile`, `.dockerignore`, and container usage notes in docs if added later
- Settings or user-facing controls: Docker base image and pinned toolchain version; installed build/test dependencies and working directory; ignored build-context paths
- What must not be reintroduced: Docker-specific behavior changes in product crates; host-only toolchain assumptions; secrets, logs, or generated artifacts in the image context

## Verification
- Automated tests: Build the image from the repository root, then run `cargo fmt --all --check`, workspace check/clippy, and targeted or full tests inside the container under the pinned toolchain.
- Manual checks: Run the container from a clean context, verify uv and Python 3.11 are available, and confirm the mounted workspace can run kernel bootstrap and test commands.
- Docker checks: The container itself is the Docker verifier; run the commands above with `docker build` and `docker run` against a clean workspace and record the image digest or build result.

## Dependencies and merge order
- Depends on: soft: `publish-fork-releases` for the pinned Rust 1.98.1 toolchain contract
- Merge order: after `publish-fork-releases`; independent of functional branches and recommended early for repeatable validation.

## Rebase notes
- Upstream touchpoints: Root `Dockerfile`, `.dockerignore`, `rust-toolchain.toml` alignment, and workspace build dependencies.
- Known conflict areas: Minimal conflict risk because these are new root files; keep Docker changes out of feature branches and rebuild when the pinned toolchain or dependency set changes.
- Last reviewed upstream commit: `1e2bfc6b2`.
