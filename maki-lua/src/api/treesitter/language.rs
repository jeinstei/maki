use std::path::Path;
use std::sync::{Arc, Mutex};

use maki_lua_macro::{lua_fn, lua_table};
use mlua::{Lua, Table, Value as LuaValue};

use crate::api::util::pair::{Pair, err_pair};
use crate::language::{GrammarStore, Language};

const STORE_POISONED: &str = "grammar store poisoned";
const WASM_EXT: &str = "wasm";

/// The grammar store, locked. The lock outlives every caller's borrow, so a
/// function reads one snapshot rather than relocking per lookup.
fn locked(
    store: &Arc<Mutex<GrammarStore>>,
) -> mlua::Result<std::sync::MutexGuard<'_, GrammarStore>> {
    store
        .lock()
        .map_err(|_| mlua::Error::runtime(STORE_POISONED))
}

/// Registers {lang} for use with tree-sitter.
/// Call this to confirm a language grammar is available, or to load one from a
/// file. Like `vim.treesitter.language.add`.
///
/// A compiled-in grammar needs no `path`. A grammar file is loaded by its
/// extension: a `.so` exporting `tree_sitter_<lang>` needs a build with the
/// `grammars-dylib` feature, and a `.wasm` a build with `grammars-wasm`. The
/// grammar must be built against the same tree-sitter language ABI as maki,
/// because the loader refuses one that is not rather than parse with it.
///
/// A shared object stays mapped for the session. maki cannot unload it while
/// anything parses with it, and code it runs has maki's own privileges, so load
/// only a grammar you built or trust. A wasm grammar runs sandboxed and a trap
/// in it is an error rather than a crash.
///
/// @param lang string Language name, e.g. `"rust"`.
/// @param opts table? `{ path = "/abs/libx.so", filetypes = { "x" } }`. The filetypes are what an extension routes to once registered.
/// @return (boolean?, string?) `true`, or nil plus an error saying why not.
/// @example
/// local ok, err = maki.treesitter.language.add("mygrammar", { path = "/abs/libmygrammar.so", filetypes = { "myg" } })
#[lua_fn]
fn add(
    _lua: &Lua,
    #[ctx] store: Arc<Mutex<GrammarStore>>,
    #[ctx] plugin: Arc<str>,
    lang: String,
    opts: Option<Table>,
) -> mlua::Result<Pair<bool>> {
    let Some(opts) = opts else {
        return Ok(available(&*locked(&store)?, &lang));
    };
    let Some(path) = path_of(&opts)? else {
        return Ok(available(&*locked(&store)?, &lang));
    };
    let filetypes: Vec<String> = match opts.get::<LuaValue>("filetypes")? {
        LuaValue::Nil => Vec::new(),
        LuaValue::String(s) => vec![s.to_str()?.to_owned()],
        LuaValue::Table(tbl) => tbl
            .sequence_values::<String>()
            .collect::<mlua::Result<_>>()?,
        other => {
            return Err(mlua::Error::runtime(format!(
                "add: filetypes must be a string or a table, got {}",
                other.type_name()
            )));
        }
    };
    let mut locked_store = locked(&store)?;
    let added = load_any(
        &mut locked_store,
        &lang,
        Path::new(&path),
        &filetypes,
        &plugin,
    );
    Ok(match added {
        Ok(()) => (Some(true), None),
        Err(e) => err_pair(e),
    })
}

/// The format is the file's own extension, so a package ships whichever one it
/// built and `add` needs no flag saying which.
fn load_any(
    store: &mut GrammarStore,
    lang: &str,
    path: &Path,
    filetypes: &[String],
    plugin: &Arc<str>,
) -> Result<(), String> {
    // Answered before the file is looked at: a name that is already taken can
    // never be loaded over, and compiling a module to discard it afterwards
    // would cost a Cranelift run for an error that was knowable up front.
    store.check_free(lang)?;
    if path.extension().and_then(|e| e.to_str()) == Some(WASM_EXT) {
        #[cfg(feature = "grammars-wasm")]
        return store.load_wasm(lang, path, filetypes, plugin);
        #[cfg(not(feature = "grammars-wasm"))]
        return Err(
            "loading a wasm grammar needs a build with the 'grammars-wasm' feature".to_owned(),
        );
    }
    crate::language::load_grammar(store, lang, path, filetypes, plugin)
}

/// The languages a plugin registered for {filetype}, in the order they were
/// registered. A plugin adds an extension by adding a grammar that claims it,
/// and the index tool asks here for an extension no compiled-in grammar maps.
/// Empty when none does.
///
/// @param filetype string Filetype or extension, e.g. `"foo"`.
/// @return (string[]) Language names, empty when no plugin registered one.
/// @example
/// local names = maki.treesitter.language.filetypes("foo")
#[lua_fn]
fn filetypes(
    lua: &Lua,
    #[ctx] store: Arc<Mutex<GrammarStore>>,
    filetype: String,
) -> mlua::Result<Table> {
    let names = locked(&store)?.added_for_extension(&filetype);
    let tbl = lua.create_table()?;
    for (i, name) in names.iter().enumerate() {
        tbl.raw_set(i + 1, name.as_str())?;
    }
    Ok(tbl)
}

/// The answer to `add` for a grammar that is already there.
fn available(store: &GrammarStore, lang: &str) -> Pair<bool> {
    match Language::parser_language(store, lang) {
        Some(_) => (Some(true), None),
        None => err_pair(format!("language not found: {lang}")),
    }
}

/// The file `add` was asked to load, if any. A value that is neither is a
/// mistake, not a missing option.
fn path_of(opts: &Table) -> mlua::Result<Option<String>> {
    match opts.get::<LuaValue>("path")? {
        LuaValue::Nil => Ok(None),
        LuaValue::String(s) => Ok(Some(s.to_str()?.to_owned())),
        other => Err(mlua::Error::runtime(format!(
            "add: path must be a string, got {}",
            other.type_name()
        ))),
    }
}

