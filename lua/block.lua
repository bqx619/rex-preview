-- Rex Preview: native Rex 1.1.0-preview.4 Lua Custom Block plugin.
-- Renders styled spans directly onto the Rex virtual frame (no PTY, shell, or WebView).
-- Automatically subscribes to `terminal.url_clicked` inside the server-managed plugin
-- unless `settings.watch_clicks == false`.

local SETTINGS = rex.settings or {}
local BIN = SETTINGS.binary or "rex-preview"
local DEFAULT_THEME = SETTINGS.theme or "dark"
local WATCH_CLICKS = SETTINGS.watch_clicks ~= false
local BOUNDS = SETTINGS.bounds
local EXTRA_EXT = SETTINGS.extra_extensions

local THIS_DIR = debug.getinfo(1, "S").source:gsub("^@", ""):match("^(.*[/\\])") or ""

local function load_router()
  local ok, r = pcall(require, "rex_preview.router")
  if ok and type(r) == "table" then return r end
  ok, r = pcall(require, "router")
  if ok and type(r) == "table" then return r end
  if THIS_DIR ~= "" then
    local ok2, r2 = pcall(dofile, THIS_DIR .. "router.lua")
    if ok2 and type(r2) == "table" then return r2 end
  end
  return nil
end

local router = load_router()
local style_fn = rex.tui.style

-- Merge server PATH with login shell PATH once so Homebrew/mise/cargo tools
-- (glow, delta, bat, jq) are found even when Rex Server is launched by Rex.app,
-- while still respecting explicit server PATH overrides.
local EXEC_PATH = os.getenv("PATH") or ""
if rex.exec and type(rex.exec.login_path) == "function" then
  local ok, p = pcall(rex.exec.login_path)
  if ok and type(p) == "string" and p ~= "" then
    if EXEC_PATH == "" then
      EXEC_PATH = p
    elseif not EXEC_PATH:find(p, 1, true) then
      EXEC_PATH = EXEC_PATH .. ":" .. p
    end
  end
end
if EXEC_PATH == "" then EXEC_PATH = nil end

-- Adaptive chrome styles using Rex 1.1.0-preview.4 light/dark color tables.
local CHROME = {
  header_bg = style_fn({
    bg = { light = "#e2e8f0", dark = "#1e293b" },
    fg = { light = "#0f172a", dark = "#f1f5f9" },
    bold = true,
  }),
  header_badge = style_fn({
    bg = { light = "#cbd5e1", dark = "#334155" },
    fg = { light = "#0f766e", dark = "#5eead4" },
    bold = true,
  }),
  header_warn = style_fn({
    bg = { light = "#fef3c7", dark = "#451a03" },
    fg = { light = "#92400e", dark = "#fbbf24" },
    bold = true,
  }),
  header_meta = style_fn({
    bg = { light = "#e2e8f0", dark = "#1e293b" },
    fg = { light = "#475569", dark = "#94a3b8" },
  }),
  notice_bg = style_fn({
    bg = { light = "#f1f5f9", dark = "#172033" },
    fg = { light = "#0369a1", dark = "#7dd3fc" },
  }),
  footer_bg = style_fn({
    bg = { light = "#e2e8f0", dark = "#111827" },
    fg = { light = "#475569", dark = "#94a3b8" },
  }),
  footer_key = style_fn({
    bg = { light = "#e2e8f0", dark = "#111827" },
    fg = { light = "#0f172a", dark = "#e2e8f0" },
    bold = true,
  }),
  gutter = style_fn({ fg = { light = "#94a3b8", dark = "#64748b" }, dim = true }),
  gutter_match = style_fn({ fg = { light = "#b45309", dark = "#fbbf24" }, bold = true }),
  track = style_fn({ fg = { light = "#cbd5e1", dark = "#334155" }, dim = true }),
  thumb = style_fn({ fg = { light = "#0f766e", dark = "#5eead4" } }),
  error_text = style_fn({ fg = { light = "#b91c1c", dark = "#f87171" }, bold = true }),
  dim = style_fn({ dim = true }),
  match_badge = style_fn({
    bg = { light = "#fde68a", dark = "#854d0e" },
    fg = { light = "#111827", dark = "#fef9c3" },
    bold = true,
  }),
  help_bg = style_fn({
    bg = { light = "#f8fafc", dark = "#0f172a" },
    fg = { light = "#0f172a", dark = "#e2e8f0" },
  }),
  help_border = style_fn({
    bg = { light = "#f8fafc", dark = "#0f172a" },
    fg = { light = "#0f766e", dark = "#5eead4" },
    bold = true,
  }),
}

-- Memoize rex.tui.style objects for content spans to keep draw() allocation-light.
local style_cache = setmetatable({}, { __mode = "v" })

