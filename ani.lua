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
--
-- sources: the stream and its fallbacks are listed in user-data/ani/sources (user-data/ani/source = the one playing).
--   S, or "script-message-to ani source <n>" (glass.lua's Source menu), reloads source n where you are; one that
--   does not load goes back to the one that was playing, at the same time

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
local switching = 0    -- loadfile calls of our own: the end-file they cause must not close the player
local try_next         -- set below: moves on to the next fallback source, false when there is none

mp.register_event("end-file", function(ev)
    if switching > 0 then switching = switching - 1; return end
    if ev.reason == "eof" then
        reached_eof = true
        if auto_next and action == "" then action = "autonext" end
    end
    -- a stream that fails to open, or breaks off mid-episode: the next source, at the same position
    if started and ev.reason == "error" and try_next and try_next() then return end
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
        -- the stream and its fallbacks ("alt=link\treferrer\thdr\tua\topts\tnote" lines, best first)
        local srcs = { { link = kv.link, referrer = kv.referrer, hdr = kv.hdr, ua = kv.ua, opts = kv.opts, note = kv.note } }
        for line in data:gmatch("alt=([^\n]*)") do
            local f = {}
            for x in (line .. "\t"):gmatch("([^\t]*)\t") do f[#f + 1] = x end
            if f[1] and f[1] ~= "" then
                srcs[#srcs + 1] = { link = f[1], referrer = f[2], hdr = f[3], ua = f[4], opts = f[5], note = f[6] }
            end
        end
        local audio = (kv.audio and kv.audio ~= "") and { kv.audio } or {}
        mp.set_property_native("audio-files", audio)
        if kv.start and kv.start ~= "" then mp.set_property("start", kv.start) end
        local default_ua = mp.get_property("user-agent")
        local touched = {} -- options a source set, put back before the next one: prop -> original value
        local cur, playing, load_timer = 0, false, nil
        local back_to = nil -- a source picked by hand that does not load: { i = the one that was playing, at = where }
        -- the fetched subtitle files ({ path, lang }, the first shown at start): loadfile drops them, so they are added
        -- again after every switch, with the language that was on (or none, if subtitles were off)
        local sub_files, subs_off, sub_lang = {}, false, nil
        local lang_names = { en = "English", bg = "Bulgarian", es = "Spanish", fr = "French", de = "German", it = "Italian",
            pt = "Portuguese", ru = "Russian", ar = "Arabic", tr = "Turkish", ko = "Korean", ja = "Japanese", zh = "Chinese",
            nl = "Dutch", pl = "Polish", ro = "Romanian", el = "Greek", sr = "Serbian", hr = "Croatian", id = "Indonesian",
            vi = "Vietnamese", th = "Thai", he = "Hebrew", fa = "Persian", hi = "Hindi", ms = "Malay", tl = "Filipino",
            cs = "Czech", hu = "Hungarian", sv = "Swedish", da = "Danish", fi = "Finnish", no = "Norwegian", uk = "Ukrainian" }
        -- the versions ani-cli fetched; the first few are added, the rest wait for "Load more" in the menu
        local function add_subs()
            local have, selected = {}, false
            for _, t in ipairs(mp.get_property_native("track-list") or {}) do
                if t.type == "sub" and t["external-filename"] then have[t["external-filename"]] = true end
                if t.type == "sub" and t.selected then selected = true end
            end
            local want = sub_lang or (sub_files[1] and sub_files[1].lang)
            local waiting = 0
            for _, s in ipairs(sub_files) do
                if not s.shown then waiting = waiting + 1
                elseif not have[s.path] then
                    -- one version comes on (the first of the language), the others are there to pick
                    local on = not subs_off and not selected and s.lang == want
                    if on then selected = true end
                    local title = lang_names[s.lang] or s.lang:upper()
                    if s.title ~= "" then title = title .. " · " .. s.title end
                    mp.commandv("sub-add", s.path, on and "select" or "auto", title, s.lang)
                end
            end
            mp.set_property_native("user-data/ani/subs_more", waiting)
        end
        local function parse_subs(text)
            local l = {}
            for line in text:gmatch("[^\n]+") do
                local f = {}
                for x in (line .. "\t"):gmatch("([^\t]*)\t") do f[#f + 1] = x end
                -- "path<TAB>lang<TAB>title<TAB>shown"; older lists have "path<TAB>lang" or only the path
                if f[1] ~= "" then l[#l + 1] = { path = f[1], lang = f[2] or "en", title = f[3] or "", shown = f[4] ~= "0" } end
            end
            return l
        end
        -- "Load more" in the subtitle menu: the next three versions
        mp.register_script_message("ani-more-subs", function()
            local n = 0
            for _, s in ipairs(sub_files) do
                if not s.shown and n < 3 then s.shown, n = true, n + 1 end
            end
            if n > 0 then add_subs() end
        end)
        local names = {}
        for i, sv in ipairs(srcs) do names[i] = ((sv.note or "") ~= "" and sv.note or ("Source " .. i)):gsub("^miruro: ", "") end
        mp.set_property_native("user-data/ani/sources", names)
        local function open(i, resume_at, replacing)
            local sv = srcs[i]
            cur = i
            mp.set_property_native("user-data/ani/source", i)
            mp.set_property_native("audio-files", i == 1 and audio or {}) -- the first source's separate audio track
            for k, v in pairs(touched) do mp.set_property(k, v) end
            touched = {}
            mp.set_property("referrer", sv.referrer or "")
            mp.set_property_native("http-header-fields", (sv.hdr and sv.hdr ~= "") and { sv.hdr } or {})
            -- movie/series hosts: their own user agent, and options like demuxer-lavf-o ("prop=value|prop=value")
            mp.set_property("user-agent", (sv.ua and sv.ua ~= "") and sv.ua or default_ua)
            for pair in (sv.opts or ""):gmatch("[^|]+") do
                local k, v = pair:match("^([^=]+)=(.*)$")
                if k then
                    if touched[k] == nil then touched[k] = mp.get_property(k) or "" end
                    mp.set_property(k, v)
                end
            end
            if resume_at then mp.set_property("start", string.format("%.1f", resume_at)) end
            playing = false
            -- replacing a file that is still open makes mpv end it: that end-file is ours, not the episode's
            if replacing then switching = switching + 1 end
            started = true
            mp.commandv("loadfile", sv.link, "replace")
            -- a source that never gets to the first frame (a stalled video server) is given up after 20 s
            if load_timer then load_timer:kill() end
            if i < #srcs or back_to then
                load_timer = mp.add_timeout(tonumber(os.getenv("ANI_CLI_SOURCE_TIMEOUT") or "") or 20, function()
                    if not playing and cur == i then try_next(true) end
                end)
            end
        end
        try_next = function(replacing)
            if back_to then
                local b = back_to
                back_to = nil
                set_state("loading", "Going back…")
                mp.osd_message(names[cur] .. " did not load, back to " .. names[b.i], 3)
                open(b.i, b.at, replacing)
                return true
            end
            if cur >= #srcs then return false end
            local was = srcs[cur].note or "the source"
            local at = playing and last_pos > 5 and last_pos or nil
            set_state("loading", "Trying another source…")
            mp.osd_message(was .. " failed, trying " .. (srcs[cur + 1].note or "the next source") .. "…", 3)
            open(cur + 1, at, replacing)
            return true
        end
        mp.register_event("file-loaded", function()
            playing = true
            back_to = nil
            if load_timer then load_timer:kill() end
            if #sub_files > 0 then add_subs() end
        end)
        -- switching by hand: the same moment (and pause state) on another source
        local function switch(i)
            if not i or i < 1 or i > #srcs or (i == cur and playing) then return end
            local at = mp.get_property_number("time-pos") or (last_pos > 0 and last_pos or nil)
            if playing then back_to = { i = cur, at = at } end
            subs_off = mp.get_property("sid") == "no"
            local cur_sub = mp.get_property_native("current-tracks/sub")
            if cur_sub and cur_sub.lang then sub_lang = cur_sub.lang end
            set_state("loading", "Switching to " .. names[i] .. "…")
            mp.osd_message("Switching to " .. names[i] .. "…", 3)
            open(i, at, true)
        end
        mp.register_script_message("source", function(n) switch(tonumber(n)) end)
        mp.add_key_binding("S", "ani_next_source", function() if #srcs > 1 then switch(cur % #srcs + 1) end end)
        set_state("loading", "Loading episode…")
        open(1)
        -- the subtitle file is fetched on the side (a slow host must not hold the video back)
        local sub_timer
        local sub_waited = mp.get_time()
        sub_timer = mp.add_periodic_timer(0.2, function()
            local sb = read_all(opts.load .. ".sub")
            if sb or mp.get_time() - sub_waited > 30 then
                sub_timer:kill()
                -- added now if the video is up, else by the file-loaded handler above (and again after every switch)
                if sb and sb ~= "" then
                    sub_files = parse_subs(sb)
                    if mp.get_property_native("time-pos") ~= nil then add_subs() end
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
