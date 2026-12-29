-- Rex Preview: native Lua custom block plugin & command palette actions.
-- Requires Rex Server 1.1.0-preview.4+. No PTY, shell, or browser process.
local M = {}

local THIS_DIR = debug.getinfo(1, "S").source:gsub("^@", ""):match("^(.*[/\\])") or ""

local function load_router()
  local ok, r = pcall(require, "rex_preview.router")
  if ok and type(r) == "table" then return r end
  ok, r = pcall(require, "router")
  if ok and type(r) == "table" then return r end
  return assert(dofile(THIS_DIR .. "router.lua"))
end

local router = load_router()
local active = {}
local saved_opts = {}

local function find_binary(explicit)
  if type(explicit) == "string" and explicit ~= "" then return explicit end
  local home = (rex.fs and rex.fs.home_dir and rex.fs.home_dir()) or os.getenv("HOME") or ""
  local candidates = {
    THIS_DIR .. "bin/rex-preview",
    "/opt/homebrew/bin/rex-preview",
    "/usr/local/bin/rex-preview",
    home .. "/.cargo/bin/rex-preview",
  }
  for _, p in ipairs(candidates) do
    if rex.fs and rex.fs.exists and rex.fs.exists(p) then
      return p
    end
  end
  return THIS_DIR .. "bin/rex-preview"
end

local function invoke_file(ctx, value, extra_opts)
  local call_opts = {
    active_map = active,
    bounds = (extra_opts and extra_opts.bounds) or saved_opts.bounds or router.DEFAULT_BOUNDS,
    disabled = (extra_opts and extra_opts.disabled) or saved_opts.disabled,
    extra_extensions = (extra_opts and extra_opts.extra_extensions) or saved_opts.extra_extensions,
    mode = extra_opts and extra_opts.mode,
    allow_any = extra_opts and extra_opts.allow_any,
    from_plugin = extra_opts and extra_opts.from_plugin,
    call_open_method = extra_opts and extra_opts.call_open_method,
  }
  return router.open(ctx, value, call_opts)
end

function M.setup(opts)
  opts = opts or {}
  saved_opts = opts
  local filter = { disabled = opts.disabled, extra_extensions = opts.extra_extensions }
  if not rex.plugin then
    error("Rex Preview requires Rex Server 1.1.0-preview.4+", 0)
  end

  local watch_clicks = opts.watch_clicks ~= false
  local settings = {
    binary = find_binary(opts.binary),
    theme = opts.theme or "dark",
    watch_clicks = watch_clicks,
    bounds = opts.bounds or router.DEFAULT_BOUNDS,
  }
  if type(opts.disabled) == "table" then
    settings.disabled = opts.disabled
  end
  if type(opts.extra_extensions) == "table" then
    settings.extra_extensions = opts.extra_extensions
  end

  rex.plugin{
    name = "rex_preview",
    module = "rex_preview.block",
    settings = settings,
  }

  rex.action{
    name = "rex_preview_open",
    title = "Preview File",
    category = "Preview",
    keywords = "preview file markdown diff glow delta bat env json csv float",
    description = "Open a file in a native floating preview block",
    args = { path = "string?", mode = "string?" },
    run = function(ctx, args)
      local path = args and args.path
      if (not path or path == "") and rex.ui and rex.ui.input then
        local entered = rex.ui.input{
          title = "Preview File",
          placeholder = "/absolute/path/or/relative/file.md",
          confirm = "Preview",
        }
        if not entered or entered == "" then return nil end
        path = entered
      end
      local result, err = invoke_file(ctx, path, { mode = args and args.mode })
      if not result then error(tostring(err), 0) end
      return result
    end,
  }

  rex.action{
    name = "rex_preview_pick",
    title = "Preview File in Directory…",
    category = "Preview",
    keywords = "preview pick browse markdown diff code json csv env float",
    description = "Pick a supported file in the current terminal directory to preview",
    args = {},
    run = function(ctx)
      if not (rex.ui and rex.ui.pick) then
        error("Interactive picker requires Rex client UI", 0)
      end
      local cwd, items, src = router.list_cwd_files(ctx, filter)
      if not items or #items == 0 then
        error("No supported files found in " .. tostring(cwd or "current directory"), 0)
      end
      local chosen = rex.ui.pick{
        title = "Preview File",
        placeholder = "Filter files in " .. (cwd:match("([^/]+)$") or cwd),
        items = items,
      }
      if not chosen then return nil end
      local result, err = invoke_file(src, chosen)
      if not result then error(tostring(err), 0) end
      return result
    end,
  }

  local function preview_screen(ctx, latest)
    local src, items, issue = router.list_screen_links(ctx, filter)
    if not items then error(tostring(issue), 0) end
    if #items == 0 then error("No supported local files found on screen", 0) end
    local chosen = items[1].id
    if not latest and #items > 1 then
      if not (rex.ui and rex.ui.pick) then
        error("Use rex_preview_latest without a Rex client UI", 0)
      end
      local why, detail
      chosen, why, detail = rex.ui.pick{
        title = "Preview Link on Screen",
        placeholder = "Filter files by name or path",
        items = items,
      }
      if why == "unsupported" or why == "no_client" then
        error("Use rex_preview_latest without a Rex client UI", 0)
      end
      if why and why ~= "cancelled" then error(detail or why, 0) end
      if not chosen then return nil end
    end
    local result, err = invoke_file(src, chosen)
    if not result then error(tostring(err), 0) end
    return result
  end

  rex.action{
    name = "rex_preview_screen",
    title = "Preview Link on Screen…",
    category = "Preview",
    keywords = "preview pick file link screen terminal",
    description = "Choose a file on the active terminal screen or open the only match",
    args = {},
    run = function(ctx) return preview_screen(ctx, false) end,
  }
  rex.action{
    name = "rex_preview_latest",
    title = "Preview Latest Link",
    category = "Preview",
    keywords = "preview latest last file link screen terminal",
    description = "Open the first file on the newest matching terminal line",
    args = {},
    run = function(ctx) return preview_screen(ctx, true) end,
  }

  local screen_key = opts.screen_key
  if screen_key == nil then screen_key = "cmd+shift+y" end
  if type(screen_key) == "string" and screen_key ~= "" and screen_key ~= opts.key then
    rex.bind(screen_key, "rex_preview_screen")
  end
  if type(opts.key) == "string" and opts.key ~= "" then
    rex.bind(opts.key, "rex_preview_pick")
  end

  return M
end

--- Standalone event listener (for `rex do watch.lua --all` or Lua contract tests).
--- Note: When installed via `rex.plugin`, block.lua listens automatically unless
--- `watch_clicks = false` is configured.
function M.watch(opts)
  opts = opts or {}
  rex.on("terminal.url_clicked", function(ctx, ev)
    local v = ev and ev.url
    if type(v) == "string" and not (v:match("^%a[%w+.-]*:") and v:sub(1, 7) ~= "file://") then
      invoke_file(ctx, v, opts)
    end
  end)
  rex.on("block_closed", function(_, ev)
    if not ev then return end
    for key, id in pairs(active) do
      if id == ev.block_id then active[key] = nil end
    end
  end)
  return M
end

M.open = invoke_file
M.decode_url = router.decode_url
M.supported = router.supported
M.split_location = router.split_location
M.normalize_path = router.normalize_path
M.router = router

return M
