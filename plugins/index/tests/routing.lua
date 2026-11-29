-- Cross-cutting routing: which name a filetype or extension resolves to, and
-- how the candidate list behaves. Per-language cases live in tests/lang/.

local th = require("maki.test_helpers")
local indexer = require("indexer")
local case = th.case
local eq = th.eq

local function get_lang(filetype)
  return maki.treesitter.language.get_lang(filetype)
end

case("get_lang_extension_falls_back_to_its_grammar", function()
  eq(get_lang("rs"), "rust")
  eq(get_lang("py"), "python")
  eq(get_lang("rb"), "ruby")
end)

case("get_lang_name_wins_over_extension", function()
  eq(get_lang("rust"), "rust")
  eq(get_lang("tsx"), "tsx")
  eq(get_lang("markdown_inline"), "markdown_inline")
end)

case("get_lang_registration_wins", function()
  maki.treesitter.language.register("tsx", "routing_jsx")
  eq(get_lang("routing_jsx"), "tsx")
end)

case("get_lang_unknown_is_nil", function()
  eq(get_lang("no_such_filetype"), nil)
end)

-- A single candidate behaves as it always did: the extension's one grammar.
case("single_candidate_indexes_through_its_grammar", function()
  local out = indexer.index_source("fn main() {}\n", "rust")
  assert(out and out:find("main()", 1, true), "rust should index through its grammar")
end)

-- First clean parse wins, so a candidate that parses the file stops the loop.
case("first_clean_candidate_wins", function()
  local out = indexer.index_source("fn main() {}\n", { "rust", "bash" })
  assert(out and out:find("main()", 1, true), "the first clean candidate should answer")
end)

-- A candidate that parsed with errors is kept as a partial answer while the
-- next candidate is tried, so a grammar that cannot read the file never hides
-- one that can.
case("an_erroring_candidate_falls_through_to_the_next", function()
  local template = "const x = <T>y;\n"
  assert(
    maki.treesitter.get_parser(template, "tsx"):parse()[1]:root():has_error(),
    "tsx must reject a type assertion, or this case proves nothing"
  )
  local out = indexer.index_source(template, { "tsx", "typescript" })
  assert(out and out:find("x", 1, true), "typescript should have answered after tsx failed")
end)

-- No grammar for any candidate is a refusal, never "unsupported language".
case("candidates_without_grammars_are_a_refusal", function()
  local out, err = indexer.index_source("x", { "no_such_grammar", "also_missing" })
  eq(out, nil)
  assert(err and err:find("no language registered", 1, true), "got: " .. tostring(err))
end)

-- bash is not in the HDL corpus, so a get_parser regression there would slip
-- past the snapshot. It is also the one shipped grammar whose scanner is C.
case("bash_still_parses_through_get_parser", function()
  local parser = maki.treesitter.get_parser("f() { echo hi; }\necho $x\n", "bash")
  assert(parser, "bash must still parse")
  local root = parser:parse()[1]:root()
  eq(root:type(), "program")
  assert(not root:has_error(), "bash source should parse cleanly")
end)

-- The gate: only a name the plugin maps may become a require path. A name it
-- does not map has no extractor even when a grammar answers to that name, so
-- the require in extractor_for is never reached with an unmapped name.
case("an_unmapped_name_has_no_extractor_module", function()
  local out, err = indexer.index_source("x", "no_such_grammar")
  eq(out, nil)
  assert(err == "no language registered: no_such_grammar", "got: " .. tostring(err))
end)

-- A missing grammar ends the search with a refusal, matching the shape of a
-- missing extractor: one value and one reason.
case("a_candidate_without_a_grammar_is_a_refusal", function()
  local out, reason = indexer.index_source("x", { "no_such_grammar" })
  eq(out, nil)
  eq(reason, "no language registered: no_such_grammar")
end)

-- The first refusal is kept, which is the candidate order the caller wrote.
case("the_refusal_names_the_first_candidate_tried", function()
  local out, reason = indexer.index_source("x", { "no_such_grammar", "also_missing" })
  eq(out, nil)
  eq(reason, "no language registered: no_such_grammar")
end)

-- A partial answer with nothing in it says the parser choked, not that the file
-- declares nothing.
case("an_empty_partial_answer_is_parse_error_note", function()
  local out = indexer.index_source("const x = <T>y;\n", { "tsx" })
  eq(out, indexer.PARSE_ERROR_NOTE .. "\n")
end)

-- When one candidate refused and another only partly parsed, the answer says so
-- in band, because a partial index is otherwise indistinguishable from a clean
-- one.
case("a_refusal_beside_a_partial_answer_is_marked_partial", function()
  local src = "module 1 { const x = 1; }\nconst y = <T>z;\n"
  local out = indexer.index_source(src, { "no_such_grammar", "tsx" })
  assert(out, "the partial candidate should answer")
  assert(out:find(indexer.PARTIAL_INDEX_NOTE, 1, true), "got: " .. out)
end)
