use std::path::{Path, PathBuf};

use crate::error::PluginError;

const MANIFEST: &str = "plugin.toml";
const SECTION: &str = "data";

/// The files a package ships beside its Lua.
///
/// A package's entrypoints run as plain chunks and `require` answers with
/// source text, so Lua has no way to name a file of its own. The manifest says
/// where one is, relative to the package root, and the host resolves it here,
/// once, so the Lua side never builds a path out of a directory it cannot see.
#[derive(Debug, Clone, Default)]
pub(crate) struct DataFiles {
    declared: Vec<(String, PathBuf)>,
}

impl DataFiles {
    /// Reads the `[data]` table of the manifest in {root}. A missing manifest
    /// declares nothing, like [`crate::plugin_permissions::load_requested_permissions`],
    /// but a manifest that names a file leaving its package, or names a key
    /// without a string, is refused rather than silently dropped: the package
    /// would otherwise fail later, at the line that asks for the file.
    pub fn load(root: &Path) -> Result<Self, PluginError> {
        let path = root.join(MANIFEST);
        let content = match std::fs::read_to_string(&path) {
            Ok(content) => content,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => {
                return Err(PluginError::Io {
                    path: path.clone(),
                    source: e,
                });
            }
        };
        Self::parse(&content, root, &path)
    }

    fn parse(content: &str, root: &Path, manifest: &Path) -> Result<Self, PluginError> {
        let value: toml::Value =
            toml::from_str(content).map_err(|e| PluginError::PackageManifest {
                path: manifest.to_path_buf(),
                message: e.to_string(),
            })?;
        let Some(section) = value.get(SECTION) else {
            return Ok(Self::default());
        };
        let Some(table) = section.as_table() else {
            return Err(manifest_error(
                manifest,
                format!("[{SECTION}] must be a table"),
            ));
        };
        let mut declared = Vec::with_capacity(table.len());
        for (key, entry) in table {
            let Some(relative) = entry.as_str() else {
                return Err(manifest_error(
                    manifest,
                    format!("[{SECTION}] {key} must be a string path"),
                ));
            };
            declared.push((key.clone(), inside_root(root, relative)?));
        }
        Ok(Self { declared })
    }

    /// The table a package reads as `maki.pack.data`. Paths are handed over as
    /// strings, so a package can pass one straight to `treesitter.language.add`.
    pub fn to_lua(&self, lua: &mlua::Lua) -> mlua::Result<mlua::Table> {
        let table = lua.create_table()?;
        for (key, path) in &self.declared {
            table.set(key.as_str(), path.display().to_string())?;
        }
        Ok(table)
    }
}

/// {relative} resolved against the package root, once it is clear it stays
/// inside it. A package is downloaded code, so a path that climbs out would let
/// its manifest name any file on the machine, which nothing in a manifest does.
fn inside_root(root: &Path, relative: &str) -> Result<PathBuf, PluginError> {
    let base = root.canonicalize().map_err(|source| PluginError::Io {
        path: root.to_path_buf(),
        source,
    })?;
    let resolved = base
        .join(relative)
        .canonicalize()
        .map_err(|source| PluginError::Io {
            path: base.join(relative),
            source,
        })?;
    if !resolved.starts_with(&base) {
        return Err(PluginError::PackageEscape { path: resolved });
    }
    Ok(resolved)
}

fn manifest_error(manifest: &Path, message: String) -> PluginError {
    PluginError::PackageManifest {
        path: manifest.to_path_buf(),
        message,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::DataFiles;

    fn package(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::TempDir::new().unwrap();
        for (rel, content) in files {
            let path = dir.path().join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        }
        dir
    }

    #[test]
    fn a_declared_file_resolves_under_the_package_root() {
        let dir = package(&[
            ("plugin.toml", "[data]\ndylib = \"grammar/libx.so\"\n"),
            ("grammar/libx.so", "x"),
        ]);
        let files = DataFiles::load(dir.path()).unwrap();
        let lua = mlua::Lua::new();
        let table = files.to_lua(&lua).unwrap();
        let path: String = table.get("dylib").unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "x",
            "the path must name the shipped file"
        );
        assert_eq!(
            table.get::<mlua::Value>("absent").unwrap(),
            mlua::Value::Nil
        );
    }

    #[test]
    fn a_file_outside_the_package_is_refused() {
        let dir = package(&[("plugin.toml", "[data]\nx = \"../escape\"\n")]);
        fs::write(dir.path().parent().unwrap().join("escape"), "x").unwrap();
        assert!(matches!(
            DataFiles::load(dir.path()),
            Err(crate::error::PluginError::PackageEscape { .. })
        ));
    }

    #[test]
    fn a_missing_manifest_declares_nothing() {
        let dir = tempfile::TempDir::new().unwrap();
        let lua = mlua::Lua::new();
        let table = DataFiles::load(dir.path()).unwrap().to_lua(&lua).unwrap();
        assert_eq!(table.raw_len(), 0);
    }

    #[test]
    fn a_non_string_entry_is_refused() {
        let dir = package(&[("plugin.toml", "[data]\nx = 3\n")]);
        assert!(DataFiles::load(dir.path()).is_err());
    }
}
