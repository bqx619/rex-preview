"""Lua 5.1 contract tests for router.lua, init.lua, and block.lua (requires lupa)."""
import sys
from pathlib import Path

try:
    from lupa.lua51 import LuaRuntime
except ImportError:
    print("SKIP tests/lua_contract.py: optional Python package 'lupa' is not installed (run tests/rex_e2e.py for real Rex Lua 5.1 verification)")
    sys.exit(0)

root = Path(__file__).resolve().parents[1]
lua = LuaRuntime(unpack_returned_tuples=True)
lua.globals().REPO_LUA = str(root / "lua") + "/"

lua.execute(r'''
package.path = REPO_LUA .. "?.lua;" .. package.path
calls = {}
events = {}
bindings = {}
rex = {
  fs = {
    exists = function(_) return false end,
    home_dir = function() return "/Users/tester" end,
    stat = function(_) return { kind = "file" } end,
  },
}
local host_id = "local-host-uuid"
function rex.call(name, args)
  table.insert(calls, { name = name, args = args })
  if name == "server.status" then
    return { host_id = host_id }
  end
  if name == "session.list_blocks" then
    local list = {
      { block_id = "block:source", window_id = "window:1", creator_name = "com.superlogical.terminal", host_id = host_id, placement = "placed" },
      { block_id = "block:remote", window_id = "window:1", creator_name = "com.superlogical.terminal", host_id = "remote-host-uuid", placement = "placed" },
    }
    if preview_open then
      table.insert(list, {
        block_id = "block:preview",
        window_id = "window:1",
        layer_id = "layer:1",
        flavor = "org.rexpreview.file",
        host_id = host_id,
        placement = "placed",
      })
    end
    return { blocks = list }
  end
  if name == "session.view" then
    return { windows = { { window_id = "window:1", layers = { { kind = "floating", layer_id = "layer:1" } } } } }
  end
  if name == "com.superlogical.terminal.format" then
    assert(args.args.area.from.tag == "active" and args.args.format == "vt" and args.args.unwrap)
    assert(args.block_id == "block:source")
    return { content = screen }
  end
  if name == "com.superlogical.terminal.process" then
    return { foreground = { cwd = "/Users/tester/proj" }, home = "/Users/tester" }
  end
  if name == "session.new_layer" then
    preview_open = true
    return { block_ids = { "block:preview" }, layer_id = "layer:1" }
  end
  if name == "session.set_layer_state" then
    return { revision = 2 }
  end
  if name == "block.method" then
    return { ok = true }
  end
  return { ok = true }
end
function rex.plugin(args) plugin = args end
function rex.action(args) actions = actions or {}; actions[args.name] = args end
function rex.bind(key, action) bindings[key] = action end
function rex.on(name, fn) events[name] = fn end
''')

m = lua.execute((root / "lua/init.lua").read_text())
lua.globals().M = m

