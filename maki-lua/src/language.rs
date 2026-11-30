use std::collections::HashMap;
use std::sync::Arc;

use tree_sitter::Language as TsLanguage;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Rust,
    Python,
    TypeScript,
    Tsx,
    JavaScript,
    Gleam,
    Go,
    Html,
    Java,
    C,
    Cpp,
    CSharp,
    Ruby,
    Php,
    Swift,
    Kotlin,
    Scala,
    Bash,
    Lua,
    Elixir,
    Markdown,
    /// The inline half of markdown: emphasis, code spans, links. Markdown
    /// parses blocks only and leaves each paragraph's text to this grammar.
    MarkdownInline,
    Starlark,
    Zig,
    Nix,
    Dart,
    Sql,
    Toml,
    Yaml,
    Containerfile,
    Css,
    Hcl,
    Json,
    Make,
    Clojure,
}

/// One compiled-in grammar. `name` is the tree-sitter name `get_parser` takes,
/// `aliases` are names that mean the same grammar, and `extensions` is only a
/// hint: which extensions route to a grammar, in which order, is the index
/// plugin's policy (`EXT_TO_LANG`), never this table's.
struct Grammar {
    lang: Language,
    name: &'static str,
    aliases: &'static [&'static str],
    extensions: &'static [&'static str],
}

const fn grammar(
    lang: Language,
    name: &'static str,
    aliases: &'static [&'static str],
    extensions: &'static [&'static str],
) -> Grammar {
    Grammar {
        lang,
        name,
        aliases,
        extensions,
    }
}

const GRAMMARS: &[Grammar] = &[
    grammar(Language::Rust, "rust", &[], &["rs"]),
    grammar(Language::Python, "python", &[], &["py", "pyi"]),
    grammar(Language::TypeScript, "typescript", &[], &["ts"]),
    grammar(Language::Tsx, "tsx", &[], &["tsx", "jsx"]),
    grammar(
        Language::JavaScript,
        "javascript",
        &[],
        &["js", "mjs", "cjs"],
    ),
    grammar(Language::Gleam, "gleam", &[], &["gleam"]),
    grammar(Language::Go, "go", &[], &["go"]),
    grammar(Language::Html, "html", &[], &["html", "htm"]),
    grammar(Language::Java, "java", &[], &["java"]),
    grammar(Language::C, "c", &[], &["c", "h"]),
    grammar(
        Language::Cpp,
        "cpp",
        &[],
        &["cpp", "cc", "cxx", "hpp", "hxx", "hh", "ixx"],
    ),
    grammar(Language::CSharp, "c_sharp", &[], &["cs"]),
    grammar(Language::Ruby, "ruby", &[], &["rb", "rake", "gemspec"]),
    grammar(Language::Php, "php", &[], &["php"]),
    grammar(Language::Swift, "swift", &[], &["swift"]),
    grammar(Language::Kotlin, "kotlin", &[], &["kt", "kts"]),
    grammar(Language::Scala, "scala", &[], &["scala", "sc"]),
    grammar(Language::Bash, "bash", &[], &["sh", "bash", "zsh"]),
    grammar(Language::Lua, "lua", &[], &["lua"]),
    grammar(Language::Elixir, "elixir", &[], &["ex", "exs"]),
    grammar(Language::Markdown, "markdown", &[], &["md", "markdown"]),
    grammar(Language::MarkdownInline, "markdown_inline", &[], &[]),
    grammar(Language::Starlark, "starlark", &[], &["bzl"]),
    grammar(Language::Zig, "zig", &[], &["zig"]),
    grammar(Language::Nix, "nix", &[], &["nix"]),
    grammar(Language::Dart, "dart", &[], &["dart"]),
    grammar(Language::Sql, "sql", &[], &["sql"]),
    grammar(Language::Toml, "toml", &[], &["toml"]),
    grammar(Language::Yaml, "yaml", &[], &["yaml", "yml"]),
    grammar(
        Language::Containerfile,
        "containerfile",
        &["dockerfile"],
        &["dockerfile"],
    ),
    grammar(Language::Css, "css", &[], &["css"]),
    grammar(Language::Hcl, "hcl", &[], &["hcl", "tf", "tfvars"]),
    grammar(Language::Json, "json", &[], &["json"]),
    grammar(Language::Make, "make", &[], &["mk"]),
    grammar(
        Language::Clojure,
        "clojure",
        &[],
        &["clj", "cljs", "cljc", "bb"],
    ),
];

