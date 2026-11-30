use std::sync::{Arc, Mutex};

use crate::language::{GrammarStore, Keep};
use maki_lua_macro::{lua_class, lua_fn};
use mlua::{Function, Lua, Result as LuaResult, Table, Value as LuaValue};
use tree_sitter::{Language as TsLanguage, Parser, Tree};

use super::tree::LuaTree;

pub(crate) struct LuaLanguageTree {
    tree: Option<Arc<Tree>>,
    /// The session's grammars. A wasm language needs its store for the parse
    /// and hands it back afterwards; no other grammar keeps one, so a build
    /// without the wasm loader never reads it.
    #[cfg_attr(not(feature = "grammars-wasm"), allow(dead_code))]
    store: Arc<Mutex<GrammarStore>>,
    /// `None` for a compiled-in grammar, whose code the binary holds. A
    /// plugin grammar's handle points into code this keeps loaded.
    keep: Option<Arc<Keep>>,
    source: Arc<str>,
    lang_name: Arc<str>,
    lang: TsLanguage,
}

impl LuaLanguageTree {
    pub(crate) fn new(
        source: Arc<str>,
        lang_name: Arc<str>,
        lang: TsLanguage,
        keep: Option<Keep>,
        store: Arc<Mutex<GrammarStore>>,
    ) -> Self {
        Self {
            tree: None,
            store,
            keep: keep.map(Arc::new),
            source,
            lang_name,
            lang,
        }
    }

    fn tree_of(&self, tree: Arc<Tree>) -> LuaTree {
        LuaTree::new(tree, self.keep.clone())
    }

    /// Lets a wasm grammar's parser reach its store. Called before
    /// `set_language`, which answers [`LanguageError::Wasm`] for a wasm
    /// language under a parser that never saw one.
    #[cfg(feature = "grammars-wasm")]
    fn attach_wasm_store(&self, parser: &mut Parser) -> Result<(), mlua::Error> {
        if !self.lang.is_wasm() {
            return Ok(());
        }
        let store = self
            .store
            .lock()
            .map_err(|_| mlua::Error::runtime("grammar store poisoned"))?
            .take_wasm_store()
            .map_err(mlua::Error::runtime)?;
        parser
            .set_wasm_store(store)
            .map_err(|e| mlua::Error::runtime(format!("failed to set wasm store: {e}")))
    }

    fn ensure_parsed(&mut self) -> Result<Arc<Tree>, mlua::Error> {
        if let Some(ref tree) = self.tree {
            return Ok(Arc::clone(tree));
        }
        let mut parser = Parser::new();
        #[cfg(feature = "grammars-wasm")]
        self.attach_wasm_store(&mut parser)?;
        // A grammar loaded from a file points into code nothing else keeps:
        // the parser holds the library until its tree is built, and the
        // LanguageTree holds it for as long as any node of that tree is read.
        let _loaded = &self.keep;
        // Every path below this point hands the store back, whatever it decides,
        // because a store that goes with the parser instead is instantiated
        // memory the session never sees again.
        let outcome = parser
            .set_language(&self.lang)
            .map_err(|e| mlua::Error::runtime(format!("failed to set language: {e}")))
            .and_then(|()| {
                parser
                    .parse(self.source.as_bytes(), None)
                    .ok_or_else(|| mlua::Error::runtime("parse returned no tree"))
            });
        #[cfg(feature = "grammars-wasm")]
        if let Some(store) = parser.take_wasm_store()
            && let Ok(mut grammars) = self.store.lock()
        {
            grammars.give_wasm_store(store);
        }
        let tree = Arc::new(outcome?);
        self.tree = Some(Arc::clone(&tree));
        Ok(tree)
    }
}

/// Parses the source and returns a table containing the resulting Tree.
/// The tree is cached, so calling this again is cheap.
///
/// @param range table Unused. Accepted for API compatibility.
/// @return (table) Array with one Tree element.
/// @example
/// local trees = parser:parse()
/// local root = trees[1]:root()
#[lua_fn]
fn parse(lua: &Lua, this: &mut LuaLanguageTree, range: Option<LuaValue>) -> LuaResult<Table> {
    let _ = range;
    let tree = this.ensure_parsed()?;
    let result = lua.create_table()?;
    result.raw_set(1, this.tree_of(Arc::clone(&tree)))?;
    Ok(result)
}