lua.execute(r'''
-- 1. URL / path / location parsing
local p, ln = M.decode_url("file:///tmp/report%20test.md#L42")
assert(p == "/tmp/report test.md" and ln == 42)
p, ln = M.decode_url("/tmp/src/main.rs:12:4")
assert(p == "/tmp/src/main.rs" and ln == 12)
assert(M.decode_url("https://example.org/a.md") == nil)
assert(M.decode_url("file://separate-host/tmp/a.md") == nil)
assert(M.decode_url("file:///tmp/a%00.md") == nil)
assert(M.normalize_path("/a/b/../c/./d.md") == "/a/c/d.md")

-- 2. File type support & per-type disable/enable filtering
assert(M.supported("/tmp/.env.local"))
assert(M.supported("/tmp/report.html"))
assert(M.supported("/tmp/main.rs"))
assert(M.supported("/tmp/data.json"))
assert(M.supported("/tmp/metrics.csv"))
assert(M.supported("/tmp/Makefile"))
assert(not M.supported("/tmp/archive.bin"))
assert(not M.supported("/tmp/report.html", { disabled = { "html" } }))
assert(not M.supported("/tmp/report.htm", { disabled = { "html" } }))
assert(not M.supported("/tmp/metrics.tsv", { disabled = { "csv" } }))
assert(not M.supported("/tmp/main.rs", { disabled = { "rs" } }))
assert(M.supported("/tmp/app.py", { disabled = { "rs" } }))
assert(M.supported("/tmp/schema.prisma", { extra_extensions = { "prisma" } }))

-- 3. Setup registers plugin & actions without registering rex.on in init.lua
M.setup({ binary = "/tmp/rex-preview" })
assert(plugin.module == "rex_preview.block")
assert(plugin.settings.watch_clicks == true)
assert(actions["rex_preview_open"] ~= nil)
assert(actions["rex_preview_pick"] ~= nil)
assert(bindings["cmd+shift+y"] == "rex_preview_screen")
assert(actions.rex_preview_latest and actions.rex_preview_screen)
assert(events["terminal.url_clicked"] == nil)

-- 4. Watch routes local clicks (including host_id == server.status.host_id!), ignores https and remote blocks
M.watch()
local ctx = { session_id = "session:1", block_id = "block:source" }
events["terminal.url_clicked"](ctx, { url = "file:///tmp/report.md#L7" })
local saw_new_layer = false
for _, c in ipairs(calls) do
  if c.name == "session.new_layer" then
    saw_new_layer = true
    assert(c.args.layout.block.flavor == "org.rexpreview.file")
    assert(c.args.layout.block.options.path == "/tmp/report.md")
    assert(c.args.layout.block.options.line == 7)
    assert(c.args.window_id == "window:1")
  end
end
assert(saw_new_layer)

-- 5. Reuse existing floating preview + raise/unminimize via session.set_layer_state
local before_reuse = #calls
events["terminal.url_clicked"](ctx, { url = "relative/note.txt:5" })
local reused_method, raised_layer = false, false
for i = before_reuse + 1, #calls do
  if calls[i].name == "block.method" and calls[i].args.args.path == "/Users/tester/proj/relative/note.txt" then
    reused_method = true
    assert(calls[i].args.args.line == 5)
  end
  if calls[i].name == "session.set_layer_state" and calls[i].args.focus == true then
    raised_layer = true
  end
end
assert(reused_method and raised_layer)

-- 6. Reject remote host block (host_id ~= local host_id)
local r_ok, r_err = M.open({ session_id = "session:1", block_id = "block:remote" }, "/tmp/report.md")
assert(r_ok == nil and r_err:find("Remote"))

-- 7. Ignore external URLs
local before_ext = #calls
events["terminal.url_clicked"](ctx, { url = "https://example.net/file.md" })
assert(#calls == before_ext)

-- 8. Close clears active tracking
preview_open = false
events["block_closed"](ctx, { block_id = "block:preview" })
local before_reopen = #calls
events["terminal.url_clicked"](ctx, { url = "~/notes.md" })
local reopened = false
for i = before_reopen + 1, #calls do
  if calls[i].name == "session.new_layer" then
    assert(calls[i].args.layout.block.options.path == "/Users/tester/notes.md")
    reopened = true
  end
end
assert(reopened)

-- 9. Mixed VT output, duplicate targets, unsupported schemes and disabled extensions.
local cwd = "/Users/tester/proj"
local paths = {
  [cwd .. "/README.md"] = "file", [cwd .. "/src/main.rs"] = "file",
  [cwd .. "/schema.prisma"] = "file", [cwd .. "/metrics.csv"] = "file",
  [cwd .. "/folder.md"] = "dir", ["/Users/tester/notes.md"] = "file",
  ["/tmp/space report.md"] = "file", ["/tmp/other.md"] = "file",
}
rex.fs.stat = function(path) if paths[path] then return {kind = paths[path]} end end
rex.fs.exists = function(path) return paths[path] ~= nil end
screen = table.concat({
  "README.md:8 README.md:8 README.md",
  "b/src/main.rs:55:12:message",
  "schema.prisma metrics.csv folder.md missing.md",
  "【~/notes.md】， \27[33mREADME.md:42-55\27[0m",
  "\27]8;;https://example.org\7/tmp/other.md\27]8;;\7",
  "\27]8;;file://foreign/tmp/other.md\27\\/tmp/other.md\27]8;;\27\\",
  "\27]8;id=abc;file:///tmp/space%20report.md#L7-L13\7README.md\27]8;;\7",
}, "\n")
bindings = {}
M.setup({ disabled = { "csv" }, extra_extensions = { "prisma" }, screen_key = "alt+y", key = "alt+o" })
assert(bindings["alt+y"] == "rex_preview_screen" and bindings["alt+o"] == "rex_preview_pick")
assert(not bindings["cmd+shift+y"])
local picked
rex.ui = { pick = function(spec)
  picked = spec.items
  return picked[3].id
end }
local result = actions.rex_preview_screen.run(ctx)
assert(#picked == 6, #picked)
assert(picked[1].title == "space report.md:7" and picked[1].detail == "markdown · glow")
assert(picked[2].title == "notes.md" and picked[2].subtitle == "~")
assert(picked[3].title == "README.md:42" and picked[3].subtitle == "~/proj")
assert(picked[4].title == "schema.prisma" and picked[4].detail == "file · bat")
assert(picked[5].title == "main.rs:55" and picked[6].title == "README.md:8")
assert(result.reused and result.path == cwd .. "/README.md" and result.line == 42)
rex.ui.pick = function() return nil, "cancelled" end
assert(actions.rex_preview_screen.run(ctx) == nil)
local latest = actions.rex_preview_latest.run(ctx)
assert(latest.path == "/tmp/space report.md" and latest.line == 7)
screen = "README.md:7:3"
local single = actions.rex_preview_screen.run(ctx)
assert(single.line == 7 and single.path == cwd .. "/README.md")
screen = "missing.md folder.md metrics.csv https://example.org/index.md"
local ok, err = pcall(actions.rex_preview_screen.run, ctx)
assert(not ok and tostring(err):find("No supported local files"))
ok, err = pcall(actions.rex_preview_latest.run, { session_id = "session:1", block_id = "block:remote" })
assert(not ok and tostring(err):find("Remote"))
local many = {}
for i = 1, 75 do many[i] = "README.md:" .. i end
local capped = M.router.extract_links_from_vt(table.concat(many, "\n"), {cwd = cwd})
assert(#capped == 50 and capped[1].title == "README.md:75" and capped[50].title == "README.md:26")
bindings = {}
M.setup({ screen_key = false })
assert(next(bindings) == nil)
''')