/// The code behind a grammar a plugin loaded. Dropping a dylib while a
/// [`TsLanguage`] from it is alive unmaps code that language still points at,
/// so a parser holds a clone for as long as its tree can be read.
#[derive(Clone)]
pub enum Keep {
    /// Holds the `.so` open. The `Arc` is shared with every tree parsed from
    /// it, so `dlclose` runs when the last of them goes.
    #[cfg(feature = "grammars-dylib")]
    Dylib(Arc<libloading::Library>),
    /// A wasm grammar is held by its store, which never unloads, so there is
    /// nothing to keep alive beyond the store.
    #[cfg(feature = "grammars-wasm")]
    Wasm,
    /// A syntactic grammar needs no code kept, so a test registers one.
    #[cfg(test)]
    Test,
}

/// A grammar a plugin loaded. `seq` is the order it was added in, so several
/// added grammars claiming one extension answer in registration order rather
/// than in a map's hash order.
struct Added {
    seq: u64,
    filetypes: Vec<String>,
    language: TsLanguage,
    /// Who loaded it, so unloading that plugin takes its grammars with it and
    /// nobody else's.
    owner: Arc<str>,
    keep: Keep,
}

/// Every grammar in this session that is not compiled in.
///
/// One structure, not several: the names a plugin added and what each claims
/// are the same fact, and a second copy of either is a second thing that can
/// disagree. Built-ins never appear here, so a plugin cannot shadow one.
#[derive(Default)]
pub struct GrammarStore {
    by_name: HashMap<String, Added>,
    /// Filetype aliases a plugin declared with `register`. A registered alias
    /// answers "what did the user say this extension is", while an added
    /// grammar's filetypes answer "what else could read this extension".
    registered: HashMap<String, String>,
    /// Who registered which alias, so unloading a plugin takes its aliases too.
    alias_owner: HashMap<String, Arc<str>>,
    /// Code of grammars that were unloaded but are still mapped. A tree, a
    /// node or a query a Lua value still points into reads that code, and Lua
    /// frees those at its own pace, so `dlclose` waits for the whole state to
    /// go rather than racing the collector.
    retired: Vec<Keep>,
    /// One store per session, not one per grammar: a store's memory holds every
    /// grammar loaded through it, and a session is what a grammar is loaded
    /// into.
    #[cfg(feature = "grammars-wasm")]
    wasm: wasm::Pool,
}

