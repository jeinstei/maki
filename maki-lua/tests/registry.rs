//! Registration takes a grammar file, so each loader's cases run in the build
//! that has it. The spec itself is `tests/registry.lua`, which the default
//! build skips because neither a `.so` nor a `.wasm` is there to load.
#![cfg(any(feature = "grammars-dylib", feature = "grammars-wasm"))]

use std::path::PathBuf;
use std::sync::Arc;

use maki_agent::tools::ToolRegistry;
use maki_lua::PluginHost;
use maki_lua::{Permission, PluginPermissions};
use test_case::test_case;

const SPEC: &str = include_str!("../../plugins/index/tests/spec.lua");
/// The tool the spec reaches through `maki.api.get_tool("index")`, which the
/// plugin registers when its `init.lua` loads. A spec is not a plugin, so it
/// loads that entrypoint first, the way a session does.
const INDEX_PLUGIN: &str = include_str!("../../plugins/index/init.lua");
/// A grammar is mapped, so it needs a filesystem mounted executable. This
/// machine mounts `/tmp` noexec, which a test host would otherwise use.
const SCRATCH: &str = "MAKI_REGISTRY_SCRATCH";

/// The grammar fixtures this build can load. A test binary is exactly one
/// feature build, so asking a child cargo for its features would only report
/// what the parent process happened to have.
const LOADERS: &[&str] = &[
    #[cfg(feature = "grammars-dylib")]
    "dylib",
    #[cfg(feature = "grammars-wasm")]
    "wasm",
];

/// A directory under the build dir, which is on the real filesystem.
fn scratch() -> PathBuf {
    let dir = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../.scratch/registry-spec"
    ));
    std::fs::create_dir_all(&dir).expect("scratch dir");
    dir
}

fn spec_env(scratch: &std::path::Path) -> String {
    format!(
        "MAKI_REGISTRY_GRAMMARS={}\nMAKI_REGISTRY_LOADERS={}\n{SCRATCH}={}",
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../plugins/index/tests/grammar"
        ),
        LOADERS.join(","),
        scratch.display()
    )
}

/// The spec reads a grammar file and the one variable naming its fixtures,
/// which is what a package shipping a grammar declares too.
fn permissions() -> PluginPermissions {
    let mut permissions = PluginPermissions::denied();
    permissions.set(Permission::FsRead, true);
    permissions.set(Permission::Env, true);
    permissions.set(Permission::FsWrite, true);
    permissions
}

#[test_case("index", SPEC ; "index_plugin_spec_with_registered_grammars")]
fn plugin_spec(name: &str, spec: &str) {
    // SAFETY: set before the host thread that reads it starts, and this
    // binary has one test.
    let source = spec_env(&scratch());
    unsafe { std::env::set_var("MAKI_REGISTRY_ENV", source) };
    let reg = Arc::new(ToolRegistry::new());
    let host = PluginHost::new(Arc::clone(&reg)).unwrap();
    // A plugin here declares `index.languages` and another layers it, which a
    // host built without the runtime cannot weigh against grants.
    // One plugin owns both the index tool and the spec, because a slot has a
    // single owner: loading them as two would declare `index.languages` twice.
    host.load_source_with_permissions(name, &format!("{INDEX_PLUGIN}\n{spec}"), permissions())
        .unwrap_or_else(|e| panic!("{name} spec failed:\n{e}"));
}