/// Returns the language name this parser was created with.
///
/// @return (string) Language name, e.g. `"lua"`.
#[lua_fn]
fn lang(_lua: &Lua, this: &LuaLanguageTree) -> LuaResult<String> {
    Ok(this.lang_name.to_string())
}

/// Returns child LanguageTrees for injected languages.
/// Not yet implemented, always returns an empty table.
///
/// @return (table) Empty table.
#[lua_fn]
fn children(lua: &Lua, this: &LuaLanguageTree) -> LuaResult<Table> {
    let _ = this;
    lua.create_table()
}

/// Returns all parsed trees as a table (at most one for now).
/// Returns an empty table if `parse()` has not been called yet.
///
/// @return (table) Array of Tree.
#[lua_fn]
fn trees(lua: &Lua, this: &LuaLanguageTree) -> LuaResult<Table> {
    let result = lua.create_table()?;
    if let Some(ref tree) = this.tree {
        let tree = Arc::clone(tree);
        result.raw_set(1, this.tree_of(tree))?;
    }
    Ok(result)
}

/// Returns the source string this parser was created with.
///
/// @return (string) The original source text.
#[lua_fn]
fn source(_lua: &Lua, this: &LuaLanguageTree) -> LuaResult<String> {
    Ok(this.source.to_string())
}

/// Checks whether the parse tree is still valid.
/// Not yet implemented, always returns true.
///
/// @param exclude_children boolean Unused.
/// @param range table Unused.
/// @return (boolean) Always true.
#[lua_fn]
fn is_valid(
    _lua: &Lua,
    this: &LuaLanguageTree,
    exclude_children: Option<LuaValue>,
    range: Option<LuaValue>,
) -> LuaResult<bool> {
    let _ = (this, exclude_children, range);
    Ok(true)
}

/// Calls {fn} with `(tree, nil)` for the parsed tree.
/// Triggers a parse if the tree has not been parsed yet.
///
/// @param fn function Callback receiving `(Tree, nil)`.
/// @return
/// @example
/// parser:for_each_tree(function(tree, _)
///   print(tree:root():type())
/// end)
#[lua_fn]
fn for_each_tree(_lua: &Lua, this: &mut LuaLanguageTree, r#fn: Function) -> LuaResult<()> {
    let tree = this.ensure_parsed()?;
    r#fn.call::<()>((this.tree_of(tree), LuaValue::Nil))?;
    Ok(())
}

/// Returns the regions this parser covers.
/// Not yet implemented, always returns a table with one empty region.
///
/// @return (table) Array with one empty table.
#[lua_fn]
fn included_regions(lua: &Lua, this: &LuaLanguageTree) -> LuaResult<Table> {
    let _ = this;
    let result = lua.create_table()?;
    result.raw_set(1, lua.create_table()?)?;
    Ok(result)
}

/// Checks whether this parser covers the given {range}.
/// Not yet implemented, always returns true.
///
/// @param range table Range to check (currently unused).
/// @return (boolean) Always true.
#[lua_fn]
fn contains(_lua: &Lua, this: &LuaLanguageTree, range: LuaValue) -> LuaResult<bool> {
    let _ = (this, range);
    Ok(true)
}

/// Drops the cached parse tree and frees its memory.
/// After calling this, the next `parse()` will re-parse from scratch.
///
/// @return
#[lua_fn]
fn destroy(_lua: &Lua, this: &mut LuaLanguageTree) -> LuaResult<()> {
    this.tree = None;
    Ok(())
}

lua_class! {
    /// Manages parsing of a source string for a single language.
    ///
    /// Obtained from `maki.treesitter.get_parser()` or `maki.treesitter.get_string_parser()`.
    /// Call `:parse()` to get the syntax tree, then use `:root()` on the tree to start walking nodes.
    ///
    /// ```lua
    /// local parser, err = maki.treesitter.get_parser(source, "lua")
    /// if not err then
    ///   local trees = parser:parse()
    ///   local root = trees[1]:root()
    /// end
    /// ```
    "maki.treesitter.LanguageTree" => LuaLanguageTree, DOCS [parse, lang, children, trees, source, is_valid, for_each_tree, included_regions, contains, destroy]
}