impl GrammarStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Refuses {name} when it is already taken, without loading anything.
    pub fn check_free(&self, name: &str) -> Result<(), String> {
        if Language::from_name(name).is_some() {
            return Err("already a built-in grammar".to_owned());
        }
        if self.by_name.contains_key(name) {
            return Err("a grammar is already registered under this name".to_owned());
        }
        Ok(())
    }

    /// The code behind {name}'s handle, for a parser to hold while the handle
    /// points into it. `None` for a compiled-in grammar, which the binary
    /// holds, and for a wasm grammar, whose store a parser is handed
    /// separately.
    pub fn keep_of(&self, name: &str) -> Option<Keep> {
        self.by_name.get(name).map(|a| a.keep.clone())
    }

    /// The handle to parse {name} with when a plugin supplied it.
    pub fn language_of(&self, name: &str) -> Option<TsLanguage> {
        self.by_name.get(name).map(|a| a.language.clone())
    }

    /// Adds a grammar for {name}, claiming {filetypes}, with {keep} holding its
    /// code. A compiled-in grammar keeps its own name, so the only rule here is
    /// that a name is used once: replacing one would swap the grammar under
    /// every tree already parsed with it.
    pub fn add(
        &mut self,
        name: &str,
        filetypes: &[String],
        language: TsLanguage,
        keep: Keep,
        owner: &Arc<str>,
    ) -> Result<(), &'static str> {
        if Language::from_name(name).is_some() {
            return Err("already a built-in grammar");
        }
        if self.by_name.contains_key(name) {
            return Err("a grammar is already registered under this name");
        }
        let seq = self.by_name.len() as u64;
        self.by_name.insert(
            name.to_owned(),
            Added {
                seq,
                filetypes: filetypes.to_vec(),
                language,
                owner: Arc::clone(owner),
                keep,
            },
        );
        Ok(())
    }

    /// The names a plugin added for {ext}, in registration order. The index
    /// plugin appends these after the candidates it maps itself, so an added
    /// grammar is a fallback for an extension nobody compiled in, and
    /// built-ins keep priority for the extensions they already claim.
    pub fn added_for_extension(&self, ext: &str) -> Vec<String> {
        let mut hits: Vec<(&String, u64)> = self
            .by_name
            .iter()
            .filter(|(_, added)| added.filetypes.iter().any(|ft| ft == ext))
            .map(|(name, added)| (name, added.seq))
            .collect();
        hits.sort_by_key(|(_, seq)| *seq);
        hits.into_iter().map(|(name, _)| name.clone()).collect()
    }

    /// Whether {name} is a grammar a plugin added, not a compiled-in one.
    pub fn is_added(&self, name: &str) -> bool {
        self.by_name.contains_key(name)
    }

    /// The extensions {name} claims, empty when no plugin added it.
    pub fn filetypes_of(&self, name: &str) -> Vec<String> {
        self.by_name
            .get(name)
            .map(|a| a.filetypes.clone())
            .unwrap_or_default()
    }

    /// Declares {filetypes} as another name for {lang}, the way a plugin says
    /// `jsx` is `tsx`.
    pub fn register(&mut self, lang: &str, filetypes: &[String], owner: &Arc<str>) {
        for ft in filetypes {
            self.registered.insert(ft.clone(), lang.to_owned());
            self.alias_owner.insert(ft.clone(), Arc::clone(owner));
        }
    }

    /// The filetypes declared for {lang} with [`Self::register`]. Derived from
    /// the one map rather than kept as a second, so the two cannot disagree.
    pub fn registered_for(&self, lang: &str) -> Vec<String> {
        let mut found: Vec<&String> = self
            .registered
            .iter()
            .filter(|(_, target)| target.as_str() == lang)
            .map(|(ft, _)| ft)
            .collect();
        found.sort();
        found.into_iter().cloned().collect()
    }

    /// The language {filetype} was declared to be, if a plugin declared one.
    pub fn registered_lang(&self, filetype: &str) -> Option<&str> {
        self.registered.get(filetype).map(String::as_str)
    }

    /// Drops every grammar and alias {owner} loaded, so a plugin that unloads
    /// stops answering for names and extensions it brought.
    ///
    /// The grammar's code stays mapped: a tree, node or query a Lua value still
    /// points into reads it, and Lua frees those when its collector gets to
    /// them, which is not here. The [`Keep`] therefore moves to [`Self::retired`]
    /// and `dlclose` waits for the session to end.
    pub fn remove_owner(&mut self, owner: &str) {
        let mut gone = Vec::new();
        self.by_name.retain(|_, added| {
            let keep = added.owner.as_ref() != owner;
            if !keep {
                gone.push(added.keep.clone());
            }
            keep
        });
        self.retired.append(&mut gone);
        self.alias_owner.retain(|ft, who| {
            let keep = who.as_ref() != owner;
            if !keep {
                self.registered.remove(ft);
            }
            keep
        });
    }

    /// A store for a parser to take from this session's pool.
    #[cfg(feature = "grammars-wasm")]
    pub fn take_wasm_store(&mut self) -> Result<tree_sitter::WasmStore, String> {
        self.wasm.take()
    }

    /// Returns a store a parser took, so the next parse finds it idle.
    #[cfg(feature = "grammars-wasm")]
    pub fn give_wasm_store(&mut self, store: tree_sitter::WasmStore) {
        self.wasm.give_back(store);
    }

    /// Loads the wasm grammar at {wasm} as {name}. The [`Keep`] this returns
    /// must outlive every tree parsed with the language.
    #[cfg(feature = "grammars-wasm")]
    pub fn load_wasm(
        &mut self,
        name: &str,
        wasm: &std::path::Path,
        filetypes: &[String],
        owner: &Arc<str>,
    ) -> Result<(), String> {
        let (language, keep) = wasm::load(&mut self.wasm, name, wasm)?;
        check_abi(name, &language)?;
        self.add(name, filetypes, language, keep, owner)
            .map_err(str::to_owned)
    }
}

/// Registers the grammar in the library at {path} under {name}. Only a build
/// with `grammars-dylib` has a loader, and the error says so rather than
/// naming a feature the user cannot see.
///
/// The ABI is checked before the grammar registers: once it is in the
/// registry a parse can reach it, and a mismatched one would misbehave rather
/// than fail.
pub fn load_grammar(
    #[cfg_attr(not(feature = "grammars-dylib"), allow(unused_variables))] store: &mut GrammarStore,
    name: &str,
    path: &std::path::Path,
    filetypes: &[String],
    owner: &Arc<str>,
) -> Result<(), String> {
    #[cfg(feature = "grammars-dylib")]
    {
        // Answered before the file is opened: a built-in name can never be
        // replaced, so there is nothing to load and no symbol to look for.
        store.check_free(name)?;
        let (language, keep) = dylib::open(name, path)?;
        check_abi(name, &language)?;
        store
            .add(name, filetypes, language, keep, owner)
            .map_err(str::to_owned)
    }
    #[cfg(not(feature = "grammars-dylib"))]
    {
        let _ = (name, path, filetypes, owner);
        Err("loading a grammar file needs a build with the 'grammars-dylib' feature".to_owned())
    }
}

