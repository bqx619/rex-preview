-- Shared file routing, URL/path decoding, host verification, and floating layer
-- management for Rex Preview. Used by init.lua (actions), block.lua (plugin
-- click listener), and watch.lua (optional standalone CLI listener).
local M = {}

M.FLAVOR = "org.rexpreview.file"
M.DEFAULT_BOUNDS = { 0.08, 0.06, 0.84, 0.88 }

local EXT_CATEGORY = {
  md = "markdown", markdown = "markdown", mdx = "markdown",
  diff = "diff", patch = "diff",
  json = "json", jsonc = "json",
  csv = "csv", tsv = "csv",
  html = "html", htm = "html",
  yaml = "yaml", yml = "yaml",
  toml = "toml",
  log = "log",
  txt = "text", text = "text",
  rs = "code", ts = "code", tsx = "code", js = "code", jsx = "code", mjs = "code", cjs = "code",
  py = "code", go = "code", lua = "code",
  sh = "code", bash = "code", zsh = "code", fish = "code",
  c = "code", h = "code", cpp = "code", cc = "code", hpp = "code",
  java = "code", kt = "code", swift = "code", rb = "code", php = "code",
  sql = "code", css = "code", scss = "code", xml = "code", svg = "code",
  vue = "code", svelte = "code", zig = "code", nix = "code", tf = "code",
  proto = "code", graphql = "code", ini = "code", conf = "code", cfg = "code",
}

local NAME_CATEGORY = {
  makefile = "code", dockerfile = "code", justfile = "code",
  rakefile = "code", gemfile = "code", podfile = "code", vagrantfile = "code",
  [".gitignore"] = "code", [".gitattributes"] = "code", [".editorconfig"] = "code",
  readme = "text", changelog = "text", license = "text", copying = "text",
  authors = "text", notice = "text",
}

local cached_host_id = nil
local cached_hostnames = nil

local function get_local_host_id()
  if cached_host_id ~= nil then
    return cached_host_id or nil
  end
  if not rex or not rex.call then return nil end
  local ok, status = pcall(rex.call, "server.status", {})
  if ok and type(status) == "table" and type(status.host_id) == "string" and status.host_id ~= "" then
    cached_host_id = status.host_id
    return cached_host_id
  end
  cached_host_id = false
  return nil
end

local function get_local_hostnames()
  if cached_hostnames ~= nil then return cached_hostnames end
  local names = { [""] = true, localhost = true }
  if rex and rex.exec then
    local ok, res = pcall(rex.exec, { "hostname" }, { timeout = 1 })
    if ok and res and res.ok and type(res.stdout) == "string" then
      local full = res.stdout:gsub("%s+$", ""):lower()
      if full ~= "" then
        names[full] = true
        local short = full:match("^([^%.]+)")
        if short and short ~= "" then
          names[short] = true
          names[short .. ".local"] = true
        end
      end
    end
  end
  cached_hostnames = names
  return names
end

local function percent_decode(path)
  if path:find("%%[^%x]") or path:find("%%%x[^%x]") or path:find("%%%x?$") then
    return nil
  end
  local decoded = path:gsub("%%(%x%x)", function(h)
    return string.char(tonumber(h, 16))
  end)
  if decoded:find("[%z\r\n]") then return nil end
  return decoded
end