local function get_span_style(spec)
  if type(spec) ~= "table" then return nil end
  local fg = spec.fg
  local bg = spec.bg
  local bold = spec.bold == true
  local italic = spec.italic == true
  local underline = spec.underline == true
  local dim = spec.dim == true
  local reverse = spec.reverse == true
  local strike = spec.strikethrough == true
  if not (fg or bg or bold or italic or underline or dim or reverse or strike) then
    return nil
  end
  local key = (fg or "") .. "|" .. (bg or "") .. "|" ..
      (bold and "B" or "") .. (italic and "I" or "") .. (underline and "U" or "") ..
      (dim and "D" or "") .. (reverse and "R" or "") .. (strike and "S" or "")
  local cached = style_cache[key]
  if cached then return cached end
  local opts = {}
  if fg then opts.fg = fg end
  if bg then opts.bg = bg end
  if bold then opts.bold = true end
  if italic then opts.italic = true end
  if underline then opts.underline = true end
  if dim then opts.dim = true end
  if reverse then opts.reverse = true end
  if strike then opts.strikethrough = true end
  local st = style_fn(opts)
  style_cache[key] = st
  return st
end

local function text_width(s)
  if rex.text and rex.text.width then
    return rex.text.width(s)
  end
  return #s
end

local function truncate_text(s, max_w)
  if max_w <= 0 then return "" end
  if rex.text and rex.text.truncate then
    return rex.text.truncate(s, max_w)
  end
  if #s <= max_w then return s end
  if max_w <= 1 then return s:sub(1, max_w) end
  return s:sub(1, max_w - 1) .. "…"
end

local function format_bytes(n)
  if type(n) ~= "number" or n < 0 then return "" end
  if n < 1024 then return tostring(n) .. " B" end
  if n < 1024 * 1024 then return string.format("%.1f KB", n / 1024) end
  return string.format("%.2f MB", n / (1024 * 1024))
end

local function body_height(b)
  local h = b.cache.height or 24
  local has_banner = (b.cache.toast ~= nil)
      or (b.cache.search ~= nil and b.cache.search ~= "")
      or (b.cache.result and b.cache.result.notice ~= nil)
  return math.max(1, h - (has_banner and 3 or 2))
end

