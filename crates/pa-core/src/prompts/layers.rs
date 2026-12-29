//! Static system-prompt layers assembled into the cache-stable prefix. Layers must never
//! contain session-specific values (the cache-safety guard test pins the boundary).

pub const CORE_LAYER: &str = include_str!("layers/core.md");
pub const USAGE_LAYER: &str = include_str!("layers/usage.md");
pub const OPINIONATED_LAYER: &str = include_str!("layers/opinionated.md");
// @fork-change: native-windows-runtime | ADD | symbols=WINDOWS_PWSH_LAYER | why=Include the Windows-only pwsh prompt layer | ref=base:1e2bfc6b2
/// Windows-only layer (appended after the last static layer when the host
/// compiles for Windows and the `python_repl` tool is selected).
pub const WINDOWS_PWSH_LAYER: &str = include_str!("layers/windows-pwsh.md");

/// Source file of one layer (breakdown provenance).
#[must_use]
pub fn layer_source(name: &str) -> Option<&'static str> {
    match name {
        "core" => Some("prompts/layers/core.md"),
        "usage" => Some("prompts/layers/usage.md"),
        "opinionated" => Some("prompts/layers/opinionated.md"),
        // @fork-change: native-windows-runtime | ADD | symbols=layer_source | why=Route the windows-pwsh layer name to its source file | ref=base:1e2bfc6b2
        "windows-pwsh" => Some("prompts/layers/windows-pwsh.md"),
        "model-prompts" => Some("prompts/layers/model_prompts.toml"),
        _ => None,
    }
}