--- Normalizes dot segments (`/.` and `/..`) in an absolute POSIX path.
function M.normalize_path(path)
  if type(path) ~= "string" or path:sub(1, 1) ~= "/" then return nil end
  local parts = {}
  for seg in path:gmatch("[^/]+") do
    if seg == ".." then
      if #parts > 0 then table.remove(parts) end
    elseif seg ~= "." then
      parts[#parts + 1] = seg
    end
  end
  return "/" .. table.concat(parts, "/")
end

local function path_exists(path)
  if rex and rex.fs and rex.fs.exists then
    local ok, ex = pcall(rex.fs.exists, path)
    if ok then return ex == true end
  end
  return false
end

local function is_directory(path)
  if rex and rex.fs and rex.fs.stat then
    local ok, st = pcall(rex.fs.stat, path)
    if ok and type(st) == "table" then
      return st.kind == "dir" or st.kind == "directory" or st.is_dir == true
    end
  end
  return false
end

--- Strips optional `:line[:col]` or `#L<line>` suffix, returning `path, line`.
function M.split_location(raw)
  if type(raw) ~= "string" then return nil, nil end
  local base, line = raw:match("^(.-)#L(%d+)[%-L%d]*$")
  if not base then base, line = raw:match("^(.-):(%d+):%d+$") end
  if not base then base, line = raw:match("^(.-):(%d+)%-%d+$") end
  if not base then base, line = raw:match("^(.-):(%d+)$") end
  if base and base ~= "" and not (raw:sub(1, 1) == "/" and path_exists(raw)) then
    return base, tonumber(line)
  end
  return raw, nil
end

--- Decodes a `file://` URL or absolute POSIX path into `(abs_path, line)`.
function M.decode_url(value)
  if type(value) ~= "string" or value == "" or value:find("[%z\r\n]") then
    return nil, nil
  end
  local line = nil
  if value:sub(1, 7) == "file://" then
    local stripped, frag_line = M.split_location(value)
    value = stripped or value
    line = frag_line
    local authority, path = value:match("^file://([^/]*)(/.*)$")
    if not path then return nil, nil end
    local auth_lower = authority:lower()
    if auth_lower ~= "" and auth_lower ~= "localhost" then
      local local_names = get_local_hostnames()
      if not local_names[auth_lower] then
        -- Never guess remote host identities from a displayed URL.
        return nil, nil
      end
    end
    local decoded = percent_decode(path)
    if not decoded then return nil, nil end
    local clean, colon_line = M.split_location(decoded)
    return M.normalize_path(clean or decoded), line or colon_line
  end
  if value:match("^%a[%w+.-]*:") then
    return nil, nil
  end
  local clean, colon_line = M.split_location(value)
  if not clean or clean:sub(1, 1) ~= "/" or clean:find("[%z\r\n]") then
    return nil, nil
  end
  return M.normalize_path(clean), colon_line
end

local function normalize_entry(item)
  if type(item) ~= "string" then return nil end
  local lower = item:lower()
  if lower == ".env" or lower == "env" or lower == ".env.*" then return "env" end
  if lower == ".gitignore" or lower == ".gitattributes" or lower == ".editorconfig" then
    return lower
  end
  return lower:gsub("^%.", "")
end

local function build_set(list)
  local set = {}
  if type(list) ~= "table" then return set end
  for k, v in pairs(list) do
    if type(k) == "number" and type(v) == "string" then
      local norm = normalize_entry(v)
      if norm and norm ~= "" then set[norm] = true end
    elseif type(k) == "string" and v == true then
      local norm = normalize_entry(k)
      if norm and norm ~= "" then set[norm] = true end
    end
  end
  return set
end

function M.file_category(path)
  if type(path) ~= "string" or path == "" then return nil, nil, nil end
  local name = (path:match("([^/]+)$") or ""):lower()
  if name == ".env" or name:sub(1, 5) == ".env." then
    return "env", "env", name
  end
  if NAME_CATEGORY[name] then
    return NAME_CATEGORY[name], nil, name
  end
  local ext = name:match("%.([^%.]+)$")
  if ext and EXT_CATEGORY[ext] then
    return EXT_CATEGORY[ext], ext, name
  end
  return nil, ext, name
end

local CATEGORY_RENDERER = { markdown = "glow", diff = "delta", json = "jq", csv = "xan" }

local function renderer_hint(path)
  local category, ext = M.file_category(path)
  local renderer = ext ~= "jsonc" and CATEGORY_RENDERER[category] or "bat"
  return (category or "file") .. " · " .. renderer
end

--- Checks whether `path` is supported and not disabled.
--- `filter` may be `{ disabled = {...}, extra_extensions = {...} }` or a plain
--- list of extra extensions for backward compatibility.
function M.supported(path, filter)
  if type(path) ~= "string" or path == "" then return false end
  local disabled_list = nil
  local extra_list = nil
  if type(filter) == "table" then
    if filter.disabled ~= nil or filter.extra_extensions ~= nil then
      disabled_list = filter.disabled
      extra_list = filter.extra_extensions
    else
      extra_list = filter
    end
  end

  local category, ext, name = M.file_category(path)
  local disabled = build_set(disabled_list)
  if (category and disabled[category]) or (ext and disabled[ext]) or (name and disabled[name]) then
    return false
  end

  if category then return true end
  if ext then
    local extra = build_set(extra_list)
    if extra[ext] then return true end
  end
  return false
end

local function resolve_home(proc)
  if type(proc) == "table" and type(proc.home) == "string" and proc.home:sub(1, 1) == "/" then
    return proc.home
  end
  if rex and rex.fs and rex.fs.home_dir then
    local ok, h = pcall(rex.fs.home_dir)
    if ok and type(h) == "string" and h:sub(1, 1) == "/" then
      return h
    end
  end
  local env_home = os.getenv("HOME")
  if type(env_home) == "string" and env_home:sub(1, 1) == "/" then
    return env_home
  end
  return nil
end

local function resolve_terminal_cwd(session_id, block_id)
  local proc = rex.call("com.superlogical.terminal.process", {
    session_id = session_id,
    block_id = block_id,
    args = {},
  })
  if type(proc) == "table" then
    local fg = proc.foreground
    if type(fg) == "table" and type(fg.cwd) == "string" and fg.cwd:sub(1, 1) == "/" then
      return fg.cwd, proc
    end
    for _, anc in ipairs(proc.ancestors or {}) do
      if type(anc) == "table" and type(anc.cwd) == "string" and anc.cwd:sub(1, 1) == "/" then
        return anc.cwd, proc
      end
    end
  end
  local pwd_res = rex.call("com.superlogical.terminal.pwd", {
    session_id = session_id,
    block_id = block_id,
    args = {},
  })
  if type(pwd_res) == "table" and type(pwd_res.pwd) == "string" then
    local decoded = M.decode_url(pwd_res.pwd)
    if decoded then return decoded, proc end
  end
  return nil, proc
end

function M.resolve_source(ctx)
  local session_id = (ctx and ctx.session_id) or (rex and rex.session_id)
  local block_id = (ctx and ctx.block_id) or (rex and rex.block_id)
  if not session_id then
    return nil, "Run from a Rex session"
  end
  local result, err = rex.call("session.list_blocks", { session_id = session_id })
  if not result then return nil, err end
  local entries = result.blocks or result
  if block_id then
    for _, b in ipairs(entries) do
      if b.block_id == block_id and b.window_id then
        return {
          session_id = session_id,
          block_id = block_id,
          window_id = b.window_id,
          listed = b,
          entries = entries,
        }
      end
    end
  end
  -- Fallback: active window in session view when invoked from palette without block_id
  local view = rex.call("session.view", { session_id = session_id })
  if type(view) == "table" and view.active_window_id then
    local win_id = view.active_window_id
    for _, w in ipairs(view.windows or {}) do
      if w.window_id == win_id then
        local fb = w.focused_block_id
        for _, b in ipairs(entries) do
          if b.block_id == fb then
            return {
              session_id = session_id,
              block_id = fb,
              window_id = win_id,
              listed = b,
              entries = entries,
            }
          end
        end
        return {
          session_id = session_id,
          block_id = fb,
          window_id = win_id,
          listed = {},
          entries = entries,
        }
      end
    end
  end
  return nil, "Cannot identify source Rex window"
end

function M.is_remote_block(listed)
  if type(listed) ~= "table" then return false end
  if listed.remote == true or listed.placement == "detached" then
    return true
  end
  if listed.host and type(listed.host) == "string" and listed.host ~= "" then
    return true
  end
  if type(listed.host_id) == "string" and listed.host_id ~= "" then
    local local_id = get_local_host_id()
    if local_id and listed.host_id ~= local_id then
      return true
    end
  end
  return false
end

-- Screen scans resolve every relative path against one terminal snapshot.
function M.resolve_path(src, value, dirs)
  if type(value) ~= "string" or value == "" or value:find("[%z\r\n]") then
    return nil, nil, "Invalid file path"
  end
  if value:sub(1, 7) == "file://" or value:sub(1, 1) == "/" then
    return M.decode_url(value)
  end
  -- Split before testing for URI schemes so README.md:12 is a filename.
  local clean, line = M.split_location(value)
  if clean:match("^%a[%w+.-]*:") then return nil, nil, "Not a file link" end
  if not dirs then
    local cwd, proc
    if src and src.block_id then cwd, proc = resolve_terminal_cwd(src.session_id, src.block_id) end
    dirs = { cwd = cwd, home = resolve_home(proc) }
  end
  if clean:sub(1, 2) == "~/" or clean == "~" then
    if not dirs.home then return nil, nil, "Cannot resolve home directory" end
    return M.normalize_path(dirs.home .. clean:sub(2)), line
  end
  if dirs.cwd then return M.normalize_path(dirs.cwd .. "/" .. clean), line end
  return nil, nil, "Unsupported or unresolved file path"
end

local function floating_layers(src)
  local view = rex.call("session.view", { session_id = src.session_id })
  local ids = {}
  for _, window in ipairs(view and view.windows or {}) do
    if window.window_id == src.window_id then
      for _, layer in ipairs(window.layers or {}) do
        if layer.kind == "floating" then ids[layer.layer_id] = true end
      end
    end
  end
  return ids
end

function M.open(ctx, value, opts)
  opts = opts or {}
  local src, err = M.resolve_source(ctx)
  if not src then return nil, err end
  if M.is_remote_block(src.listed) then
    return nil, "Remote source not resolved"
  end

  local path, line, perr = M.resolve_path(src, value)
  if not path then return nil, perr or "Unsupported or unresolved file path" end
  if is_directory(path) then
    return nil, "Directories are not previewed here"
  end
  if not opts.allow_any and not M.supported(path, {
    disabled = opts.disabled,
    extra_extensions = opts.extra_extensions,
  }) then
    return nil, "Unsupported or disabled file type: " .. (path:match("([^/]+)$") or path)
  end

  local active = opts.active_map
  local key = src.session_id .. ":" .. src.window_id
  local old_id = active and active[key] or nil
  local old_layer_id = nil

  -- A split created by 'rex block new' is independent of floating previews.
  local found_old, floats
  for _, b in ipairs(src.entries or {}) do
    if b.window_id == src.window_id and b.flavor == M.FLAVOR and not M.is_remote_block(b) then
      floats = floats or floating_layers(src)
      if floats[b.layer_id] then
        found_old = found_old or b
        if b.block_id == old_id then
          found_old = b
          break
        end
      end
    end
  end

  if found_old then
    old_id = found_old.block_id
    old_layer_id = found_old.layer_id
    local ok = rex.call("block.method", {
      session_id = src.session_id,
      block_id = old_id,
      method = "open_file",
      args = {
        path = path,
        line = line,
        mode = opts.mode,
        origin = src.block_id,
        session_id = src.session_id,
        block_id = old_id,
      },
    })
    if ok and ok.ok ~= false then
      if old_layer_id then
        -- Unminimize, raise to front, and focus in one atomic revision.
        local raised = rex.call("session.set_layer_state", {
          session_id = src.session_id,
          layer_id = old_layer_id,
          state = "normal",
          focus = true,
        })
        if not raised then
          rex.call("session.focus_block", { session_id = src.session_id, block_id = old_id })
        end
      else
        rex.call("session.focus_block", { session_id = src.session_id, block_id = old_id })
      end
      if active then active[key] = old_id end
      return { block_id = old_id, layer_id = old_layer_id, reused = true, path = path, line = line }
    end
    if active then active[key] = nil end
  elseif active then
    active[key] = nil
  end

  local bounds = opts.bounds or M.DEFAULT_BOUNDS
  local label = path:match("([^/]+)$") or "Preview"
  local block_opts = {
    path = path,
    origin = src.block_id,
    session_id = src.session_id,
  }
  if line then block_opts.line = line end
  if opts.mode then block_opts.mode = opts.mode end

  local layer, problem = rex.call("session.new_layer", {
    session_id = src.session_id,
    window_id = src.window_id,
    bounds = bounds,
    focus = true,
    layout = {
      block = {
        flavor = M.FLAVOR,
        label = label,
        options = block_opts,
      },
    },
  })
  if not layer then return nil, problem end

  local target = layer.block_ids and layer.block_ids[1]
  if not target then return nil, "Rex did not return the new block ID" end

  -- When spawned from the plugin's own event client, immediately disown the new
  -- block so the attached Rex app client owns and sizes it right away.
  if opts.from_plugin then
    pcall(rex.call, "session.disown_block", {
      session_id = src.session_id,
      block_ids = { target },
    })
  end

  -- Also invoke open_file for older shims or mock harnesses that inspect block.method.
  if opts.call_open_method then
    local ok, issue = rex.call("block.method", {
      session_id = src.session_id,
      block_id = target,
      method = "open_file",
      args = {
        path = path,
        line = line,
        mode = opts.mode,
        origin = src.block_id,
        session_id = src.session_id,
        block_id = target,
      },
    })
    if not ok or ok.ok == false then
      if layer.layer_id then
        rex.call("session.close_layer", { session_id = src.session_id, layer_id = layer.layer_id })
      end
      return nil, issue or (ok and ok.error)
    end
  end

  if active then active[key] = target end
  return { block_id = target, layer_id = layer.layer_id, reused = false, path = path, line = line }
end

local function find_terminal_source(ctx)
  local src, err = M.resolve_source(ctx)
  if not src then return nil, err end
  if M.is_remote_block(src.listed) then return nil, "Remote source not resolved" end
  if src.listed.creator_name == "com.superlogical.terminal" then return src end

  -- A preview may cover several panes. Never guess which terminal to scan.
  if src.listed.flavor == M.FLAVOR then
    local status = rex.call("block.method", {
      session_id = src.session_id, block_id = src.block_id, method = "status", args = {},
    })
    for _, b in ipairs(src.entries) do
      if status and b.block_id == status.origin and b.window_id == src.window_id
          and b.creator_name == "com.superlogical.terminal" and not M.is_remote_block(b) then
        src.block_id, src.listed = b.block_id, b
        return src
      end
    end
  end
  return nil, "Focus a local terminal first"
end

local function shorten_home(path, home)
  if type(home) == "string" and home ~= "" and path:sub(1, #home) == home then
    local rest = path:sub(#home + 1)
    if rest == "" then return "~" end
    if rest:sub(1, 1) == "/" then return "~" .. rest end
  end
  return path
end

local CJK_SEPS = {
  "，", "。", "、", "；", "：", "（", "）", "【", "】", "《", "》",
  "「", "」", "『", "』", "“", "”", "‘", "’", "！", "？",
}

local function clean_token(tok)
  tok = tok:gsub("^[`'\"%(%[%{<*]+", "")
  tok = tok:gsub("[`'\"%)%]%}<>*,;!?:%.]+$", "")
  -- grep and compiler diagnostics may append text immediately after a location.
  return tok:match("^(.-:%d+:%d+):") or tok:match("^(.-:%d+):[^%d]") or tok
end

--- Return picker items in reverse line order, preferring OSC 8 targets over
--- plain paths. Do not interpret the label of a web or remote link as a file.
function M.extract_links_from_vt(vt, dirs, filter)
  local items, seen, files, seen_paths = {}, {}, {}, {}
  local function consider(raw, allow_git_prefix)
    if #items >= 50 or #raw > 4096 or raw:find("%c") then return end
    local path, line = M.resolve_path(nil, raw, dirs)
    if not path or path:find("%c") or not M.supported(path, filter) then return end
    if line and line > 2147483647 then return end
    if files[path] == nil then
      local st = rex.fs.stat(path)
      files[path] = st and st.kind == "file" or false
    end
    if not files[path] then
      if allow_git_prefix and raw:match("^[ab]/") then consider(raw:sub(3)) end
      return
    end
    local suffix = line and (":" .. tostring(line)) or ""
    local id = path .. suffix
    if seen[id] or (not line and seen_paths[path]) then return end
    seen[id], seen_paths[path] = true, true
    local dir, name = path:match("^(.*)/([^/]+)$")
    items[#items + 1] = {
      id = id, title = name .. suffix, subtitle = shorten_home(dir ~= "" and dir or "/", dirs.home),
      detail = renderer_hint(path), icon = "document",
    }
  end

  -- Normalize both OSC terminators (BEL and ST). Hide hyperlink labels even
  -- when they span several lines, preserving line breaks for ordering.
  vt = vt:gsub("\27\\", "\7")
  local linked = false
  local lines = {}
  for row in (vt .. "\n"):gmatch("(.-)\n") do
    local line = { links = {}, text = {} }
    local pos = 1
    while true do
      local from, to, osc = row:find("\27%]([^\7]*)\7", pos)
      if not linked then line.text[#line.text + 1] = row:sub(pos, from and from - 1 or -1) end
      if not from then break end
      local uri = osc:match("^8;[^;]*;(.*)$")
      if uri then
        linked = uri ~= ""
        if uri:sub(1, 7) == "file://" then line.links[#line.links + 1] = uri end
      end
      pos = to + 1
    end
    lines[#lines + 1] = line
  end
  for i = #lines, 1, -1 do
    local row = lines[i]
    for _, uri in ipairs(row.links) do consider(uri) end
    local plain = table.concat(row.text, " "):gsub("\27%[[0-?]*[ -/]*[@-~]", "")
    for _, sep in ipairs(CJK_SEPS) do plain = plain:gsub(sep, " ") end
    for tok in plain:gmatch("%S+") do
      if #items >= 50 then break end
      if #tok <= 4096 then consider(clean_token(tok), true) end
    end
    if #items >= 50 then break end
  end
  return items
end

function M.list_screen_links(ctx, filter)
  local src, err = find_terminal_source(ctx)
  if not src then return nil, nil, err end
  local cwd, proc = resolve_terminal_cwd(src.session_id, src.block_id)
  local fmt, problem = rex.call("com.superlogical.terminal.format", {
    session_id = src.session_id, block_id = src.block_id,
    args = {
      format = "vt", unwrap = true, trim = true,
      area = { from = { tag = "active", x = 0, y = 0 } },
    },
  })
  if not fmt then return nil, nil, problem end
  local dirs = { cwd = cwd, home = resolve_home(proc) }
  return src, M.extract_links_from_vt(fmt.content, dirs, filter)
end

function M.list_cwd_files(ctx, filter)
  if not rex or not rex.fs or not rex.fs.list then return nil, nil end
  local src = find_terminal_source(ctx)
  if not src or not src.block_id or M.is_remote_block(src.listed) then return nil, nil end
  local cwd, proc = resolve_terminal_cwd(src.session_id, src.block_id)
  if not cwd then return nil, nil end
  local home = resolve_home(proc)
  local entries = rex.fs.list(cwd)
  if type(entries) ~= "table" then return cwd, {} end
  local items = {}
  for _, e in ipairs(entries) do
    if e.kind == "file" and type(e.name) == "string" then
      local full = M.normalize_path(cwd .. "/" .. e.name)
      if full and M.supported(full, filter) then
        items[#items + 1] = {
          id = full,
          title = e.name,
          subtitle = shorten_home(cwd, home),
          detail = renderer_hint(full),
          icon = "document",
        }
      end
    end
  end
  table.sort(items, function(a, b) return a.title:lower() < b.title:lower() end)
  return cwd, items, src
end

function M._reset_cache()
  cached_host_id = nil
  cached_hostnames = nil
end

return M
