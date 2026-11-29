-- Grammars a plugin adds at load time, the extensions they claim, and the
-- extractor index uses for them.
--
-- Loaded from spec.lua only when MAKI_REGISTRY_ENV names the grammar fixtures,
-- which only a build with `grammars-dylib` or `grammars-wasm` has. A default
-- build skips every case here rather than fail on a grammar it cannot load.

local th = require("maki.test_helpers")
local case = th.case
local eq = th.eq

local opts = {}
do
  local it = string.gmatch(maki.uv.os_getenv("MAKI_REGISTRY_ENV") or "", "[^\n]+")
  for line in it do
    local key, value = string.match(line, "^([^=]+)=(.*)$")
    opts[key] = value
  end
end

-- The directory holding the grammar fixtures, `lib<name>.so` or `<name>.wasm`,
-- and one a shared library can be mapped from, which this machine's `/tmp` is
-- not. Both absent means no build here can load a grammar.
local fixture = opts.MAKI_REGISTRY_GRAMMARS
local scratch_dir = opts.MAKI_REGISTRY_SCRATCH

local loaders = {}
for name in string.gmatch(opts.MAKI_REGISTRY_LOADERS or "", "[^,]+") do
  loaders[name] = true
end

local function artifact(loader, grammar)
  if loader == "dylib" then
    return maki.fs.joinpath(fixture, "lib" .. grammar .. ".so")
  end
  return maki.fs.joinpath(fixture, grammar .. ".wasm")
end

local UNIQUE = 0
local registered = {}

-- Where a case puts the files it makes: the fixture copies, and a file to
-- index. Every case gets its own, so one cannot see another's leftovers.
local function scratch()
  UNIQUE = UNIQUE + 1
  local made = maki.fs.joinpath(scratch_dir, "case" .. UNIQUE)
  maki.fs.mkdir(made, { recursive = true })
  return made
end

-- A grammar is registered once per session, so its file is copied once and every
-- later case reaches the same entry. The library stays mapped for the session,
-- so the copy stays too.
local function copy(src, name)
  local dst = maki.fs.joinpath(scratch_dir, name)
  local bytes, err = maki.fs.read_bytes(src)
  assert(bytes, err)
  local ok, why = maki.fs.atomic_write(dst, bytes)
  assert(ok, why)
  return dst
end

-- The language a plugin registers. A grammar file exports the symbol for the
-- name it was built as, so the registered name is the grammar's, never a name a
-- case invents. Registering happens once per session, which is how a plugin
-- does it too, so a second case asking for the same grammar reuses it.
local function register(loader, grammar, filetypes)
  if registered[grammar] then
    return
  end
  local path = copy(artifact(loader, grammar), "lib" .. grammar .. (loader == "dylib" and ".so" or ".wasm"))
  local ok, err = maki.treesitter.language.add(grammar, {
    path = path,
    filetypes = { filetypes or grammar },
  })
  assert(ok, err)
  registered[grammar] = true
end

-- The extractor a package supplies for {name}, as a layer on the collect its
-- owning plugin declared. It reports every node it is walked, so a case sees
-- the tree the registered grammar built.
local function supplied(name)
  maki.api.set_slot("index.languages", function(_, list)
    list[name] = {
      extract_nodes = function(node)
        return {
          {
            kind = "node",
            name = node:type(),
            line_start = node:start() + 1,
            line_end = node:end_() + 1,
          },
        }
      end,
      import_separator = "",
    }
    return list
  end)
end

-- What the index tool answers for {path}, through the entry point a user
-- reaches, so the extension routing is the one under test.
local function index_path(path)
  return maki.api.get_tool("index")({ path = path }).llm_output
end

local OCAML_SOURCE = "let f x = x + 1\n"

local function write_fixture(ext)
  local path = maki.fs.joinpath(scratch(), "x." .. ext)
  maki.fs.write(path, OCAML_SOURCE)
  return path
end