# Exercise block.lua methods, mode toggles, search, and close
lua.execute(r'''
calls = {}
rex.settings = { binary = "/tmp/rex-preview", theme = "dark", watch_clicks = false }
rex.tui = { style = function(_) return function(s) return s end end }
rex.block_type = function(spec) block = spec end
rex.exec = setmetatable({}, { __call = function(_, argv) last_argv = argv; return { stdout = "fixture" } end })
rex.json = {
  decode = function(_)
    return {
      kind = "markdown",
      renderer = "glow",
      title = "report.md",
      byte_size = 24,
      source_lines = 1,
      row_lines = { 1 },
      rows = { { { text = "Hello Rex Preview" } } },
    }
  end,
}
''')
lua.execute((root / "lua/block.lua").read_text())
lua.execute(r'''
local closed = false
local b = {
  id = "block:preview",
  state = {},
  cache = {},
  options = {},
  after = function(self, _, fn) fn(self) end,
  close = function() closed = true end,
  redraw = function() end,
  set_title = function() end,
  copy = function() end,
}
block.create(b)
block.methods.open_file.run(b, { path = "/tmp/report.md", session_id = "session:1", block_id = "block:preview" })
assert(last_argv[5] == "auto")
block.methods.toggle_diff.run(b)
assert(last_argv[5] == "diff")
block.methods.toggle_raw.run(b)
assert(last_argv[5] == "raw")
local s_res = block.methods.search.run(b, { query = "Hello" })
assert(s_res.matches == 1)
local frame = { width = 80, height = 20, print = function() end, fill = function() end }
block.draw(b, frame)
-- First Esc clears search without closing
local d1 = block.methods.dismiss.run(b)
assert(d1.closed == false and closed == false)
-- Second Esc closes natively via self:close()
local d2 = block.methods.dismiss.run(b)
assert(d2.closed == true and closed == true)
''')

print("PASS Lua contract: URL/location parsing, host_id verification, screen picker, floating layer reuse/raise, block actions")