local function gutter_width(b)
  if not b.state.line_numbers then return 0 end
  local total = (b.cache.result and b.cache.result.source_lines) or 99
  local digits = math.max(3, #tostring(total))
  return digits + 3 -- " 123 │ "
end

local function content_width(b)
  local w = b.cache.width or 80
  -- 1 left padding + optional gutter + 1 right margin + 1 scrollbar column
  return math.max(12, w - 3 - gutter_width(b))
end

local function max_offset(b)
  local rows = b.cache.result and b.cache.result.rows or {}
  return math.max(0, #rows - body_height(b))
end

local function clamp_offset(b)
  local off = b.cache.offset or 0
  if off < 0 then off = 0 end
  local lim = max_offset(b)
  if off > lim then off = lim end
  b.cache.offset = off
end

local function row_plain_text(row)
  local parts = {}
  for i = 1, #row do
    parts[i] = row[i].text or ""
  end
  return table.concat(parts)
end

local function recompute_search(b)
  local q = b.cache.search
  b.cache.matches = {}
  b.cache.match_set = {}
  b.cache.match_idx = 0
  if not q or q == "" then return end
  local needle = q:lower()
  local rows = b.cache.result and b.cache.result.rows or {}
  for idx, row in ipairs(rows) do
    if row_plain_text(row):lower():find(needle, 1, true) then
      b.cache.matches[#b.cache.matches + 1] = idx
      b.cache.match_set[idx] = true
    end
  end
  if #b.cache.matches > 0 then
    b.cache.match_idx = 1
  end
end

local function jump_to_line(b, line)
  if type(line) ~= "number" or line < 1 then return end
  local rl = b.cache.result and b.cache.result.row_lines
  if type(rl) ~= "table" or #rl == 0 then
    b.cache.offset = math.max(0, line - 1)
    clamp_offset(b)
    return
  end
  for row_idx, ln in ipairs(rl) do
    if ln >= line then
      b.cache.target_row = row_idx
      b.cache.offset = math.max(0, row_idx - 3)
      clamp_offset(b)
      return
    end
  end
end

local function update_title(b)
  if not b.set_title then return end
  local data = b.cache.result or {}
  local name = data.title or (b.state.path and b.state.path:match("([^/]+)$")) or "Preview"
  local parts = { name }
  if b.state.mode == "diff" then
    parts[#parts + 1] = "diff"
  elseif b.state.mode == "raw" then
    parts[#parts + 1] = "raw"
  end
  if data.renderer then
    parts[#parts + 1] = data.renderer
  end
  pcall(b.set_title, b, table.concat(parts, " · "))
end

local function show_toast(b, msg)
  b.cache.toast = msg
  if b.cache.toast_timer and b.cache.toast_timer.cancel then
    pcall(b.cache.toast_timer.cancel, b.cache.toast_timer)
  end
  if b.after then
    b.cache.toast_timer = b:after(2.2, function(self)
      self.cache.toast = nil
      if self.redraw then self:redraw() end
    end)
  end
  if b.redraw then b:redraw() end
end

local function refresh(b)
  if not b.state.path then return end
  local path = b.state.path
  local width = content_width(b)
  local theme = b.state.theme or DEFAULT_THEME
  local mode = b.state.mode or "auto"
  local seq = (b.cache.seq or 0) + 1
  b.cache.seq = seq
  b.cache.loading = true
  b.cache.loading_width = width

  local argv = {
    BIN,
    "render",
    path,
    tostring(width),
    mode,
    b.cache.reveal and "reveal" or "masked",
    theme,
  }
  if b.state.wrap == false then
    argv[#argv + 1] = "--no-wrap"
  end
  if b.state.line_numbers then
    argv[#argv + 1] = "--line-numbers"
  end

  local exec_opts = { timeout = 8 }
  if EXEC_PATH then
    exec_opts.env = { PATH = EXEC_PATH }
  end

  local reply, exec_err = rex.exec(argv, exec_opts)
  -- Drop stale render replies if another file/mode/resize started while rex.exec yielded.
  if b.cache.seq ~= seq then return end
  b.cache.loading = false

  local data
  if not reply then
    data = { error = "Cannot start rex-preview: " .. tostring(exec_err) }
  else
    local ok, decoded = pcall(rex.json.decode, reply.stdout or "")
    if ok and type(decoded) == "table" then
      data = decoded
    elseif reply.timed_out then
      data = { error = "Renderer timed out (8s limit)" }
    else
      local detail = (reply.stderr and reply.stderr ~= "") and reply.stderr or "Renderer failed"
      data = { error = detail:gsub("%s+$", "") }
    end
  end

  b.cache.result = data
  b.cache.rendered_width = width
  b.cache.rendered_gutter = gutter_width(b)
  recompute_search(b)
  if b.cache.pending_line then
    local target_line = b.cache.pending_line
    b.cache.pending_line = nil
    jump_to_line(b, target_line)
  else
    clamp_offset(b)
  end
  update_title(b)
  if b.redraw then b:redraw() end
end

local function scroll(b, delta)
  b.cache.offset = (b.cache.offset or 0) + delta
  clamp_offset(b)
  if b.redraw then b:redraw() end
end

local function close_block(b)
  -- Return focus to originating terminal pane if known, then close cleanly.
  if b.close then
    b:close()
  elseif b.state.session_id and b.state.block_id then
    rex.call("block.close", {
      session_id = b.state.session_id,
      block_id = b.state.block_id,
      keep_last = true,
    })
  end
end

local function load_file(b, args)
  if type(args.path) ~= "string" or args.path:sub(1, 1) ~= "/" or args.path:find("[%z\r\n]") then
    return { ok = false, error = "Invalid path" }
  end
  b.state.path = args.path
  b.state.origin = args.origin or b.state.origin
  b.state.session_id = args.session_id or b.state.session_id
  b.state.block_id = args.block_id or b.id or b.state.block_id
  b.state.mode = args.mode or "auto"
  if b.state.wrap == nil then b.state.wrap = true end
  if b.state.theme == nil then b.state.theme = DEFAULT_THEME end

  -- Never carry over revealed .env secrets or stale search across files!
  b.cache.reveal = false
  b.cache.result = nil
  b.cache.offset = 0
  b.cache.search = nil
  b.cache.matches = {}
  b.cache.match_set = {}
  b.cache.match_idx = 0
  b.cache.show_help = false
  b.cache.target_row = nil
  b.cache.pending_line = type(args.line) == "number" and args.line or nil

  refresh(b)
  return { ok = true, path = b.state.path, renderer = b.cache.result and b.cache.result.renderer }
end

local function fill_rect(frame, st, x, y, w, h)
  if w <= 0 or h <= 0 then return end
  local blank = st(string.rep(" ", w))
  for row = 0, h - 1 do
    frame:print(x, y + row, blank)
  end
end

local function draw_help_overlay(frame)
  local rows = {
    "  Keyboard Shortcuts (rebindable via rex.bind)  ",
    "  ────────────────────────────────────────────  ",
    "  j / k / ↑ / ↓       Scroll line               ",
    "  Ctrl+d / Ctrl+u     Half page down / up       ",
    "  PgDn / PgUp / Space Page down / up            ",
    "  g / G / Home / End  Top / Bottom              ",
    "  /  ·  n / N         Find · Next / Prev match  ",
    "  d                   Toggle Git Diff vs HEAD   ",
    "  m                   Toggle Rendered / Raw     ",
    "  #  ·  w             Line numbers · Word wrap  ",
    "  t                   Toggle Dark / Light theme ",
    "  v                   Show/hide .env values     ",
    "  r  ·  y             Refresh · Copy file path  ",
    "  ?  ·  Esc / q       Toggle help · Close       ",
  }
  local box_w = 50
  local box_h = #rows + 2
  if frame.width < box_w + 2 or frame.height < box_h + 2 then return end
  local x = math.floor((frame.width - box_w) / 2) + 1
  local y = math.floor((frame.height - box_h) / 2) + 1
  fill_rect(frame, CHROME.help_bg, x, y, box_w, box_h)
  local top = "╭" .. string.rep("─", box_w - 2) .. "╮"
  local bot = "╰" .. string.rep("─", box_w - 2) .. "╯"
  frame:print(x, y, CHROME.help_border(top))
  for i, text in ipairs(rows) do
    local padded = truncate_text(text, box_w - 2)
    frame:print(x, y + i, CHROME.help_border("│"), CHROME.help_bg(padded), CHROME.help_border("│"))
  end
  frame:print(x, y + box_h - 1, CHROME.help_border(bot))
end

local function draw(b, frame)
  local w, h = frame.width, frame.height
  local size_changed = (b.cache.width ~= w or b.cache.height ~= h)
  b.cache.width = w
  b.cache.height = h

  if size_changed and b.state.path then
    local needed_w = content_width(b)
    local already_rendering = b.cache.loading and b.cache.loading_width == needed_w
    if b.cache.rendered_width ~= needed_w and not already_rendering then
      if b.cache.resize_timer and b.cache.resize_timer.cancel then
        pcall(b.cache.resize_timer.cancel, b.cache.resize_timer)
      end
      if b.after then
        local delay = b.cache.result == nil and 0 or 0.08
        b.cache.resize_timer = b:after(delay, function(self)
          self.cache.resize_timer = nil
          refresh(self)
        end)
      end
    else
      clamp_offset(b)
    end
  end

  local data = b.cache.result or {}
  local rows = data.rows or {}
  local row_lines = data.row_lines or {}
  local title = data.title or (b.state.path and b.state.path:match("([^/]+)$")) or "Preview"

  -- 1. Header Bar (Row 1)
  fill_rect(frame, CHROME.header_bg, 1, 1, w, 1)
  local badge_parts = {}
  if data.kind then badge_parts[#badge_parts + 1] = data.kind end
  if data.renderer then badge_parts[#badge_parts + 1] = data.renderer end
  if b.state.mode == "raw" then badge_parts[#badge_parts + 1] = "raw" end
  if b.state.wrap == false then badge_parts[#badge_parts + 1] = "nowrap" end
  if b.state.theme == "light" then badge_parts[#badge_parts + 1] = "light" end

  local badge_str = #badge_parts > 0 and (" [" .. table.concat(badge_parts, " · ") .. "]") or ""
  local env_badge = nil
  if data.kind == "env" then
    env_badge = b.cache.reveal and " [REVEALED]" or " [MASKED]"
  end

  local offset = b.cache.offset or 0
  local vh = body_height(b)
  local right_parts = {}
  if #rows > 0 then
    local lim = max_offset(b)
    if lim == 0 then
      right_parts[#right_parts + 1] = tostring(#rows) .. "L"
    else
      local pct = math.floor((offset / lim) * 100 + 0.5)
      right_parts[#right_parts + 1] = string.format("%d/%d (%d%%)", offset + 1, #rows, pct)
    end
  end
  if data.byte_size then
    right_parts[#right_parts + 1] = format_bytes(data.byte_size)
  end
  local right_meta = table.concat(right_parts, " · ")
  local right_w = text_width(right_meta)
  local left_budget = math.max(8, w - right_w - 4)

  local left_title = truncate_text(title, math.max(6, left_budget - text_width(badge_str) - text_width(env_badge or "")))
  local header_items = { CHROME.header_bg(left_title) }
  if badge_str ~= "" and text_width(left_title) + text_width(badge_str) <= left_budget then
    header_items[#header_items + 1] = CHROME.header_badge(badge_str)
  end
  if env_badge and text_width(left_title) + text_width(badge_str) + text_width(env_badge) <= left_budget then
    header_items[#header_items + 1] = CHROME.header_warn(env_badge)
  end
  frame:print(2, 1, unpack(header_items))
  if right_meta ~= "" and w - right_w >= 2 then
    frame:print(w - right_w, 1, CHROME.header_meta(right_meta))
  end

  -- 2. Optional Notice / Search / Toast Banner (Row 2)
  local body_top = 2
  local banner_text = nil
  if b.cache.toast then
    banner_text = "✓ " .. b.cache.toast
  elseif b.cache.search and b.cache.search ~= "" then
    local count = #(b.cache.matches or {})
    if count > 0 then
      banner_text = string.format("Find: %s  (%d/%d · n/N next/prev · Esc clear)",
        b.cache.search, b.cache.match_idx or 1, count)
    else
      banner_text = string.format("Find: %s  (no matches · Esc clear)", b.cache.search)
    end
  elseif data.notice then
    banner_text = data.notice
  end

  if banner_text and h >= 4 then
    fill_rect(frame, CHROME.notice_bg, 1, 2, w, 1)
    frame:print(2, 2, CHROME.notice_bg(truncate_text(banner_text, math.max(1, w - 3))))
    body_top = 3
  end

  -- 3. Body Content
  local body_rows = math.max(0, h - body_top)
  if data.error then
    frame:print(2, body_top + 1, CHROME.error_text(truncate_text(data.error, math.max(1, w - 3))))
  elseif not b.state.path then
    frame:print(2, body_top + 1, CHROME.dim("No file loaded. Use Preview File or Cmd+Click a supported file path."))
  elseif not b.cache.result then
    frame:print(2, body_top + 1, CHROME.dim("Loading " .. title .. "…"))
  else
    local gw = gutter_width(b)
    local digits = gw > 0 and (gw - 3) or 0
    local text_x = 2 + gw
    local max_x = math.max(1, w - text_x - 1)
    local prev_ln = nil
    local active_match_row = (b.cache.matches and b.cache.match_idx and b.cache.matches[b.cache.match_idx]) or nil

    for i = 1, body_rows do
      local row_idx = i + offset
      local row = rows[row_idx]
      local y = body_top + i - 1
      if row then
        local is_match = b.cache.match_set and b.cache.match_set[row_idx]
        local is_active = (row_idx == active_match_row) or (row_idx == b.cache.target_row)
        if gw > 0 then
          local ln = row_lines[row_idx]
          local gtext
          if ln and ln ~= prev_ln then
            gtext = string.format("%" .. tostring(digits) .. "d │ ", ln)
            prev_ln = ln
          else
            gtext = string.rep(" ", digits) .. " · "
          end
          local gst = is_active and CHROME.match_badge or (is_match and CHROME.gutter_match or CHROME.gutter)
          frame:print(2, y, gst(gtext))
        elseif is_active then
          frame:print(1, y, CHROME.match_badge("›"))
        elseif is_match then
          frame:print(1, y, CHROME.gutter_match("•"))
        end

        local printed = {}
        local used = 0
        for _, span in ipairs(row) do
          if used >= max_x then break end
          local txt = span.text or ""
          local tw = text_width(txt)
          if used + tw > max_x then
            txt = truncate_text(txt, max_x - used)
            tw = text_width(txt)
          end
          if txt ~= "" then
            local st = get_span_style(span.style)
            printed[#printed + 1] = st and st(txt) or txt
            used = used + tw
          end
        end
        if #printed > 0 then
          frame:print(text_x, y, unpack(printed))
        end
      end
    end

    -- 4. Vertical Scrollbar on rightmost column
    if #rows > body_rows and body_rows >= 3 and w >= 20 then
      local thumb_h = math.max(1, math.floor((body_rows * body_rows) / #rows + 0.5))
      local lim = math.max(1, #rows - body_rows)
      local thumb_pos = math.floor((offset / lim) * (body_rows - thumb_h) + 0.5)
      for i = 0, body_rows - 1 do
        local is_thumb = (i >= thumb_pos and i < thumb_pos + thumb_h)
        frame:print(w, body_top + i, is_thumb and CHROME.thumb("┃") or CHROME.track("│"))
      end
    end
  end

  -- 5. Footer Hints Bar (Bottom row)
  if h >= 2 then
    fill_rect(frame, CHROME.footer_bg, 1, h, w, 1)
    local items = {}
    local function add_hint(k, label)
      if #items > 0 then items[#items + 1] = CHROME.footer_bg("  ") end
      items[#items + 1] = CHROME.footer_key(k)
      items[#items + 1] = CHROME.footer_bg(" " .. label)
    end
    if data.truncated then
      items[#items + 1] = CHROME.header_warn(" TRUNCATED ")
      items[#items + 1] = CHROME.footer_bg("  ")
    end
    add_hint("j/k", "Scroll")
    if data.kind == "env" then
      add_hint("v", b.cache.reveal and "Hide" or "Reveal")
    else
      add_hint("d", b.state.mode == "diff" and "File" or "Diff")
      add_hint("m", b.state.mode == "raw" and "Rendered" or "Raw")
    end
    if w >= 66 then add_hint("/", "Find") end
    if w >= 78 then add_hint("#", "Lines") end
    if w >= 90 then add_hint("y", "Copy") end
    add_hint("?", "Help")
    add_hint("Esc", "Close")
    frame:print(2, h, unpack(items))
  end

  -- 6. Optional Shortcut Help Overlay
  if b.cache.show_help then
    draw_help_overlay(frame)
  end
end

-- Subscribe to terminal file clicks directly inside the persistent plugin process!
local plugin_active = {}
if WATCH_CLICKS and router and type(rex.on) == "function" then
  rex.on("terminal.url_clicked", function(ctx, ev)
    local url = ev and ev.url
    if type(url) ~= "string" then return end
    if url:match("^%a[%w+.-]*:") and url:sub(1, 7) ~= "file://" then
      return
    end
    local ok, err = router.open(ctx, url, {
      active_map = plugin_active,
      bounds = BOUNDS,
      extra_extensions = EXTRA_EXT,
      from_plugin = true,
    })
    if not ok and err and rex.log then
      rex.log("debug", "rex_preview click ignored: " .. tostring(err))
    end
  end)

  rex.on("block_closed", function(_, ev)
    if not ev then return end
    for key, id in pairs(plugin_active) do
      if id == ev.block_id then plugin_active[key] = nil end
    end
  end)
end

rex.block_type{
  name = "org.rexpreview.file",
  title = "Preview",
  description = "Read-only floating file preview powered by glow, delta, bat, and jq",
  options = {
    path = "string?",
    line = "integer?",
    mode = "string?",
    origin = "string?",
    session_id = "string?",
  },
  create = function(b)
    b.cache.offset = b.cache.offset or 0
    b.cache.reveal = false
    if b.state.wrap == nil then b.state.wrap = true end
    if b.state.theme == nil then b.state.theme = DEFAULT_THEME end
    if type(b.state.path) == "string" and b.state.path ~= "" then
      -- Restored from persisted self.state after plugin/server restart.
      -- Keep latest path/mode/options while ALWAYS keeping .env masked (cache.reveal=false).
      update_title(b)
      if b.after then
        b:after(0, refresh)
      else
        refresh(b)
      end
    elseif b.options and type(b.options.path) == "string" and b.options.path ~= "" then
      load_file(b, {
        path = b.options.path,
        line = b.options.line,
        mode = b.options.mode,
        origin = b.options.origin,
        session_id = b.options.session_id,
        block_id = b.id,
      })
    end
  end,
  draw = draw,
  key = function(b, ev)
    -- Fallback handler for mock tests or legacy key events not dispatched via methods.keys
    local k = ev and ev.key
    if not k then return end
    if k == "escape" or k == "esc" then
      if b.cache.show_help then
        b.cache.show_help = false
        if b.redraw then b:redraw() end
      elseif b.cache.search then
        b.cache.search = nil
        recompute_search(b)
        if b.redraw then b:redraw() end
      else
        close_block(b)
      end
    elseif k == "q" then
      close_block(b)
    elseif k == "up" or k == "k" then
      scroll(b, -1)
    elseif k == "down" or k == "j" then
      scroll(b, 1)
    elseif k == "pgup" or k == "pageup" then
      scroll(b, -body_height(b))
    elseif k == "pgdown" or k == "pagedown" or k == "space" then
      scroll(b, body_height(b))
    elseif k == "home" or k == "g" then
      scroll(b, -1000000)
    elseif k == "end" or k == "G" then
      scroll(b, 1000000)
    elseif k == "r" or k == "R" then
      b.cache.reveal = false
      refresh(b)
    elseif k == "d" and (b.cache.result or {}).kind ~= "env" then
      b.state.mode = (b.state.mode == "diff") and "auto" or "diff"
      b.cache.offset = 0
      refresh(b)
    elseif k == "v" and (b.cache.result or {}).kind == "env" then
      b.cache.reveal = not b.cache.reveal
      refresh(b)
    end
  end,
  on = {
    mouse = function(b, ev)
      if ev and ev.kind == "wheel" then
        local dy = ev.dy or 0
        if dy ~= 0 then
          scroll(b, dy > 0 and 3 or -3)
        end
      end
    end,
    resize = function(b, ev)
      if ev and ev.width and ev.height then
        b.cache.width = ev.width
        b.cache.height = ev.height
        if b.state.path and b.cache.rendered_width ~= content_width(b) then
          if b.cache.resize_timer and b.cache.resize_timer.cancel then
            pcall(b.cache.resize_timer.cancel, b.cache.resize_timer)
          end
          if b.after then
            b.cache.resize_timer = b:after(0.08, function(self)
              self.cache.resize_timer = nil
              refresh(self)
            end)
          end
        end
      end
    end,
  },
  methods = {
    open_file = {
      description = "Load an absolute file path into this preview block",
      args = {
        path = "string",
        line = "integer?",
        mode = "string?",
        origin = "string?",
        session_id = "string?",
        block_id = "string?",
      },
      run = function(b, args)
        return load_file(b, args or {})
      end,
    },
    status = {
      description = "Return current preview file, renderer, scroll position, and options",
      args = {},
      run = function(b)
        local data = b.cache.result or {}
        return {
          path = b.state.path,
          mode = b.state.mode or "auto",
          kind = data.kind,
          renderer = data.renderer,
          error = data.error,
          rows = #(data.rows or {}),
          offset = b.cache.offset or 0,
          wrap = b.state.wrap ~= false,
          line_numbers = b.state.line_numbers == true,
          theme = b.state.theme or DEFAULT_THEME,
          reveal = b.cache.reveal == true,
          search = b.cache.search,
          matches = #(b.cache.matches or {}),
        }
      end,
    },
    scroll_down = {
      title = "Scroll Down",
      description = "Scroll down one row",
      keys = { "j", "down" },
      repeats = true,
      args = {},
      run = function(b) scroll(b, 1); return { offset = b.cache.offset } end,
    },
    scroll_up = {
      title = "Scroll Up",
      description = "Scroll up one row",
      keys = { "k", "up" },
      repeats = true,
      args = {},
      run = function(b) scroll(b, -1); return { offset = b.cache.offset } end,
    },
    half_page_down = {
      title = "Half Page Down",
      description = "Scroll down half a page",
      keys = "ctrl+d",
      repeats = true,
      args = {},
      run = function(b)
        scroll(b, math.max(1, math.floor(body_height(b) / 2)))
        return { offset = b.cache.offset }
      end,
    },
    half_page_up = {
      title = "Half Page Up",
      description = "Scroll up half a page",
      keys = "ctrl+u",
      repeats = true,
      args = {},
      run = function(b)
        scroll(b, -math.max(1, math.floor(body_height(b) / 2)))
        return { offset = b.cache.offset }
      end,
    },
    page_down = {
      title = "Page Down",
      description = "Scroll down one page",
      keys = { "pgdown", "space", "ctrl+f" },
      repeats = true,
      args = {},
      run = function(b) scroll(b, body_height(b)); return { offset = b.cache.offset } end,
    },
    page_up = {
      title = "Page Up",
      description = "Scroll up one page",
      keys = { "pgup", "b", "ctrl+b" },
      repeats = true,
      args = {},
      run = function(b) scroll(b, -body_height(b)); return { offset = b.cache.offset } end,
    },
    scroll_to_top = {
      title = "Go to Start",
      description = "Jump to the top of the file",
      keys = { "g", "home" },
      args = {},
      run = function(b) scroll(b, -1000000); return { offset = b.cache.offset } end,
    },
    scroll_to_bottom = {
      title = "Go to End",
      description = "Jump to the bottom of the file",
      keys = { "G", "end" },
      args = {},
      run = function(b) scroll(b, 1000000); return { offset = b.cache.offset } end,
    },
    refresh = {
      title = "Refresh",
      description = "Re-read and re-render the current file (re-masks .env)",
      keys = { "r", "R" },
      args = {},
      run = function(b)
        b.cache.reveal = false
        refresh(b)
        show_toast(b, "Refreshed")
        return { ok = true }
      end,
    },
    toggle_diff = {
      title = "Toggle Git Diff",
      description = "Switch between file preview and Git diff against HEAD",
      keys = "d",
      args = {},
      run = function(b)
        if (b.cache.result or {}).kind == "env" then
          show_toast(b, "Diff disabled for .env files")
          return { ok = false, error = "Diff disabled for .env" }
        end
        b.state.mode = (b.state.mode == "diff") and "auto" or "diff"
        b.cache.offset = 0
        refresh(b)
        return { mode = b.state.mode }
      end,
    },
    toggle_raw = {
      title = "Toggle Raw Source",
      description = "Switch between formatted rendering and raw syntax-highlighted source",
      keys = "m",
      args = {},
      run = function(b)
        if (b.cache.result or {}).kind == "env" then
          show_toast(b, "Raw mode disabled for .env files")
          return { ok = false, error = "Raw mode disabled for .env" }
        end
        b.state.mode = (b.state.mode == "raw") and "auto" or "raw"
        b.cache.offset = 0
        refresh(b)
        return { mode = b.state.mode }
      end,
    },
    toggle_reveal = {
      title = "Show/Hide .env Values",
      description = "Toggle masking of secret values in .env files",
      keys = "v",
      args = {},
      run = function(b)
        if (b.cache.result or {}).kind ~= "env" then
          return { ok = false, error = "Only applies to .env files" }
        end
        b.cache.reveal = not b.cache.reveal
        refresh(b)
        return { reveal = b.cache.reveal }
      end,
    },
    toggle_wrap = {
      title = "Toggle Line Wrap",
      description = "Toggle wrapping long lines to the pane width",
      keys = "w",
      args = {},
      run = function(b)
        b.state.wrap = not (b.state.wrap ~= false)
        refresh(b)
        show_toast(b, b.state.wrap and "Wrap: ON" or "Wrap: OFF")
        return { wrap = b.state.wrap }
      end,
    },
    toggle_line_numbers = {
      title = "Toggle Line Numbers",
      description = "Show or hide source line numbers",
      keys = "#",
      args = {},
      run = function(b)
        b.state.line_numbers = not (b.state.line_numbers == true)
        refresh(b)
        return { line_numbers = b.state.line_numbers }
      end,
    },
    toggle_theme = {
      title = "Toggle Theme",
      description = "Switch renderer theme between dark and light",
      keys = "t",
      args = {},
      run = function(b)
        b.state.theme = (b.state.theme == "light") and "dark" or "light"
        refresh(b)
        show_toast(b, "Theme: " .. b.state.theme)
        return { theme = b.state.theme }
      end,
    },
    search = {
      title = "Find in Preview",
      description = "Search text inside the rendered preview",
      keys = "/",
      args = { query = "string?" },
      run = function(b, args)
        local q = args and args.query
        if q == nil and b.input then
          local ok, entered = pcall(b.input, b, {
            title = "Find in Preview",
            placeholder = "Search text… (empty to clear)",
            value = b.cache.search or "",
          })
          if not ok or entered == nil then return { cancelled = true } end
          q = entered
        end
        b.cache.search = (type(q) == "string" and q ~= "") and q or nil
        recompute_search(b)
        if b.cache.matches and #b.cache.matches > 0 then
          b.cache.offset = math.max(0, b.cache.matches[1] - 3)
          clamp_offset(b)
        end
        if b.redraw then b:redraw() end
        return { query = b.cache.search, matches = #(b.cache.matches or {}) }
      end,
    },
    next_match = {
      title = "Next Match",
      description = "Jump to the next search match",
      keys = "n",
      args = {},
      run = function(b)
        local m = b.cache.matches or {}
        if #m == 0 then return { matches = 0 } end
        b.cache.match_idx = ((b.cache.match_idx or 0) % #m) + 1
        b.cache.offset = math.max(0, m[b.cache.match_idx] - 3)
        clamp_offset(b)
        if b.redraw then b:redraw() end
        return { index = b.cache.match_idx, row = m[b.cache.match_idx] }
      end,
    },
    prev_match = {
      title = "Previous Match",
      description = "Jump to the previous search match",
      keys = "N",
      args = {},
      run = function(b)
        local m = b.cache.matches or {}
        if #m == 0 then return { matches = 0 } end
        b.cache.match_idx = (((b.cache.match_idx or 1) - 2) % #m) + 1
        b.cache.offset = math.max(0, m[b.cache.match_idx] - 3)
        clamp_offset(b)
        if b.redraw then b:redraw() end
        return { index = b.cache.match_idx, row = m[b.cache.match_idx] }
      end,
    },
    copy_path = {
      title = "Copy File Path",
      description = "Copy the previewed file's path to clipboard",
      keys = "y",
      args = {},
      run = function(b)
        if not b.state.path then return { ok = false } end
        if b.copy then pcall(b.copy, b, b.state.path) end
        show_toast(b, "Copied: " .. b.state.path)
        return { ok = true, path = b.state.path }
      end,
    },
    toggle_help = {
      title = "Keyboard Shortcuts",
      description = "Show or hide the shortcut reference overlay",
      keys = "?",
      args = {},
      run = function(b)
        b.cache.show_help = not (b.cache.show_help == true)
        if b.redraw then b:redraw() end
        return { show_help = b.cache.show_help }
      end,
    },
    dismiss = {
      title = "Dismiss / Close",
      description = "Dismiss help or search overlay, otherwise close the preview block",
      keys = "esc",
      args = {},
      run = function(b)
        if b.cache.show_help then
          b.cache.show_help = false
          if b.redraw then b:redraw() end
          return { closed = false, dismissed = "help" }
        end
        if b.cache.search then
          b.cache.search = nil
          recompute_search(b)
          if b.redraw then b:redraw() end
          return { closed = false, dismissed = "search" }
        end
        close_block(b)
        return { closed = true }
      end,
    },
    close = {
      title = "Close Preview",
      description = "Close the floating preview block",
      keys = "q",
      args = {},
      run = function(b)
        close_block(b)
        return { closed = true }
      end,
    },
  },
}