/// Refuses a grammar whose language ABI is not exactly the one `Parser` was
/// built for. `Parser::set_language` accepts the whole compatible range and
/// `dlopen` checks nothing, so an ABI from that range but not equal to ours
/// would load and then misbehave.
#[cfg_attr(not(feature = "grammars-dylib"), allow(dead_code))]
fn check_abi(name: &str, language: &TsLanguage) -> Result<(), String> {
    let found = language.abi_version();
    if found == tree_sitter::LANGUAGE_VERSION {
        return Ok(());
    }
    Err(format!(
        "{name}: grammar is ABI {found}, maki's tree-sitter is ABI {}; rebuild the grammar with the matching tree-sitter",
        tree_sitter::LANGUAGE_VERSION
    ))
}

#[cfg(feature = "grammars-dylib")]
mod dylib {
    use std::path::Path;
    use std::sync::Arc;

    use libloading::Library;
    use tree_sitter::Language as TsLanguage;
    use tree_sitter_language::LanguageFn;

    use super::Keep;

    /// Opens {path} and resolves `tree_sitter_<name>`. The library is held by
    /// the returned [`Keep`], because the language it gives points into it and
    /// closing it under a live `Language` is undefined behaviour.
    pub fn open(name: &str, path: &Path) -> Result<(TsLanguage, Keep), String> {
        // SAFETY: opening and symbol lookup move no memory maki owns. What the
        // .so does in a constructor, and what the symbol returns, is trusted
        // the way any code the user chose to load is; the ABI check after this
        // is what keeps a wrong build from parsing.
        unsafe {
            let library =
                Library::new(path).map_err(|e| format!("open {}: {e}", path.display()))?;
            let symbol = format!("tree_sitter_{name}");
            let raw = library
                .get::<unsafe extern "C" fn() -> *const ()>(symbol.as_bytes())
                .map_err(|e| format!("{symbol} not in {}: {e}", path.display()))?;
            let language: TsLanguage = LanguageFn::from_raw(*raw).into();
            drop(symbol);
            Ok((language, Keep::Dylib(Arc::new(library))))
        }
    }
}

/// The wasm store a session's grammars load through. A parser owns the store
/// it is given and frees it with itself, so a store is lent to a parse and
/// taken back (`take_wasm_store` / `give_wasm_store`) to be reused, which is
/// what keeps one instantiated runtime for N grammars rather than one each.
#[cfg(feature = "grammars-wasm")]
mod wasm {
    use std::hash::{Hash, Hasher};
    use std::path::{Path, PathBuf};
    use std::sync::OnceLock;

    use tracing::{debug, warn};
    use tree_sitter::wasmtime::Engine;
    use tree_sitter::{Language as TsLanguage, WasmStore};

    use super::Keep;

    /// Where compiled grammars are kept, one file per source under the cache
    /// directory and the target.
    const CWASM_DIR: &str = "tree-sitter-wasm";
    const CWASM_SUFFIX: &str = "cwasm";

    /// Process-wide, not per session: an engine says what a module compiles
    /// to and holds no grammar, so every session can share one.
    static ENGINE: OnceLock<Engine> = OnceLock::new();
    /// Where compiled grammars are cached. A cache file is a function of the
    /// bytes and the engine, so it is shared across sessions too.
    static CACHE_DIR: OnceLock<Option<PathBuf>> = OnceLock::new();

