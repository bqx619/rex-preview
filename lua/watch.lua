-- Optional standalone click-listener script.
-- Note: Since Rex Server 1.1.0-preview.4, the `rex_preview` plugin (`block.lua`)
-- automatically subscribes to `terminal.url_clicked` inside the server-managed
-- plugin process when `watch_clicks = true` (the default).
-- Use this script only when `watch_clicks = false` or for CLI debugging:
--   rex do ~/.config/rex/rex_preview/watch.lua --all
local THIS_DIR = debug.getinfo(1, "S").source:gsub("^@", ""):match("^(.*[/\\])") or ""
local M = assert(dofile(THIS_DIR .. "init.lua"))
M.watch()