/// Associates {lang} with one or more filetypes, so you can look up the right
/// parser language for a given filetype later with `get_lang()`.
///
/// @param lang string Language name.
/// @param filetype string|table A single filetype string or an array of filetype strings.
/// @example
/// maki.treesitter.language.register("tsx", { "tsx", "jsx" })
#[lua_fn]
fn register(
    _lua: &Lua,
    #[ctx] store: Arc<Mutex<GrammarStore>>,
    #[ctx] plugin: Arc<str>,
    lang: String,
    filetype: LuaValue,
) -> mlua::Result<()> {
    let filetypes: Vec<String> = match filetype {
        LuaValue::String(s) => vec![s.to_str()?.to_owned()],
        LuaValue::Table(tbl) => {
            let mut v = Vec::new();
            for pair in tbl.sequence_values::<String>() {
                v.push(pair?);
            }
            v
        }
        other => {
            return Err(mlua::Error::runtime(format!(
                "register: expected string or table, got {}",
                other.type_name()
            )));
        }
    };
    locked(&store)?.register(&lang, &filetypes, &plugin);
    Ok(())
}

/// Looks up the tree-sitter language name for {filetype}.
/// Returns the registered language, then the name itself when a grammar answers
/// to it, then the grammar an extension parses as, so `"rs"` answers `"rust"`
/// the way Neovim's `get_lang` accepts a file extension. Returns nil when
/// nothing matches.
///
/// @param filetype string Filetype or extension to look up, e.g. `"ts"` or `"rs"`.
/// @return (string|nil) Language name, or nil.
/// @example
/// maki.treesitter.language.register("tsx", { "tsx", "jsx" })
/// local lang = maki.treesitter.language.get_lang("jsx") -- "tsx"
/// local rust = maki.treesitter.language.get_lang("rs") -- "rust"
#[lua_fn]
fn get_lang(
    _lua: &Lua,
    #[ctx] store: Arc<Mutex<GrammarStore>>,
    filetype: String,
) -> mlua::Result<Option<String>> {
    let store = locked(&store)?;
    if let Some(lang) = store.registered_lang(&filetype) {
        return Ok(Some(lang.to_owned()));
    }
    if Language::parser_language(&store, &filetype).is_some() {
        return Ok(Some(filetype));
    }
    Ok(Language::from_extension(&filetype).map(|lang| lang.name().to_owned()))
}

/// Returns all filetypes that have been registered for {lang}.
///
/// @param lang string Language name.
/// @return (table) Array of filetype strings.
/// @example
/// local fts = maki.treesitter.language.get_filetypes("tsx")
/// -- { "tsx", "jsx" }
#[lua_fn]
fn get_filetypes(
    lua: &Lua,
    #[ctx] store: Arc<Mutex<GrammarStore>>,
    lang: String,
) -> mlua::Result<Table> {
    let fts = locked(&store)?.registered_for(&lang);
    let tbl = lua.create_table()?;
    for (i, ft) in fts.iter().enumerate() {
        tbl.raw_set(i + 1, ft.as_str())?;
    }
    Ok(tbl)
}

/// Returns metadata about the grammar for {lang}.
/// Useful for debugging or discovering which node types and fields a grammar defines.
///
/// @param lang string Language name.
/// @return (table) Table with keys `abi_version` (integer), `node_types` (string[]), `fields` (string[]).
/// @example
/// local info = maki.treesitter.language.inspect("lua")
/// print("ABI: " .. info.abi_version)
/// for _, nt in ipairs(info.node_types) do print(nt) end
#[lua_fn]
fn inspect(lua: &Lua, lang: String) -> mlua::Result<Table> {
    let language = Language::from_name(&lang)
        .ok_or_else(|| mlua::Error::runtime(format!("language not found: {lang}")))?
        .ts_language();

    let tbl = lua.create_table()?;
    tbl.raw_set("abi_version", language.abi_version())?;

    let node_types = lua.create_table()?;
    let count = language.node_kind_count();
    let mut idx = 1usize;
    for id in 0..count as u16 {
        if let Some(name) = language.node_kind_for_id(id) {
            node_types.raw_set(idx, name)?;
            idx += 1;
        }
    }
    tbl.raw_set("node_types", node_types)?;

    let fields = lua.create_table()?;
    let field_count = language.field_count();
    let mut fidx = 1usize;
    for id in 1..=field_count as u16 {
        if let Some(name) = language.field_name_for_id(id) {
            fields.raw_set(fidx, name)?;
            fidx += 1;
        }
    }
    tbl.raw_set("fields", fields)?;

    Ok(tbl)
}

lua_table! {
    /// Language registry for tree-sitter grammars.
    ///
    /// Mirrors `vim.treesitter.language`. Use these functions to register grammars,
    /// map filetypes to languages, and inspect available node types.
    ///
    /// ```lua
    /// maki.treesitter.language.add("lua")
    /// maki.treesitter.language.register("lua", "luau")
    /// ```
    extend "maki.treesitter.language" => fn language_fns(
        store: Arc<Mutex<GrammarStore>>,
        plugin: Arc<str>,
    ), DOCS [
        add(store, plugin),
        register(store, plugin),
        get_lang(store),
        get_filetypes(store),
        filetypes(store),
        inspect,
    ]
}

pub(crate) fn create_language_module(
    lua: &Lua,
    store: Arc<Mutex<GrammarStore>>,
    plugin: Arc<str>,
) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    language_fns(&t, lua, store, plugin)?;
    Ok(t)
}
