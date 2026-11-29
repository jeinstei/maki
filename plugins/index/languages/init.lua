-- The extractors plugins supplied for languages index does not ship. Each
-- layer answers with a map of language name to extractor factory, and the maps
-- merge, so a plugin that knows nothing about a name leaves the others alone.
--
-- A factory takes the shared helpers and answers with the extractor table. The
-- layer stores the factory unbuilt, and this module builds it, so a layer that
-- calls `prev(list)` without forwarding the helpers still produces a working
-- extractor.

local collect = maki.api.declare_slot("index.languages", function(list)
  return list
end, { capability = {} })

local supplied = {}

-- Collects again every time. The layers are not a layer over this map but a
-- hook called with it, so nothing is kept from one call to the next: a plugin
-- loaded after an earlier index call registers its extractor when its code
-- loads and is seen on the next one. An index call costs one collect per
-- language, and nothing once the answer is cached in `indexer`.
local function languages(helpers)
  supplied = {}
  for lang, extract in pairs(collect({}) or {}) do
    supplied[lang] = type(extract) == "function" and extract(helpers) or extract
  end
  return supplied
end

return {
  languages = languages,
  extractor = function(name, helpers)
    return languages(helpers)[name]
  end,
}