    fn engine() -> &'static Engine {
        ENGINE.get_or_init(Engine::default)
    }

    /// The stores a session loaded grammars through. A store is handed to a
    /// parser for a parse and returned, because a parser frees the store it
    /// holds. Holding the idle ones here is what keeps one store's memory for
    /// N grammars instead of one instantiated runtime each.
    #[derive(Default)]
    pub(super) struct Pool {
        idle: Vec<WasmStore>,
    }

    impl Pool {
        /// A store: an idle one when there is one, else a new one over the
        /// shared engine. Handing out a fresh store rather than waiting is what
        /// keeps a parse nested inside another's callback from deadlocking
        /// itself on the one thread Lua runs on.
        pub(super) fn take(&mut self) -> Result<WasmStore, String> {
            match self.idle.pop() {
                Some(store) => Ok(store),
                None => {
                    WasmStore::new(engine()).map_err(|e| format!("cannot create a wasm store: {e}"))
                }
            }
        }

        pub(super) fn give_back(&mut self, store: WasmStore) {
            self.idle.push(store);
        }
    }

    /// Loads the side-module {wasm} as {name}, through the session's pool.
    /// The returned [`Keep`] must outlive every tree parsed with the language.
    pub fn load(pool: &mut Pool, name: &str, wasm: &Path) -> Result<(TsLanguage, Keep), String> {
        let bytes = std::fs::read(wasm).map_err(|e| format!("read {}: {e}", wasm.display()))?;
        debug!(grammar = name, path = %wasm.display(), "loading wasm grammar");
        prime_cache(name, wasm, &bytes);
        let mut store = pool.take()?;
        // Handed back even when the load fails: a store holds an instantiated
        // runtime, and one left to drop with the error costs every later load
        // the memory this session would have reused.
        let language = store
            .load_language(name, &bytes)
            .inspect_err(
                |e| warn!(grammar = name, path = %wasm.display(), "cannot load wasm grammar: {e}"),
            )
            .map_err(|e| format!("load {}: {e}", wasm.display()));
        pool.give_back(store);
        Ok((language?, Keep::Wasm))
    }

    /// Compiles {wasm} into its cache file when that is missing, so the next
    /// load starts from the module instead of Cranelift output. A cache that
    /// cannot be written only costs this load, so every failure here is a log
    /// line.
    fn prime_cache(name: &str, wasm: &Path, bytes: &[u8]) {
        let Some(path) = cwasm_path(wasm) else {
            return;
        };
        if path.is_file() {
            return;
        }
        let compiled = match engine().precompile_module(bytes) {
            Ok(compiled) => compiled,
            Err(e) => return warn!(grammar = name, "cannot precompile wasm grammar: {e}"),
        };
        if let Some(dir) = path.parent()
            && let Err(e) = std::fs::create_dir_all(dir)
        {
            return warn!(dir = %dir.display(), "cannot create wasm cache dir: {e}");
        }
        if let Err(e) = maki_storage::atomic_write(&path, &compiled) {
            warn!(path = %path.display(), "cannot write wasm cache: {e}");
        }
    }

    /// Where the compiled form of {wasm} lives, or `None` when the cache
    /// directory cannot be located. The file name carries what makes a
    /// compiled module valid, the engine's own compatibility hash, which
    /// covers the wasmtime version and its config, and the source's path, size
    /// and mtime, so an edited grammar misses the cache rather than loading a
    /// module of the bytes it used to have.
    fn cwasm_path(wasm: &Path) -> Option<PathBuf> {
        let dir = CACHE_DIR.get_or_init(|| {
            Some(
                maki_storage::paths::cache_dir()
                    .ok()?
                    .join(CWASM_DIR)
                    .join(std::env::consts::ARCH),
            )
        });
        let meta = std::fs::metadata(wasm).ok()?;
        let mtime = meta
            .modified()
            .ok()?
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_nanos();
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        engine().precompile_compatibility_hash().hash(&mut hasher);
        (wasm.to_string_lossy(), meta.len(), mtime).hash(&mut hasher);
        Some(
            dir.as_ref()?
                .join(format!("{:016x}.{CWASM_SUFFIX}", hasher.finish())),
        )
    }
}

impl Language {
    pub fn from_name(name: &str) -> Option<Self> {
        GRAMMARS
            .iter()
            .find(|g| g.name == name || g.aliases.contains(&name))
            .map(|g| g.lang)
    }

    pub fn from_extension(ext: &str) -> Option<Self> {
        GRAMMARS
            .iter()
            .find(|g| g.extensions.contains(&ext))
            .map(|g| g.lang)
    }

