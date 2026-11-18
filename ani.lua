-- ani-cli-plus mpv script
--   * skips openings/endings/recaps (ranges come from AniSkip, passed in by the shell script)
--   * reports the last position when mpv closes so ani-cli can resume and sync MAL/AniList
--
-- keys:  n next episode   b previous episode   o skip opening/recap   e skip ending
--        shift+right/left +-85s   a auto-skip on/off   N auto-next on/off   F filler skip on/off
--        (all three are also in the glass UI: the Auto skip / Auto next buttons and the dropdown next to Auto skip)
--
-- script-opts (set by ani-cli):
--   ani-skip=op:3.2:93.2|ed:1417:1507
--   ani-report=/path/to/report/file
--   ani-state=/path/to/file       where the auto-skip / auto-next / filler-skip switches are remembered. ani-cli reads
--                                 skip_filler from it too: n / b and auto-next then jump over filler episodes
--   ani-load=/path/to/load/file   mpv was opened before the stream was known: wait for ani-cli to write the link
--                                 there (key=value lines, or fail=reason) and then play it. "<file>.skip" follows
--                                 later with the skip ranges.

local opts = { skip = "", report = "", load = "", state = "" }
require("mp.options").read_options(opts, "ani")

local ranges = {}
local function parse_ranges(str)
    ranges = {}
    for kind, s, e in string.gmatch(str or "", "([%a%-]+):([%d%.]+):([%d%.]+)") do
        ranges[#ranges + 1] = { kind = kind, s = tonumber(s), e = tonumber(e), done = false }
    end
    -- glass.lua marks them on the bar and shows its "Skip intro" button from this (the ranges can arrive late)
    mp.set_property_native("user-data/ani/ranges", str or "")
end
parse_ranges(opts.skip)

local last_pos, last_dur, reached_eof = 0, 0, false

mp.observe_property("duration", "number", function(_, d)
    if d then last_dur = d end
end)

local auto_skip, auto_next, skip_filler = true, false, false
local action = "" -- "next" / "prev" / "autonext": ani-cli starts that episode once mpv has closed

-- the switches are remembered between episodes; glass.lua reads them from user-data to draw its buttons
local function publish()
    mp.set_property_native("user-data/ani/auto_skip", auto_skip)
    mp.set_property_native("user-data/ani/auto_next", auto_next)
    mp.set_property_native("user-data/ani/skip_filler", skip_filler)
end
if opts.state ~= "" then
    local f = io.open(opts.state, "r")
    if f then
        for k, v in f:read("*a"):gmatch("([%w_]+)=(%d)") do
            if k == "auto_skip" then auto_skip = v == "1"
            elseif k == "auto_next" then auto_next = v == "1"
            elseif k == "skip_filler" then skip_filler = v == "1" end
        end
        f:close()
    end
end
publish()
local function toggle(which)
    if which == "skip" then auto_skip = not auto_skip
    elseif which == "filler" then skip_filler = not skip_filler
    else auto_next = not auto_next end
    publish()
    if opts.state ~= "" then
        local f = io.open(opts.state, "w")
        if f then
            f:write(string.format("auto_skip=%d\nauto_next=%d\nskip_filler=%d\n", auto_skip and 1 or 0, auto_next and 1 or 0,
                skip_filler and 1 or 0))
            f:close()
        end
    end
    if which == "skip" then mp.osd_message("Auto-skip " .. (auto_skip and "on" or "off"), 2)
    elseif which == "filler" then
        mp.osd_message(skip_filler and "Filler skip on: next and auto-next jump over filler" or "Filler skip off", 2)
    else mp.osd_message("Auto-next " .. (auto_next and "on" or "off"), 2) end
end
mp.register_script_message("toggle", toggle) -- from the buttons: script-message-to ani toggle skip|next|filler

-- jumps over one range; an ending that runs to the end of the file finishes the episode
local function skip_range(r, quiet)
    r.done = true
    if last_dur > 0 and r.e > last_dur - 0.5 then
        reached_eof = true
        if auto_next and action == "" then action = "autonext" end
        mp.osd_message("Skipped " .. r.kind, 2)
        mp.commandv("quit")
        return
    end
    mp.commandv("seek", r.e, "absolute+exact")
    mp.osd_message("Skipped " .. r.kind, 2)
end

mp.observe_property("time-pos", "number", function(_, t)
    if not t then return end
    last_pos = t
    for _, r in ipairs(ranges) do
        -- getting to the ending counts as having watched the episode
        if r.kind:match("ed$") and t >= r.s then reached_eof = true end
        -- skip once per range, so seeking back into an opening is possible
        if auto_skip and not r.done and t >= r.s and t < r.e - 0.5 then
            skip_range(r)
            return
        end
    end
end)

-- the range around the playhead, or the next one ahead whose kind matches ("ed$" = endings, "^[^e]" style via fn)
local function find_range(want_ending)
    local t = last_pos
    local best
    for _, r in ipairs(ranges) do
        local is_ed = r.kind:match("ed$") ~= nil
        if is_ed == want_ending and r.e - 0.5 > t and (not best or r.s < best.s) then best = r end
    end
    return best
end

local function seek_by(sec)
    mp.commandv("seek", sec, "relative+exact")
    mp.osd_message((sec > 0 and "+" or "") .. sec .. "s", 1)
end

mp.add_key_binding("o", "ani_skip_op", function()
    local r = find_range(false)
    if r then skip_range(r) else seek_by(85) end
end)
mp.add_key_binding("e", "ani_skip_ed", function()
    local r = find_range(true)
    if r then skip_range(r) else mp.osd_message("No ending found for this episode", 2) end
end)
mp.add_key_binding("shift+RIGHT", "ani_fwd85", function() seek_by(85) end)
mp.add_key_binding("shift+LEFT", "ani_back85", function() seek_by(-85) end)
mp.add_key_binding("a", "ani_auto", function() toggle("skip") end)
mp.add_key_binding("N", "ani_auto_next", function() toggle("next") end)
mp.add_key_binding("F", "ani_skip_filler", function() toggle("filler") end)
local function go(which, label)
    if opts.report == "" then return end
    action = which
    mp.osd_message(label, 2)
    mp.commandv("quit")
end
mp.add_key_binding("n", "ani_next", function() go("next", "Next episode…") end)
mp.add_key_binding("b", "ani_prev", function() go("prev", "Previous episode…") end)
-- from glass.lua's buttons: skip the range the playhead is in ("Skip intro"), next / previous episode
mp.register_script_message("skip", function()
    for _, r in ipairs(ranges) do
        if last_pos >= r.s - 0.5 and last_pos < r.e - 0.5 then skip_range(r); return end
    end
end)
mp.register_script_message("next", function() go("next", "Next episode…") end)

-- a player left paused for a long time closes itself (the position is saved as usual, continue watching resumes it), so
-- no player sits open while the display sleeps: mpv on macOS can freeze for good under a sleeping display.
-- ANI_CLI_PAUSE_QUIT minutes (default 30, 0 = never)
local pause_quit = tonumber(os.getenv("ANI_CLI_PAUSE_QUIT") or "") or 30
local paused_since = nil
mp.observe_property("pause", "bool", function(_, p) paused_since = p and mp.get_time() or nil end)
if pause_quit > 0 then
    mp.add_periodic_timer(30, function()
        if paused_since and mp.get_time() - paused_since > pause_quit * 60 and mp.get_property_native("time-pos") then
            mp.commandv("quit")
        end
    end)
end
mp.register_script_message("prev", function() go("prev", "Previous episode…") end)

local started = false -- the stream was handed to mpv (early-open mode)

mp.register_event("end-file", function(ev)
    if ev.reason == "eof" then
        reached_eof = true
        if auto_next and action == "" then action = "autonext" end
    end
    -- mpv was started idle, so it has to be closed by hand when the episode ends or fails to load
    if started and ev.reason ~= "redirect" then mp.commandv("quit") end
end)

local function set_state(state, text)
    mp.set_property_native("user-data/ani/state", state)
    mp.set_property_native("user-data/ani/text", text or "")
end

local function read_all(path)
    local f = io.open(path, "r")
    if not f then return nil end
    local data = f:read("*a")
    f:close()
    return data
end

if opts.load ~= "" then
    set_state("waiting", "Finding a stream…")
    local began = mp.get_time()
    local timer
    timer = mp.add_periodic_timer(0.1, function()
        local data = read_all(opts.load)
        if not data then
            if mp.get_time() - began > 120 then mp.commandv("quit") end -- ani-cli is gone
            return
        end
        timer:kill()
        local kv = {}
        for k, v in data:gmatch("([^\n=]+)=([^\n]*)") do kv[k] = v end
        if kv.fail then
            set_state("failed", kv.fail)
            mp.osd_message(kv.fail, 4)
            mp.add_timeout(2.5, function() mp.commandv("quit") end)
            return
        end
        if kv.referrer and kv.referrer ~= "" then mp.set_property("referrer", kv.referrer) end
        if kv.hdr and kv.hdr ~= "" then mp.set_property_native("http-header-fields", { kv.hdr }) end
        if kv.audio and kv.audio ~= "" then mp.set_property_native("audio-files", { kv.audio }) end
        if kv.start and kv.start ~= "" then mp.set_property("start", kv.start) end
        -- movie/series hosts: their own user agent, and options like demuxer-lavf-o ("prop=value|prop=value")
        if kv.ua and kv.ua ~= "" then mp.set_property("user-agent", kv.ua) end
        if kv.opts and kv.opts ~= "" then
            for pair in kv.opts:gmatch("[^|]+") do
                local k, v = pair:match("^([^=]+)=(.*)$")
                if k then mp.set_property(k, v) end
            end
        end
        set_state("loading", "Loading episode…")
        started = true
        mp.commandv("loadfile", kv.link, "replace")
        -- the subtitle file is fetched on the side (a slow host must not hold the video back)
        local sub_timer
        local sub_waited = mp.get_time()
        sub_timer = mp.add_periodic_timer(0.2, function()
            local sb = read_all(opts.load .. ".sub")
            if sb or mp.get_time() - sub_waited > 30 then
                sub_timer:kill()
                if sb and sb ~= "" then
                    local function add() mp.commandv("sub-add", sb, "select", "Subtitles", "en") end
                    if mp.get_property_native("time-pos") ~= nil then add() else mp.register_event("file-loaded", add) end
                end
            end
        end)
        -- the skip ranges are looked up while the episode already loads
        local skip_timer
        local waited = mp.get_time()
        skip_timer = mp.add_periodic_timer(0.2, function()
            local sk = read_all(opts.load .. ".skip")
            if sk then
                skip_timer:kill()
                parse_ranges(sk)
            elseif mp.get_time() - waited > 20 then
                skip_timer:kill()
            end
        end)
    end)
    mp.register_event("file-loaded", function() set_state("playing", "") end)
end

mp.register_event("shutdown", function()
    if opts.report == "" then return end
    local f = io.open(opts.report, "w")
    if not f then return end
    f:write(string.format("%.1f\t%.1f\t%s\t%s\n", last_pos, last_dur, reached_eof and "1" or "0", action))
    f:close()
end)