if fixture and scratch_dir then
  -- A registered grammar is a fallback, never a replacement: a compiled-in
  -- answer stays first, and a registered one answers only for the filetypes it
  -- claimed. One registration serves every case below, since a grammar is
  -- registered once per session.
  case("a_registered_grammar_is_a_fallback_for_its_filetype", function()
    local loader = loaders.dylib and "dylib" or "wasm"
    register(loader, "ocaml")
    eq(maki.treesitter.language.get_lang("ocaml"), "ocaml")
    eq(maki.treesitter.language.filetypes("ocaml")[1], "ocaml")
    -- A built-in keeps its own extensions; the registry does not answer for them.
    eq(maki.treesitter.language.filetypes("rs")[1], nil)
  end)

  -- A missing grammar is the stock refusal, so a caller falls through to its
  -- next candidate rather than call the language unsupported.
  case("an_unregistered_grammar_keeps_the_refusal", function()
    local out, err = require("indexer").index_source("x", { "registry_absent" })
    eq(out, nil)
    eq(err, "no language registered: registry_absent")
  end)

  -- No file, or a file that is not a library, is refused and registers nothing.
  case("a_missing_grammar_file_is_refused", function()
    local missing = maki.fs.joinpath(scratch_dir, "libregistry_missing.so")
    local ok, err = maki.treesitter.language.add("registry_missing", { path = missing })
    eq(ok, nil)
    assert(err and err:find("registry_missing", 1, true), "got: " .. tostring(err))
    eq(maki.treesitter.get_parser("{}", "registry_missing"), nil)
    eq(#maki.treesitter.language.filetypes("registry_missing"), 0)
  end)

  for _, loader in ipairs({ "dylib", "wasm" }) do
    if loaders[loader] then
      -- OCaml is a grammar maki does not ship and this crate asks for, so a
      -- registration here is additive rather than an alias of a built-in. Its
      -- file exports tree_sitter_ocaml, so that is the name it registers under;
      -- a case cannot invent one, and a plugin would not.
      case("marker_" .. loader, function()
        local written = maki.fs.write(maki.fs.joinpath(scratch_dir, "ran_" .. loader), "1")
        assert(written, "scratch " .. tostring(scratch_dir))
      end)

      -- The grammar parses cleanly, so the node kinds the extractor names are
      -- the grammar's: OCaml has no `value_definition` kind, so an extractor
      -- looking for one finds nothing and the index answers with no entries.
      case("a_registered_" .. loader .. "_grammar_parses", function()
        register(loader, "ocaml")
        local parser = maki.treesitter.get_parser(OCAML_SOURCE, "ocaml")
        assert(parser, "a registered grammar must parse")
        assert(not parser:parse()[1]:root():has_error(), "the fixture parses cleanly")
      end)

      -- The extractor a package supplied is the one that answers, and it is
      -- named `application_expression`, which only this grammar has.
      case("a_registered_" .. loader .. "_extractor_indexes", function()
        register(loader, "ocaml")
        supplied("ocaml")
        local out, err = require("indexer").index_source(OCAML_SOURCE, "ocaml")
        assert(out, err)
        assert(
          out:find("node: application_expression", 1, true),
          "the supplied extractor must have answered, got: " .. tostring(out)
        )
      end)

      -- A plugin that names an extension is routed to by that extension, so
      -- the file indexes instead of being called unsupported. `ml` belongs to
      -- no built-in, so this is the registry speaking.
      case("a_registered_" .. loader .. "_filetype_indexes", function()
        register(loader, "ocaml")
        supplied("ocaml")
        local out = index_path(write_fixture("ml"))
        assert(
          out:find("application_expression", 1, true),
          "an extension a plugin claimed must index, got: " .. tostring(out)
        )
        -- The negative half: nothing claims this one, so it is unsupported.
        eq(
          index_path(maki.fs.joinpath(scratch(), "x.nobodyclaims")),
          "error: Unsupported file type: .nobodyclaims. Use the read tool instead."
        )
      end)
    end
  end
end

th.report()