    /// The name `get_parser` answers to for this grammar.
    pub fn name(&self) -> &'static str {
        GRAMMARS
            .iter()
            .find(|g| g.lang == *self)
            .map_or("", |g| g.name)
    }

    pub fn ts_language(&self) -> TsLanguage {
        match self {
            Self::Rust => tree_sitter_rust::LANGUAGE.into(),
            Self::Python => tree_sitter_python::LANGUAGE.into(),
            Self::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Self::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
            Self::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
            Self::Gleam => tree_sitter_gleam::LANGUAGE.into(),
            Self::Go => tree_sitter_go::LANGUAGE.into(),
            Self::Html => tree_sitter_html::LANGUAGE.into(),
            Self::Java => tree_sitter_java::LANGUAGE.into(),
            Self::C => tree_sitter_c::LANGUAGE.into(),
            Self::Cpp => tree_sitter_cpp::LANGUAGE.into(),
            Self::CSharp => tree_sitter_c_sharp::LANGUAGE.into(),
            Self::Ruby => tree_sitter_ruby::LANGUAGE.into(),
            Self::Php => tree_sitter_php::LANGUAGE_PHP.into(),
            Self::Swift => tree_sitter_swift::LANGUAGE.into(),
            Self::Kotlin => tree_sitter_kotlin_ng::LANGUAGE.into(),
            Self::Scala => tree_sitter_scala::LANGUAGE.into(),
            Self::Bash => tree_sitter_bash::LANGUAGE.into(),
            Self::Lua => tree_sitter_lua::LANGUAGE.into(),
            Self::Elixir => tree_sitter_elixir::LANGUAGE.into(),
            Self::Markdown => tree_sitter_md::LANGUAGE.into(),
            Self::MarkdownInline => tree_sitter_md::INLINE_LANGUAGE.into(),
            Self::Starlark => tree_sitter_starlark::LANGUAGE.into(),
            Self::Zig => tree_sitter_zig::LANGUAGE.into(),
            Self::Nix => tree_sitter_nix::LANGUAGE.into(),
            Self::Dart => tree_sitter_dart::LANGUAGE.into(),
            Self::Sql => tree_sitter_sequel::LANGUAGE.into(),
            Self::Toml => tree_sitter_toml_ng::LANGUAGE.into(),
            Self::Yaml => tree_sitter_yaml::LANGUAGE.into(),
            Self::Containerfile => tree_sitter_containerfile::LANGUAGE.into(),
            Self::Css => tree_sitter_css::LANGUAGE.into(),
            Self::Hcl => tree_sitter_hcl::LANGUAGE.into(),
            Self::Json => tree_sitter_json::LANGUAGE.into(),
            Self::Make => tree_sitter_make::LANGUAGE.into(),
            Self::Clojure => tree_sitter_clojure_orchard::LANGUAGE.into(),
        }
    }

    /// The handle to parse {name} with: the compiled-in grammar first, then one
    /// a plugin added. The one resolution every parse goes through.
    pub fn parser_language(store: &GrammarStore, name: &str) -> Option<TsLanguage> {
        Self::from_name(name)
            .map(|lang| lang.ts_language())
            .or_else(|| store.language_of(name))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use test_case::test_case;
    use tree_sitter::Parser;

    use super::Language;

    const JSX_SOURCE: &str = "export const x = <T a={<B c={d} />} />;";
    const TYPE_ASSERTION_SOURCE: &str = "const x = <T>y;";

    fn parses_cleanly(lang: Language, source: &str) -> bool {
        let mut parser = Parser::new();
        parser.set_language(&lang.ts_language()).unwrap();
        !parser.parse(source, None).unwrap().root_node().has_error()
    }

    #[test_case("tsx")]
    #[test_case("jsx")]
    #[test_case("js")]
    fn extension_parses_jsx(ext: &str) {
        assert!(parses_cleanly(
            Language::from_extension(ext).unwrap(),
            JSX_SOURCE
        ));
    }

    #[test]
    fn tsx_name_parses_jsx() {
        assert!(parses_cleanly(
            Language::from_name("tsx").unwrap(),
            JSX_SOURCE
        ));
    }

    // The TSX grammar reads `<T>` as an unclosed tag, so this also pins down
    // that .ts never gets routed there.
    #[test]
    fn ts_extension_keeps_type_assertions() {
        let ts = Language::from_extension("ts").unwrap();
        assert!(parses_cleanly(ts, TYPE_ASSERTION_SOURCE));
    }

    #[test_case("clj")]
    #[test_case("cljs")]
    #[test_case("cljc")]
    #[test_case("bb")]
    fn clojure_extension_parses_cleanly(ext: &str) {
        assert!(parses_cleanly(
            Language::from_extension(ext).unwrap(),
            "(ns a.b (:require [c.d :as e]))\n(defn f [x] (inc x))"
        ));
    }

    #[test]
    fn every_grammar_has_a_unique_name() {
        let mut names = std::collections::HashSet::new();
        for g in super::GRAMMARS {
            assert!(names.insert(g.name), "{} listed twice", g.name);
        }
    }

    // Every row resolves back to itself, so the table and the enum cannot drift
    // apart. `Language` is not `Hash`, so a list stands in for a set.
    #[test]
    fn the_table_resolves_each_row_back_to_itself() {
        let mut langs = Vec::new();
        for g in super::GRAMMARS {
            assert_eq!(Language::from_name(g.name), Some(g.lang));
            assert_eq!(g.lang.name(), g.name);
            for ext in g.extensions {
                assert_eq!(Language::from_extension(ext), Some(g.lang));
            }
            assert!(!langs.contains(&g.lang), "{:?} listed twice", g.lang);
            langs.push(g.lang);
        }
        assert_eq!(langs.len(), super::GRAMMARS.len());
    }

    fn json_grammar() -> tree_sitter::Language {
        tree_sitter_json::LANGUAGE.into()
    }

    fn typescript_grammar() -> tree_sitter::Language {
        tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()
    }

    const PROBE_EXT: &str = "probe_ext";
    const TEST_OWNER: &str = "test_plugin";

    fn owner() -> Arc<str> {
        Arc::from(TEST_OWNER)
    }

    // Built-ins keep priority, so a plugin cannot shadow one.
    #[test]
    fn a_built_in_grammar_cannot_be_added_over() {
        let mut store = super::GrammarStore::new();
        assert_eq!(
            store.add("rust", &[], json_grammar(), super::Keep::Test, &owner()),
            Err("already a built-in grammar")
        );
        assert_eq!(Language::from_name("rust"), Some(Language::Rust));
        assert!(!store.is_added("rust"));
    }

    // The check answers before a file is touched, so a loader can refuse a
    // taken name without paying for a compile it would throw away.
    #[test]
    fn check_free_names_what_is_taken() {
        let mut store = super::GrammarStore::new();
        store
            .add(
                "probe_added",
                &[],
                json_grammar(),
                super::Keep::Test,
                &owner(),
            )
            .unwrap();
        assert_eq!(
            store.check_free("rust"),
            Err("already a built-in grammar".to_owned())
        );
        assert_eq!(
            store.check_free("probe_added"),
            Err("a grammar is already registered under this name".to_owned())
        );
        assert_eq!(store.check_free("probe_new"), Ok(()));
    }

    #[test]
    fn an_added_grammar_parses_under_its_own_name() {
        let mut store = super::GrammarStore::new();
        store
            .add(
                "probe_added",
                &[],
                json_grammar(),
                super::Keep::Test,
                &owner(),
            )
            .unwrap();
        assert!(store.is_added("probe_added"));
        let mut parser = Parser::new();
        parser
            .set_language(&Language::parser_language(&store, "probe_added").unwrap())
            .unwrap();
        assert!(!parser.parse("{}", None).unwrap().root_node().has_error());
        assert_eq!(Language::from_name("probe_added"), None);
    }

    // The fallback loop reads candidates in order, so added names for one
    // extension answer in registration order, not in a map's hash order.
    #[test]
    fn added_extensions_answer_in_registration_order() {
        let mut store = super::GrammarStore::new();
        store
            .add(
                "probe_first",
                &[PROBE_EXT.to_owned()],
                json_grammar(),
                super::Keep::Test,
                &owner(),
            )
            .unwrap();
        store
            .add(
                "probe_second",
                &[PROBE_EXT.to_owned()],
                typescript_grammar(),
                super::Keep::Test,
                &owner(),
            )
            .unwrap();
        assert_eq!(
            store.added_for_extension(PROBE_EXT),
            ["probe_first", "probe_second"]
        );
        assert_eq!(store.added_for_extension("rust"), Vec::<String>::new());
    }

    // An added grammar claiming a built-in extension is only ever a fallback:
    // the extension still routes to the built-in first.
    #[test]
    fn a_built_in_extension_routes_to_its_built_in_first() {
        let mut store = super::GrammarStore::new();
        store
            .add(
                "probe_rs",
                &["rs".to_owned()],
                json_grammar(),
                super::Keep::Test,
                &owner(),
            )
            .unwrap();
        assert_eq!(Language::from_extension("rs"), Some(Language::Rust));
        assert_eq!(store.added_for_extension("rs"), ["probe_rs"]);
    }

    // Unloading a plugin takes only the grammars it loaded. Another plugin's
    // grammar and every alias it registered stay.
    #[test]
    fn removing_an_owner_leaves_other_owners_alone() {
        let mut store = super::GrammarStore::new();
        let gone = Arc::from("gone");
        let kept = Arc::from("kept");
        store
            .add(
                "probe_gone",
                &[PROBE_EXT.to_owned()],
                json_grammar(),
                super::Keep::Test,
                &gone,
            )
            .unwrap();
        store
            .add(
                "probe_kept",
                &[PROBE_EXT.to_owned()],
                json_grammar(),
                super::Keep::Test,
                &kept,
            )
            .unwrap();
        store.register("probe_gone", &["gone_alias".to_owned()], &gone);
        store.register("probe_kept", &["kept_alias".to_owned()], &kept);

        store.remove_owner("gone");

        assert!(!store.is_added("probe_gone"), "its grammar must go");
        assert!(
            store.is_added("probe_kept"),
            "the other plugin's grammar must stay"
        );
        assert_eq!(store.added_for_extension(PROBE_EXT), ["probe_kept"]);
        assert_eq!(store.registered_lang("gone_alias"), None);
        assert_eq!(store.registered_lang("kept_alias"), Some("probe_kept"));
        assert_eq!(
            store.retired.len(),
            1,
            "the unloaded grammar's code must stay mapped: a tree a Lua value still holds reads it"
        );
    }

    /// A stub grammar, built by `fixtures/build-grammar-fixtures.sh` in
    /// maki-dynamic-language-examples. A compiled grammar is what a real
    /// package ships, so it is built there and kept out of this tree; the stubs
    /// are one-rule grammars, so the whole set is tens of kilobytes.
    ///
    /// A feature build panics without the directory rather than passing: a test
    /// that measures nothing must not read as a pass, which is how the specs in
    /// this repo have failed open before.
    #[cfg(any(feature = "grammars-dylib", feature = "grammars-wasm"))]
    fn fixture(rel: &str) -> std::path::PathBuf {
        let dir = std::env::var_os("MAKI_GRAMMAR_FIXTURES").unwrap_or_else(|| {
            panic!("set MAKI_GRAMMAR_FIXTURES to the built stubs: run fixtures/build-grammar-fixtures.sh in maki-dynamic-language-examples")
        });
        let path = std::path::Path::new(&dir).join(rel);
        assert!(
            path.is_file(),
            "{} is missing: rebuild the stubs with fixtures/build-grammar-fixtures.sh",
            path.display()
        );
        path
    }

    // A grammar file a plugin ships loads, answers under its own name, and
    // parses. The .so exports `tree_sitter_stub`, which is the only name it
    // can register under.
    #[cfg(feature = "grammars-dylib")]
    #[test]
    fn a_grammar_library_loads_and_parses() {
        let lib = fixture("libstub.so");
        let mut store = super::GrammarStore::new();
        super::load_grammar(&mut store, "stub", &lib, &["stub".to_owned()], &owner()).unwrap();
        assert!(store.is_added("stub"));
        assert_eq!(store.filetypes_of("stub"), ["stub"]);
        let mut parser = Parser::new();
        parser
            .set_language(&Language::parser_language(&store, "stub").unwrap())
            .unwrap();
        let tree = parser.parse("hello world\n", None).unwrap();
        assert!(!tree.root_node().has_error());
        // A built-in name is never replaced by a loaded one.
        assert_eq!(
            super::load_grammar(&mut store, "rust", &lib, &[], &owner()),
            Err("already a built-in grammar".to_owned())
        );
        // A file with no such symbol names the symbol, not the library.
        let bad = super::load_grammar(&mut store, "wrong", &lib, &[], &owner()).unwrap_err();
        assert!(bad.contains("tree_sitter_wrong"), "got: {bad}");
    }

    // A grammar built against another ABI loads and would misbehave, because
    // `set_language` accepts the whole compatible range. The check refuses it.
    #[cfg(feature = "grammars-dylib")]
    #[test]
    fn a_grammar_from_another_abi_is_refused() {
        let lib = fixture("libabi_probe.so");
        let mut store = super::GrammarStore::new();
        let err = super::load_grammar(&mut store, "abi_probe", &lib, &[], &owner()).unwrap_err();
        assert!(err.contains("ABI"), "got: {err}");
        assert!(!store.is_added("abi_probe"));
    }

    // A wasm grammar loads through the store and parses. `set_language` needs
    // the store attached first, or it reports `Err(Wasm)`.
    #[cfg(feature = "grammars-wasm")]
    #[test]
    fn a_wasm_grammar_loads_and_parses() {
        let wasm = fixture("stub.wasm");
        let mut grammars = super::GrammarStore::new();
        grammars.load_wasm("stub", &wasm, &[], &owner()).unwrap();
        let language = grammars.language_of("stub").unwrap();
        assert!(language.is_wasm());
        let mut parser = Parser::new();
        parser
            .set_wasm_store(grammars.take_wasm_store().unwrap())
            .unwrap();
        parser.set_language(&language).unwrap();
        let tree = parser.parse("hello world\n", None).unwrap();
        assert!(!tree.root_node().has_error());
    }

    // A grammar a plugin loaded through the real API goes with it on unload,
    // so an extension it claimed stops routing anywhere.
    #[cfg(feature = "grammars-dylib")]
    #[test]
    fn unloading_the_loading_plugin_takes_its_grammar() {
        let host =
            crate::PluginHost::new(std::sync::Arc::new(maki_agent::tools::ToolRegistry::new()))
                .unwrap();
        let lib = fixture("libstub.so");
        host.load_source(
            "grammar_plugin",
            &format!(
                "assert(maki.treesitter.language.add('stub', {{ path = {:?}, filetypes = {{ 'stubx' }} }}))\n\
                 assert(#maki.treesitter.language.filetypes('stubx') == 1, 'loaded grammar must claim the extension')",
                lib.display().to_string()
            ),
        )
        .unwrap();
        const READER: &str = r#"
            local before = #maki.treesitter.language.filetypes("stubx")
            local expected = tonumber(EXPECTED)
            assert(before == expected, ("expected %d names, got %d"):format(expected, before))
        "#;
        host.load_source("reader_plugin", &READER.replace("EXPECTED", "1"))
            .unwrap();
        host.unload("grammar_plugin").unwrap();
        host.load_source("reader_plugin", &READER.replace("EXPECTED", "0"))
            .unwrap();
    }
}
