use std::collections::HashMap;
use std::sync::RwLock;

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
    V,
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
    grammar(Language::V, "v", &[], &["v"]),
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

/// A grammar a plugin added at runtime. `seq` is the order it was added in, so
/// several added grammars claiming one extension answer in registration order
/// rather than in a map's hash order.
struct Added {
    seq: u64,
    filetypes: Vec<String>,
    language: TsLanguage,
}

/// Grammars a plugin added, by the name `get_parser` takes. Additive only: a
/// compiled-in grammar always answers first, so a plugin cannot shadow one.
#[derive(Default)]
struct Registry {
    next_seq: u64,
    by_name: HashMap<String, Added>,
}

static ADDED: RwLock<Option<Registry>> = RwLock::new(None);

fn with_registry<T>(f: impl FnOnce(&Registry) -> T) -> Option<T> {
    let guard = ADDED.read().unwrap_or_else(|e| e.into_inner());
    guard.as_ref().map(f)
}

fn registry_mut() -> std::sync::RwLockWriteGuard<'static, Option<Registry>> {
    ADDED.write().unwrap_or_else(|e| e.into_inner())
}

/// Adds a grammar for {name}, claiming {filetypes}. What a loader registers,
/// never a way to replace a compiled-in grammar, which keeps built-ins ahead of
/// anything a plugin adds.
pub fn add_grammar(
    name: &str,
    filetypes: &[String],
    language: TsLanguage,
) -> Result<(), &'static str> {
    if Language::from_name(name).is_some() {
        return Err("already a built-in grammar");
    }
    let mut guard = registry_mut();
    let reg = guard.get_or_insert_with(Registry::default);
    let seq = reg.next_seq;
    reg.next_seq += 1;
    reg.by_name.insert(
        name.to_owned(),
        Added {
            seq,
            filetypes: filetypes.to_vec(),
            language,
        },
    );
    Ok(())
}

/// The names a plugin added for {ext}, in registration order. The index plugin
/// appends these after the candidates it maps itself, so an added grammar is a
/// fallback for an extension nobody compiled in, and built-ins keep priority
/// for the extensions they already claim.
pub fn added_for_extension(ext: &str) -> Vec<String> {
    with_registry(|reg| {
        let mut hits: Vec<(&String, u64)> = reg
            .by_name
            .iter()
            .filter(|(_, added)| added.filetypes.iter().any(|ft| ft == ext))
            .map(|(name, added)| (name, added.seq))
            .collect();
        hits.sort_by_key(|(_, seq)| *seq);
        hits.into_iter().map(|(name, _)| name.clone()).collect()
    })
    .unwrap_or_default()
}

/// Whether {name} is a grammar a plugin added, as opposed to a compiled-in one.
pub fn is_added(name: &str) -> bool {
    with_registry(|reg| reg.by_name.contains_key(name)).unwrap_or(false)
}

/// Forgets every added grammar. For tests that must not see another test's.
pub fn forget_added() {
    *registry_mut() = None;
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
            Self::V => tree_sitter_vlang::LANGUAGE.into(),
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
    pub fn parser_language(name: &str) -> Option<TsLanguage> {
        Self::from_name(name)
            .map(|lang| lang.ts_language())
            .or_else(|| with_registry(|reg| reg.by_name.get(name).map(|a| a.language.clone()))?)
    }
}

#[cfg(test)]
mod tests {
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

    // Built-ins keep priority, so a plugin cannot shadow one.
    #[test]
    fn a_built_in_grammar_cannot_be_added_over() {
        assert_eq!(
            super::add_grammar("rust", &[], json_grammar()),
            Err("already a built-in grammar")
        );
        assert_eq!(Language::from_name("rust"), Some(Language::Rust));
        assert!(!super::is_added("rust"));
    }

    #[test]
    fn an_added_grammar_parses_under_its_own_name() {
        super::add_grammar("probe_added", &[], json_grammar()).unwrap();
        assert!(super::is_added("probe_added"));
        let mut parser = Parser::new();
        parser
            .set_language(&Language::parser_language("probe_added").unwrap())
            .unwrap();
        assert!(!parser.parse("{}", None).unwrap().root_node().has_error());
        assert_eq!(Language::from_name("probe_added"), None);
        super::forget_added();
        assert!(!super::is_added("probe_added"));
    }

    // The fallback loop reads candidates in order, so added names for one
    // extension answer in registration order, not in a map's hash order.
    #[test]
    fn added_extensions_answer_in_registration_order() {
        super::add_grammar("probe_first", &[PROBE_EXT.to_owned()], json_grammar()).unwrap();
        super::add_grammar(
            "probe_second",
            &[PROBE_EXT.to_owned()],
            typescript_grammar(),
        )
        .unwrap();
        assert_eq!(
            super::added_for_extension(PROBE_EXT),
            ["probe_first", "probe_second"]
        );
        assert_eq!(super::added_for_extension("rust"), Vec::<String>::new());
        super::forget_added();
        assert!(super::added_for_extension(PROBE_EXT).is_empty());
    }

    // An added grammar claiming a built-in extension is only ever a fallback:
    // the extension still routes to the built-in first.
    #[test]
    fn a_built_in_extension_routes_to_its_built_in_first() {
        super::add_grammar("probe_rs", &["rs".to_owned()], json_grammar()).unwrap();
        assert_eq!(Language::from_extension("rs"), Some(Language::Rust));
        assert_eq!(super::added_for_extension("rs"), ["probe_rs"]);
        super::forget_added();
    }
}
