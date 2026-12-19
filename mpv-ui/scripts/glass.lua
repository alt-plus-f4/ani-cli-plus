-- glass.lua: IINA-style floating control panel for mpv, drawn with ASS vector shapes (Catppuccin Mocha).
--   * frosted panel: vertical gradient, lit rim, soft shadow; timeline with knob, times, hover tooltip, AniSkip marks
--   * -10s / play / +10s, volume, subtitle settings popover, speed, fullscreen
--   * traffic lights + a top bar like design A (show, episode title, meta); everything fades in on mouse move, out when idle
--   * menus styled like cinejoy's (Mantle panels, 40 px rows, a green check): Subtitles (one panel), Source, Settings,
--     Keyboard shortcuts, the Auto skip dropdown; subtitle settings persist in ~/.local/state/ani-cli/mpv-subs.conf
--   * auto sync to audio: the subtitle track is lined up with the speech ffmpeg hears (start_sync)
-- ASS cannot blur what is behind it, so the glass is a frosted gradient, a lit rim and a shadow, not a real backdrop blur.
-- Clicks are captured only over the panel, so the window can still be dragged anywhere else.

local mp = require("mp")
local opts = { report = "", state = "", skip = "", show = "", pop = "", load = "", dump = "" } -- show=1 keeps the panel up, pop=1 opens subtitles (for screenshots)
require("mp.options").read_options(opts, "ani")

local C = {
    base = "1e1e2e", mantle = "181825", crust = "11111b", text = "cdd6f4", sub = "a6adc8", overlay = "6c7086",
    surface = "313244", mauve = "cba6f7", red = "f38ba8", yellow = "f9e2af", green = "a6e3a1", peach = "fab387",
}
local SUB_COLORS = { "cdd6f4", "f9e2af", "a6e3a1", "89dceb", "cba6f7", "f5c2e7", "fab387" } -- Catppuccin Mocha
-- the bars above and below (or beside) the video when its shape differs from the window's: mpv's background-color.
-- black, then Mocha crust, mantle, base (the default in mpv.conf), surface0, surface1
local BAR_COLORS = { "000000", "11111b", "181825", "1e1e2e", "313244", "45475a" }
local FONT = "Nunito" -- Nunito Regular / SemiBold / Bold in fonts/ (SIL OFL, see mpv-ui/Nunito-OFL.txt; nothing but fonts may live in fonts/); mpv.conf points libass there

local function hx(c) return string.format("&H%s%s%s&", c:sub(5, 6), c:sub(3, 4), c:sub(1, 2)) end
local function lerp(a, b, t) return a + (b - a) * t end
local function mix(c1, c2, t)
    local function ch(c, i) return tonumber(c:sub(i, i + 1), 16) end
    return string.format("%02x%02x%02x", lerp(ch(c1, 1), ch(c2, 1), t), lerp(ch(c1, 3), ch(c2, 3), t), lerp(ch(c1, 5), ch(c2, 5), t))
end

local ov = mp.create_osd_overlay("ass-events")
local last_move, mx, my, inside = -10, -1, -1, false
local cursor_hidden = nil
local load_anim, load_text, load_since = 0, "Loading episode…", nil
local bar_anim, bar_since = 0, nil -- the loading bar while seeking / buffering
local amul, yoff, anim, pop_anim, last_tick, appearing, ub = 1, 0, 0, 0, nil, false, 1 -- animation state; ub = unscaled ui unit
-- which popover is open (for screenshots: pop=1 subtitles, 2 shortcuts, 3 the Auto skip dropdown, 4 subtitle style,
-- 5 settings, 6 sources)
local POPS = { "subs", "keys", "skip", "style", "set", "src" }
local dragging, hover, binding_on, popup = nil, nil, false, POPS[tonumber(opts.pop) or 0] ~= nil
local dbl_on = false -- the double-click swallow binding (update_binding)
local wheel_on, typing_on = false, false -- the track-list wheel and the search field's typing bindings
local pop_kind = POPS[tonumber(opts.pop) or 0] or "subs"
local w, h, u = 1280, 720, 1
local g, hits, lines = {}, {}, {}
local lifted = 0
local sync_check = nil -- when tick last looked whether auto sync has a new track to do

local ranges, ranges_src = {}, nil
local function parse_ranges(str)
    ranges = {}
    for k, s, e in string.gmatch(str or "", "([%a%-]+):([%d%.]+):([%d%.]+)") do
        ranges[#ranges + 1] = { kind = k, s = tonumber(s), e = tonumber(e) }
    end
end
parse_ranges(opts.skip)
-- ani.lua publishes the AniSkip ranges once they are known (with the early-open player that is after start-up)
local function sync_ranges()
    local src = mp.get_property_native("user-data/ani/ranges")
    if src ~= nil and src ~= ranges_src then ranges_src = src; parse_ranges(src) end
end
-- the range the playhead is in, for the "Skip intro" button (nil outside one)
local function current_range(pos)
    for _, r in ipairs(ranges) do
        if pos >= r.s and pos < r.e - 0.5 then return r end
    end
end
local function skip_label(kind)
    if kind:match("ed$") then return "Skip ending" elseif kind == "recap" then return "Skip recap" end
    return "Skip intro"
end

-- ---------------------------------------------------------------- persisted subtitle settings
local state_file = (os.getenv("HOME") or "") .. "/.local/state/ani-cli/mpv-subs.conf"
-- outline = sub-outline-size, shadow = sub-shadow-offset, bg = background box opacity in % (0 = off).
-- mpv has one colour for both the shadow and the box (sub-shadow-color is an alias of sub-back-color), so it follows
-- whichever is in use: a dark translucent shadow, or the Mocha mantle box at the chosen opacity
local sub_bg = 0
-- auto sync to audio (see start_sync): on/off is remembered; key = the file and track it last ran for
local sync = { on = false, key = nil, state = nil, delay = nil }
local function save_subs()
    local f = io.open(state_file, "w")
    if not f then return end
    f:write(string.format("scale=%.2f\npos=%d\nbg=%d\ncolor=%s\noutline=%.2f\nshadow=%.1f\nbars=%s\nautosync=%d\n", mp.get_property_number("sub-scale") or 1,
        mp.get_property_number("sub-pos") or 100, sub_bg, (mp.get_property("sub-color") or "#cdd6f4"):sub(-6):lower(),
        mp.get_property_number("sub-outline-size") or 1.65, mp.get_property_number("sub-shadow-offset") or 0,
        (mp.get_property("background-color") or "#1e1e2e"):sub(-6):lower(), sync.on and 1 or 0))
    f:close()
end
local function set_bg(pct)
    sub_bg = math.max(0, math.min(100, pct))
    if sub_bg > 0 then
        mp.set_property("sub-border-style", "background-box")
        mp.set_property("sub-back-color", string.format("#%02X181825", math.floor(sub_bg * 2.55 + 0.5)))
    else
        mp.set_property("sub-border-style", "outline-and-shadow")
        mp.set_property("sub-back-color", "#99000000")
    end
end
set_bg(0)
do
    local f = io.open(state_file, "r")
    if f then
        for k, v in f:read("*a"):gmatch("(%w+)=([%w%.%-]+)") do
            if k == "scale" then mp.set_property_number("sub-scale", tonumber(v))
            elseif k == "pos" then mp.set_property_number("sub-pos", tonumber(v))
            elseif k == "box" then set_bg(tonumber(v) == 1 and 70 or 0) -- older files: background on/off
            elseif k == "bg" then set_bg(tonumber(v) or 0)
            elseif k == "outline" then mp.set_property_number("sub-outline-size", tonumber(v))
            elseif k == "shadow" then mp.set_property_number("sub-shadow-offset", tonumber(v))
            elseif k == "color" and #v == 6 then mp.set_property("sub-color", "#" .. v)
            elseif k == "bars" and #v == 6 then mp.set_property("background-color", "#" .. v)
            elseif k == "autosync" then sync.on = v == "1" end
        end
        f:close()
    end
end

-- ---------------------------------------------------------------- drawing primitives
local function al(a) return string.format("&H%02X&", math.floor(255 - (255 - a) * amul + 0.5)) end

local function rrect(x, y, rw, rh, r)
    -- edges on whole pixels: half-pixel edges come out blurry
    local x1, y1 = math.floor(x + 0.5), math.floor(y + 0.5)
    rw, rh = math.floor(x + rw + 0.5) - x1, math.floor(y + rh + 0.5) - y1
    x, y = x1, y1
    r = math.min(r, rw / 2, rh / 2)
    local k = 0.5523 * r
    return string.format(
        "m %.1f %.1f l %.1f %.1f b %.1f %.1f %.1f %.1f %.1f %.1f l %.1f %.1f b %.1f %.1f %.1f %.1f %.1f %.1f " ..
        "l %.1f %.1f b %.1f %.1f %.1f %.1f %.1f %.1f l %.1f %.1f b %.1f %.1f %.1f %.1f %.1f %.1f",
        x + r, y, x + rw - r, y,
        x + rw - r + k, y, x + rw, y + r - k, x + rw, y + r,
        x + rw, y + rh - r,
        x + rw, y + rh - r + k, x + rw - r + k, y + rh, x + rw - r, y + rh,
        x + r, y + rh,
        x + r - k, y + rh, x, y + rh - r + k, x, y + rh - r,
        x, y + r,
        x, y + r - k, x + r - k, y, x + r, y)
end
local function circle(cx, cy, r) return rrect(cx - r, cy - r, 2 * r, 2 * r, r) end

-- path filled and/or stroked. fill/border = {hex, alpha 0..255}
local function shape(path, fill, border, bw, blur, clip)
    local t = string.format("{\\an7\\pos(0,%.2f)\\p1\\shad0\\blur%.1f\\bord%.1f", yoff, blur or 0, border and bw or 0)
    t = t .. "\\1c" .. hx(fill and fill[1] or C.base) .. "\\1a" .. (fill and al(fill[2]) or "&HFF&")
    if border then t = t .. "\\3c" .. hx(border[1]) .. "\\3a" .. al(border[2]) end
    if clip then t = t .. string.format("\\clip(%d,%d,%d,%d)", clip[1], clip[2] + yoff, clip[3], clip[4] + yoff) end
    lines[#lines + 1] = t .. "}" .. path
end
local function label(str, x, y, size, color, a, anchor, bold)
    -- real font weights, no fake-bold outline: regular text Nunito Regular, anything marked bold (true or an old outline
    -- width) Nunito SemiBold, like the mockups. positions on whole pixels for crisp text
    -- the SemiBold file names its family "Nunito SemiBold" (libass matches that name, not a weight of "Nunito").
    -- Nunito's tall line metrics draw it smaller than SF Rounded at the same size, hence the 1.3 factor
    -- regular text: SemiBold, bold text: Bold (Nunito's own weights, a step heavier than its Regular reads in mpv)
    local fam, b = bold and FONT or "Nunito SemiBold", bold and 1 or 0
    lines[#lines + 1] = string.format("{\\an%d\\pos(%d,%.2f)\\fn%s\\fs%.1f\\b%d\\bord0\\shad0\\1c%s\\1a%s}%s",
        anchor or 5, math.floor(x + 0.5), math.floor(y + 0.5) + yoff, fam, size * 1.3, b, hx(color), al(a or 0), str)
end

-- vertical gradient fill of a rounded rect, built from clipped bands
local function vgrad(x, y, rw, rh, r, c1, a1, c2, a2, bands)
    local path = rrect(x, y, rw, rh, r)
    for i = 0, bands - 1 do
        local t = (i + 0.5) / bands
        local y1, y2 = math.floor(y + rh * i / bands), math.floor(y + rh * (i + 1) / bands + 0)
        shape(path, { mix(c1, c2, t), lerp(a1, a2, t) }, nil, 0, 0, { math.floor(x) - 2, y1, math.ceil(x + rw) + 2, y2 })
    end
end

local function glass(x, y, rw, rh, r)
    shape(rrect(x + 2 * u, y + 14 * u, rw - 4 * u, rh, r), { "000000", 140 }, nil, 0, 18 * u) -- shadow
    vgrad(x, y, rw, rh, r, "15151d", 92, "0a0a10", 70, 14) -- translucent dark body
end

-- hit registry (drawn order; the last match wins)
local function add_hit(id, kind, a, b, c, d) hits[#hits + 1] = { id = id, kind = kind, a = a, b = b, c = c, d = d } end
local function find_hit(x, y)
    for i = #hits, 1, -1 do
        local q = hits[i]
        if q.kind == "rect" then
            if x >= q.a and x <= q.a + q.c and y >= q.b and y <= q.b + q.d then return q.id end
        elseif (x - q.a) ^ 2 + (y - q.b) ^ 2 <= q.c ^ 2 then return q.id end
    end
    return nil
end

local function fmt(t)
    t = math.max(0, t or 0)
    local hh, mm, ss = math.floor(t / 3600), math.floor(t % 3600 / 60), math.floor(t % 60)
    if hh > 0 then return string.format("%d:%02d:%02d", hh, mm, ss) end
    return string.format("%d:%02d", mm, ss)
end

-- ICONS:BEGIN (generated by icons/build.py from icons/*.svg, Material Icons, Apache-2.0)
local ICONS = {
    closed_caption = {"m",19.000,4.000,"l",5.000,4.000,"b",3.895,4.000,3.000,4.895,3.000,6.000,"l",3.000,18.000,"b",3.000,19.105,3.895,20.000,5.000,20.000,"l",19.000,20.000,"b",20.100,20.000,21.000,19.100,21.000,18.000,"l",21.000,6.000,"b",21.000,4.900,20.100,4.000,19.000,4.000,"l",19.000,4.000,"m",11.000,10.500,"b",11.000,10.780,10.780,11.000,10.500,11.000,"l",10.000,11.000,"b",9.720,11.000,9.500,10.780,9.500,10.500,"l",7.500,10.500,"l",7.500,13.500,"l",9.500,13.500,"b",9.500,13.220,9.720,13.000,10.000,13.000,"l",10.500,13.000,"b",10.780,13.000,11.000,13.220,11.000,13.500,"l",11.000,14.000,"b",11.000,14.550,10.550,15.000,10.000,15.000,"l",7.000,15.000,"b",6.450,15.000,6.000,14.550,6.000,14.000,"l",6.000,10.000,"b",6.000,9.450,6.450,9.000,7.000,9.000,"l",10.000,9.000,"b",10.550,9.000,11.000,9.450,11.000,10.000,"l",11.000,10.500,"l",11.000,10.500,"m",18.000,10.500,"b",18.000,10.780,17.780,11.000,17.500,11.000,"l",17.000,11.000,"b",16.720,11.000,16.500,10.780,16.500,10.500,"l",14.500,10.500,"l",14.500,13.500,"l",16.500,13.500,"b",16.500,13.220,16.720,13.000,17.000,13.000,"l",17.500,13.000,"b",17.780,13.000,18.000,13.220,18.000,13.500,"l",18.000,14.000,"b",18.000,14.550,17.550,15.000,17.000,15.000,"l",14.000,15.000,"b",13.450,15.000,13.000,14.550,13.000,14.000,"l",13.000,10.000,"b",13.000,9.450,13.450,9.000,14.000,9.000,"l",17.000,9.000,"b",17.550,9.000,18.000,9.450,18.000,10.000,"l",18.000,10.500,"l",18.000,10.500},
    forward_10 = {"m",18.920,13.000,"b",18.420,13.000,18.010,13.370,17.940,13.860,"b",17.696,15.544,16.749,17.046,15.334,17.991,"b",13.919,18.937,12.170,19.238,10.520,18.820,"b",8.270,18.280,6.610,16.550,6.130,14.290,"b",5.744,12.514,6.183,10.658,7.323,9.242,"b",8.463,7.826,10.182,7.002,12.000,7.000,"l",12.000,9.790,"b",12.000,10.240,12.540,10.460,12.850,10.140,"l",16.640,6.350,"b",16.840,6.150,16.840,5.840,16.640,5.640,"l",12.850,1.850,"b",12.706,1.709,12.491,1.668,12.305,1.747,"b",12.119,1.825,11.999,2.008,12.000,2.210,"l",12.000,5.000,"b",7.060,5.000,3.160,9.480,4.160,14.600,"b",4.760,17.710,7.060,20.100,10.150,20.790,"b",14.980,21.870,19.300,18.590,19.920,14.120,"b",20.010,13.530,19.520,13.000,18.920,13.000,"l",18.920,13.000,"m",10.900,16.000,"l",10.900,11.730,"l",10.810,11.730,"l",9.040,12.360,"l",9.040,13.050,"l",10.050,12.740,"l",10.050,16.000,"l",10.900,16.000,"m",14.320,11.780,"b",14.140,11.710,13.950,11.680,13.730,11.680,"b",13.510,11.680,13.320,11.710,13.140,11.780,"b",12.960,11.850,12.810,11.960,12.690,12.110,"b",12.570,12.260,12.460,12.450,12.400,12.680,"b",12.340,12.910,12.300,13.180,12.300,13.500,"l",12.300,14.240,"b",12.300,14.560,12.340,14.840,12.410,15.060,"b",12.480,15.280,12.580,15.480,12.710,15.630,"b",12.840,15.780,12.990,15.890,13.170,15.960,"b",13.350,16.030,13.540,16.060,13.760,16.060,"b",13.980,16.060,14.170,16.030,14.350,15.960,"b",14.530,15.890,14.680,15.780,14.800,15.630,"b",14.920,15.480,15.020,15.290,15.090,15.060,"b",15.160,14.830,15.190,14.560,15.190,14.240,"l",15.190,13.500,"b",15.190,13.180,15.150,12.900,15.080,12.680,"b",15.010,12.460,14.910,12.260,14.780,12.110,"b",14.650,11.960,14.490,11.850,14.320,11.780,"l",14.320,11.780,"m",14.330,14.350,"b",14.330,14.540,14.320,14.700,14.290,14.830,"b",14.260,14.960,14.230,15.070,14.180,15.150,"b",14.130,15.230,14.070,15.290,13.990,15.320,"b",13.910,15.350,13.830,15.370,13.740,15.370,"b",13.650,15.370,13.560,15.350,13.490,15.320,"b",13.420,15.290,13.350,15.230,13.300,15.150,"b",13.250,15.070,13.210,14.960,13.180,14.830,"b",13.150,14.700,13.140,14.540,13.140,14.350,"l",13.140,13.380,"b",13.140,13.190,13.150,13.030,13.180,12.900,"b",13.210,12.770,13.240,12.670,13.300,12.590,"b",13.360,12.510,13.410,12.450,13.490,12.420,"b",13.570,12.390,13.650,12.370,13.740,12.370,"b",13.830,12.370,13.920,12.390,13.990,12.420,"b",14.060,12.450,14.130,12.510,14.180,12.590,"b",14.230,12.670,14.270,12.770,14.300,12.900,"b",14.330,13.030,14.340,13.190,14.340,13.380,"l",14.340,14.350,"l",14.330,14.350},
    fullscreen = {"m",6.000,14.000,"b",5.450,14.000,5.000,14.450,5.000,15.000,"l",5.000,18.000,"b",5.000,18.550,5.450,19.000,6.000,19.000,"l",9.000,19.000,"b",9.550,19.000,10.000,18.550,10.000,18.000,"b",10.000,17.450,9.550,17.000,9.000,17.000,"l",7.000,17.000,"l",7.000,15.000,"b",7.000,14.450,6.550,14.000,6.000,14.000,"l",6.000,14.000,"m",6.000,10.000,"b",6.550,10.000,7.000,9.550,7.000,9.000,"l",7.000,7.000,"l",9.000,7.000,"b",9.550,7.000,10.000,6.550,10.000,6.000,"b",10.000,5.450,9.550,5.000,9.000,5.000,"l",6.000,5.000,"b",5.450,5.000,5.000,5.450,5.000,6.000,"l",5.000,9.000,"b",5.000,9.550,5.450,10.000,6.000,10.000,"l",6.000,10.000,"m",17.000,17.000,"l",15.000,17.000,"b",14.450,17.000,14.000,17.450,14.000,18.000,"b",14.000,18.550,14.450,19.000,15.000,19.000,"l",18.000,19.000,"b",18.550,19.000,19.000,18.550,19.000,18.000,"l",19.000,15.000,"b",19.000,14.450,18.550,14.000,18.000,14.000,"b",17.450,14.000,17.000,14.450,17.000,15.000,"l",17.000,17.000,"l",17.000,17.000,"m",14.000,6.000,"b",14.000,6.550,14.450,7.000,15.000,7.000,"l",17.000,7.000,"l",17.000,9.000,"b",17.000,9.550,17.450,10.000,18.000,10.000,"b",18.550,10.000,19.000,9.550,19.000,9.000,"l",19.000,6.000,"b",19.000,5.450,18.550,5.000,18.000,5.000,"l",15.000,5.000,"b",14.450,5.000,14.000,5.450,14.000,6.000,"l",14.000,6.000},
    fullscreen_exit = {"m",6.000,16.000,"l",8.000,16.000,"l",8.000,18.000,"b",8.000,18.550,8.450,19.000,9.000,19.000,"b",9.550,19.000,10.000,18.550,10.000,18.000,"l",10.000,15.000,"b",10.000,14.450,9.550,14.000,9.000,14.000,"l",6.000,14.000,"b",5.450,14.000,5.000,14.450,5.000,15.000,"b",5.000,15.550,5.450,16.000,6.000,16.000,"l",6.000,16.000,"m",8.000,8.000,"l",6.000,8.000,"b",5.450,8.000,5.000,8.450,5.000,9.000,"b",5.000,9.550,5.450,10.000,6.000,10.000,"l",9.000,10.000,"b",9.550,10.000,10.000,9.550,10.000,9.000,"l",10.000,6.000,"b",10.000,5.450,9.550,5.000,9.000,5.000,"b",8.450,5.000,8.000,5.450,8.000,6.000,"l",8.000,8.000,"l",8.000,8.000,"m",15.000,19.000,"b",15.550,19.000,16.000,18.550,16.000,18.000,"l",16.000,16.000,"l",18.000,16.000,"b",18.550,16.000,19.000,15.550,19.000,15.000,"b",19.000,14.450,18.550,14.000,18.000,14.000,"l",15.000,14.000,"b",14.450,14.000,14.000,14.450,14.000,15.000,"l",14.000,18.000,"b",14.000,18.550,14.450,19.000,15.000,19.000,"l",15.000,19.000,"m",16.000,8.000,"l",16.000,6.000,"b",16.000,5.450,15.550,5.000,15.000,5.000,"b",14.450,5.000,14.000,5.450,14.000,6.000,"l",14.000,9.000,"b",14.000,9.550,14.450,10.000,15.000,10.000,"l",18.000,10.000,"b",18.550,10.000,19.000,9.550,19.000,9.000,"b",19.000,8.450,18.550,8.000,18.000,8.000,"l",16.000,8.000,"l",16.000,8.000},
    pause = {"m",8.000,19.000,"b",9.100,19.000,10.000,18.100,10.000,17.000,"l",10.000,7.000,"b",10.000,5.900,9.100,5.000,8.000,5.000,"b",6.900,5.000,6.000,5.900,6.000,7.000,"l",6.000,17.000,"b",6.000,18.100,6.900,19.000,8.000,19.000,"l",8.000,19.000,"m",14.000,7.000,"l",14.000,17.000,"b",14.000,18.100,14.900,19.000,16.000,19.000,"b",17.100,19.000,18.000,18.100,18.000,17.000,"l",18.000,7.000,"b",18.000,5.900,17.100,5.000,16.000,5.000,"b",14.900,5.000,14.000,5.900,14.000,7.000,"l",14.000,7.000},
    play_arrow = {"m",8.000,6.820,"l",8.000,17.180,"b",8.000,17.970,8.870,18.450,9.540,18.020,"l",17.680,12.840,"b",17.970,12.657,18.145,12.338,18.145,11.995,"b",18.145,11.652,17.970,11.333,17.680,11.150,"l",9.540,5.980,"b",9.233,5.781,8.841,5.767,8.520,5.942,"b",8.199,6.117,7.999,6.454,8.000,6.820,"l",8.000,6.820},
    replay_10 = {"m",11.990,5.000,"l",11.990,2.210,"b",11.990,1.760,11.450,1.540,11.140,1.860,"l",7.350,5.650,"b",7.150,5.850,7.150,6.160,7.350,6.360,"l",11.140,10.150,"b",11.283,10.290,11.495,10.331,11.680,10.255,"b",11.865,10.179,11.987,10.000,11.990,9.800,"l",11.990,7.000,"b",15.720,7.000,18.670,10.420,17.850,14.290,"b",17.380,16.560,15.540,18.390,13.280,18.860,"b",9.710,19.610,6.530,17.160,6.050,13.850,"b",5.983,13.361,5.564,12.997,5.070,13.000,"b",4.470,13.000,3.990,13.530,4.070,14.130,"b",4.690,18.520,8.870,21.770,13.600,20.850,"b",16.720,20.240,19.230,17.730,19.840,14.610,"b",20.830,9.480,16.940,5.000,11.990,5.000,"l",11.990,5.000,"m",10.890,16.000,"l",10.040,16.000,"l",10.040,12.740,"l",9.030,13.050,"l",9.030,12.360,"l",10.800,11.730,"l",10.890,11.730,"l",10.890,16.000,"l",10.890,16.000,"m",15.170,14.240,"b",15.170,14.560,15.140,14.840,15.070,15.060,"b",15.000,15.280,14.900,15.480,14.780,15.630,"b",14.660,15.780,14.500,15.890,14.330,15.960,"b",14.160,16.030,13.960,16.060,13.740,16.060,"b",13.520,16.060,13.330,16.030,13.150,15.960,"b",12.970,15.890,12.820,15.780,12.690,15.630,"b",12.560,15.480,12.460,15.290,12.390,15.060,"b",12.320,14.830,12.280,14.560,12.280,14.240,"l",12.280,13.500,"b",12.280,13.180,12.310,12.900,12.380,12.680,"b",12.450,12.460,12.550,12.260,12.670,12.110,"b",12.790,11.960,12.950,11.850,13.120,11.780,"b",13.290,11.710,13.490,11.680,13.710,11.680,"b",13.930,11.680,14.120,11.710,14.300,11.780,"b",14.480,11.850,14.630,11.960,14.760,12.110,"b",14.890,12.260,14.990,12.450,15.060,12.680,"b",15.130,12.910,15.170,13.180,15.170,13.500,"l",15.170,14.240,"l",15.170,14.240,"m",14.320,13.380,"b",14.320,13.190,14.310,13.030,14.280,12.900,"b",14.250,12.770,14.210,12.670,14.160,12.590,"b",14.110,12.510,14.050,12.450,13.970,12.420,"b",13.890,12.390,13.810,12.370,13.720,12.370,"b",13.630,12.370,13.540,12.390,13.470,12.420,"b",13.400,12.450,13.330,12.510,13.280,12.590,"b",13.230,12.670,13.190,12.770,13.160,12.900,"b",13.130,13.030,13.120,13.190,13.120,13.380,"l",13.120,14.350,"b",13.120,14.540,13.130,14.700,13.160,14.830,"b",13.190,14.960,13.230,15.070,13.280,15.150,"b",13.330,15.230,13.390,15.290,13.470,15.320,"b",13.550,15.350,13.630,15.370,13.720,15.370,"b",13.810,15.370,13.900,15.350,13.970,15.320,"b",14.040,15.290,14.110,15.230,14.160,15.150,"b",14.210,15.070,14.250,14.960,14.270,14.830,"b",14.290,14.700,14.310,14.540,14.310,14.350,"l",14.310,13.380,"l",14.320,13.380},
    volume_down = {"m",18.500,12.000,"b",18.500,10.291,17.531,8.730,16.000,7.970,"l",16.000,16.020,"b",17.480,15.290,18.500,13.770,18.500,12.000,"l",18.500,12.000,"m",5.000,10.000,"l",5.000,14.000,"b",5.000,14.550,5.450,15.000,6.000,15.000,"l",9.000,15.000,"l",12.290,18.290,"b",12.920,18.920,14.000,18.470,14.000,17.580,"l",14.000,6.410,"b",14.000,5.520,12.920,5.070,12.290,5.700,"l",9.000,9.000,"l",6.000,9.000,"b",5.450,9.000,5.000,9.450,5.000,10.000,"l",5.000,10.000},
    volume_off = {"m",3.630,3.630,"b",3.443,3.817,3.338,4.070,3.338,4.335,"b",3.338,4.600,3.443,4.853,3.630,5.040,"l",7.290,8.700,"l",7.000,9.000,"l",4.000,9.000,"b",3.450,9.000,3.000,9.450,3.000,10.000,"l",3.000,14.000,"b",3.000,14.550,3.450,15.000,4.000,15.000,"l",7.000,15.000,"l",10.290,18.290,"b",10.920,18.920,12.000,18.470,12.000,17.580,"l",12.000,13.410,"l",16.180,17.590,"b",15.690,17.960,15.160,18.270,14.580,18.500,"b",14.220,18.650,14.000,19.030,14.000,19.420,"b",14.000,20.140,14.730,20.600,15.390,20.330,"b",16.190,20.000,16.940,19.560,17.610,19.020,"l",18.950,20.360,"b",19.339,20.749,19.971,20.749,20.360,20.360,"b",20.749,19.971,20.749,19.339,20.360,18.950,"l",5.050,3.630,"b",4.660,3.240,4.030,3.240,3.630,3.630,"l",3.630,3.630,"m",19.000,12.000,"b",19.000,12.820,18.850,13.610,18.590,14.340,"l",20.120,15.870,"b",20.680,14.700,21.000,13.390,21.000,12.000,"b",21.000,8.170,18.600,4.890,15.220,3.600,"b",14.630,3.370,14.000,3.830,14.000,4.460,"l",14.000,4.650,"b",14.000,5.030,14.250,5.360,14.610,5.500,"b",17.180,6.540,19.000,9.060,19.000,12.000,"l",19.000,12.000,"m",10.290,5.710,"l",10.120,5.880,"l",12.000,7.760,"l",12.000,6.410,"b",12.000,5.520,10.920,5.080,10.290,5.710,"l",10.290,5.710,"m",16.500,12.000,"b",16.500,10.291,15.531,8.730,14.000,7.970,"l",14.000,9.760,"l",16.480,12.240,"b",16.490,12.160,16.500,12.080,16.500,12.000,"l",16.500,12.000},
    volume_up = {"m",3.000,10.000,"l",3.000,14.000,"b",3.000,14.550,3.450,15.000,4.000,15.000,"l",7.000,15.000,"l",10.290,18.290,"b",10.920,18.920,12.000,18.470,12.000,17.580,"l",12.000,6.410,"b",12.000,5.520,10.920,5.070,10.290,5.700,"l",7.000,9.000,"l",4.000,9.000,"b",3.450,9.000,3.000,9.450,3.000,10.000,"l",3.000,10.000,"m",16.500,12.000,"b",16.500,10.291,15.531,8.730,14.000,7.970,"l",14.000,16.020,"b",15.480,15.290,16.500,13.770,16.500,12.000,"l",16.500,12.000,"m",14.000,4.450,"l",14.000,4.650,"b",14.000,5.030,14.250,5.360,14.600,5.500,"b",17.180,6.530,19.000,9.060,19.000,12.000,"b",19.000,14.940,17.180,17.470,14.600,18.500,"b",14.240,18.640,14.000,18.970,14.000,19.350,"l",14.000,19.550,"b",14.000,20.180,14.630,20.620,15.210,20.400,"b",18.600,19.110,21.000,15.840,21.000,12.000,"b",21.000,8.160,18.600,4.890,15.210,3.600,"b",14.630,3.370,14.000,3.820,14.000,4.450,"l",14.000,4.450},
}
-- ICONS:END

-- ---------------------------------------------------------------- icons
-- draws an SVG icon (24x24 grid) centred on cx,cy at the given pixel size
local function svg(name, cx, cy, size, color)
    local t, k, out, i = ICONS[name], size / 24, {}, 1
    if not t then return end
    while i <= #t do
        local c = t[i]; out[#out + 1] = c; i = i + 1
        for _ = 1, (c == "b" and 3 or 1) do
            out[#out + 1] = string.format("%.1f %.1f", cx + (t[i] - 12) * k, cy + (t[i + 1] - 12) * k); i = i + 2
        end
    end
    shape(table.concat(out, " "), { color, 0 })
end

-- ---------------------------------------------------------------- outline icons
-- strokes on a 24x24 grid (like the mockup's icons: 2 px lines, round caps and joins), centred on cx,cy at `size` px.
-- each segment is a filled quad plus a dot at every joint, so corners and ends come out round
local function stroke(cx, cy, size, color, pts, sw)
    local k = size / 24
    local wd = (sw or 1.5) * k / 2 -- 1.5 on the 24 grid: about 1.5 px lines, like the design's icons
    local function P(i) return cx + (pts[i][1] - 12) * k, cy + (pts[i][2] - 12) * k end
    for i = 1, #pts do
        local x1, y1 = P(i)
        shape(string.format("m %.2f %.2f b %.2f %.2f %.2f %.2f %.2f %.2f b %.2f %.2f %.2f %.2f %.2f %.2f b %.2f %.2f %.2f %.2f %.2f %.2f b %.2f %.2f %.2f %.2f %.2f %.2f",
            x1 + wd, y1, x1 + wd, y1 + 0.55 * wd, x1 + 0.55 * wd, y1 + wd, x1, y1 + wd, x1 - 0.55 * wd, y1 + wd, x1 - wd, y1 + 0.55 * wd, x1 - wd, y1,
            x1 - wd, y1 - 0.55 * wd, x1 - 0.55 * wd, y1 - wd, x1, y1 - wd, x1 + 0.55 * wd, y1 - wd, x1 + wd, y1 - 0.55 * wd, x1 + wd, y1), { color, 0 })
        if i < #pts then
            local x2, y2 = P(i + 1)
            local dx, dy = x2 - x1, y2 - y1
            local len = math.sqrt(dx * dx + dy * dy)
            if len > 0 then
                local nx, ny = -dy / len * wd, dx / len * wd
                shape(string.format("m %.2f %.2f l %.2f %.2f l %.2f %.2f l %.2f %.2f", x1 + nx, y1 + ny, x2 + nx, y2 + ny, x2 - nx, y2 - ny, x1 - nx, y1 - ny), { color, 0 })
            end
        end
    end
end
-- points along an arc (degrees, 0 = right, clockwise on screen) of radius r around (x, y) in grid units
local function arc(x, y, r, a0, a1, n)
    local out = {}
    n = n or 14
    for i = 0, n do
        local a = math.rad(a0 + (a1 - a0) * i / n)
        out[#out + 1] = { x + r * math.cos(a), y + r * math.sin(a) }
    end
    return out
end
local function concat(...)
    local out = {}
    for _, t in ipairs({ ... }) do for _, p in ipairs(t) do out[#out + 1] = p end end
    return out
end
-- rounded rectangle outline in grid units
local function rbox(x, y, bw2, bh2, r)
    return concat(arc(x + bw2 - r, y + r, r, -90, 0, 5), arc(x + bw2 - r, y + bh2 - r, r, 0, 90, 5),
        arc(x + r, y + bh2 - r, r, 90, 180, 5), arc(x + r, y + r, r, 180, 270, 5), { { x + bw2 - r, y } })
end
local function oicon(name, cx, cy, size, color)
    if name == "back" or name == "fwd" then
        -- the mockup's rotate icon: a circle from the left round the bottom to the top-left, an L arrow head there,
        -- mirrored for forward; "10" inside
        local m = name == "fwd" and -1 or 1
        local pts = arc(12, 12, 9, 180, -132, 22)
        local head = { { 3, 3.5 }, { 3, 9 }, { 8.5, 9 } }
        if m < 0 then
            for _, p in ipairs(pts) do p[1] = 24 - p[1] end
            for _, p in ipairs(head) do p[1] = 24 - p[1] end
        end
        stroke(cx, cy, size, color, pts)
        stroke(cx, cy, size, color, head)
        label("10", cx, cy + 0.8 * size / 24, size * 0.3, color, 0, 5, true)
    elseif name == "prev" or name == "next" then
        local m = name == "next" and 1 or -1
        local function X(v) return 12 + (v - 12) * m end
        stroke(cx, cy, size, color, { { X(6), 6 }, { X(14.5), 12 }, { X(6), 18 }, { X(6), 6 } })
        stroke(cx, cy, size, color, { { X(18), 6 }, { X(18), 18 } })
    elseif name:find("^volume") then
        stroke(cx, cy, size, color, { { 11, 5 }, { 6, 9 }, { 3, 9 }, { 3, 15 }, { 6, 15 }, { 11, 19 }, { 11, 5 } })
        if name == "volume_off" then
            stroke(cx, cy, size, color, { { 15.5, 9.5 }, { 20.5, 14.5 } })
            stroke(cx, cy, size, color, { { 20.5, 9.5 }, { 15.5, 14.5 } })
        else
            stroke(cx, cy, size, color, arc(12.5, 12, 3.5, -45, 45, 8))
            if name == "volume_up" then stroke(cx, cy, size, color, arc(12.5, 12, 7, -48, 48, 12)) end
        end
    elseif name == "cc" then
        stroke(cx, cy, size, color, rbox(3, 5, 18, 14, 3))
        stroke(cx, cy, size, color, { { 7, 12.5 }, { 10, 12.5 } })
        stroke(cx, cy, size, color, { { 13, 12.5 }, { 17, 12.5 } })
        stroke(cx, cy, size, color, { { 7, 15.5 }, { 14, 15.5 } })
    elseif name == "full" then
        stroke(cx, cy, size, color, { { 4, 9 }, { 4, 4 }, { 9, 4 } })
        stroke(cx, cy, size, color, { { 15, 4 }, { 20, 4 }, { 20, 9 } })
        stroke(cx, cy, size, color, { { 20, 15 }, { 20, 20 }, { 15, 20 } })
        stroke(cx, cy, size, color, { { 9, 20 }, { 4, 20 }, { 4, 15 } })
    elseif name == "full_exit" then
        stroke(cx, cy, size, color, { { 4, 9 }, { 9, 9 }, { 9, 4 } })
        stroke(cx, cy, size, color, { { 15, 4 }, { 15, 9 }, { 20, 9 } })
        stroke(cx, cy, size, color, { { 20, 15 }, { 15, 15 }, { 15, 20 } })
        stroke(cx, cy, size, color, { { 9, 20 }, { 9, 15 }, { 4, 15 } })
    end
end

-- ---------------------------------------------------------------- subtitle helpers
local LANG = { en = "English", ja = "Japanese", jp = "Japanese", es = "Spanish", fr = "French", de = "German", pt = "Portuguese",
    it = "Italian", ru = "Russian", ar = "Arabic", zh = "Chinese", ko = "Korean", id = "Indonesian", tr = "Turkish", bg = "Bulgarian" }
-- two-letter codes of the three-letter ones films use
local LANG3 = { eng = "en", spa = "es", por = "pt", fre = "fr", fra = "fr", ger = "de", deu = "de", ita = "it", rus = "ru",
    jpn = "ja", kor = "ko", chi = "zh", zho = "zh", ara = "ar", tur = "tr", hin = "hi", pol = "pl", dut = "nl", nld = "nl",
    bul = "bg", swe = "sv", dan = "da", nor = "no", fin = "fi", ces = "cs", cze = "cs", hun = "hu", ron = "ro", rum = "ro",
    gre = "el", ell = "el", heb = "he", tha = "th", vie = "vi", ind = "id", ukr = "uk" }
local function lang2(l)
    l = (l or ""):lower():match("^[a-z]+") or ""
    return LANG3[l] or l:sub(1, 2)
end
-- the subtitle tracks to offer: the wanted languages only (ani-cli passes ANI_CLI_SUB_LANGS as --slang), and tracks
-- that say no language
local function wanted_sub(t)
    local want = mp.get_property_native("slang") or {}
    if #want == 0 or not t.lang then return true end
    for _, l in ipairs(want) do if lang2(l) == lang2(t.lang) then return true end end
    return t.selected
end
local function sub_tracks()
    local out = {}
    for _, t in ipairs(mp.get_property_native("track-list") or {}) do
        if t.type == "sub" and wanted_sub(t) then
            local name = t.title
            if t.lang then
                local base = LANG[lang2(t.lang)] or t.lang
                if name and name:sub(1, #base) == base then -- ani-cli's own: "English · Version 2"
                elseif name and name ~= base and name:lower() ~= t.lang:lower() then name = base .. " · " .. name
                else name = base end
            end
            -- the menu's chip (language code) and tag (what kind of track it is)
            local tl = (t.title or ""):lower()
            local tag = t.forced and "forced" or ((tl:find("sdh") or tl:find("hearing") or tl:find("%f[%a]cc%f[%A]")) and "SDH")
                or (not t.external and "built in") or ""
            -- the tag says it already
            if name and tag == "SDH" then name = name:gsub("%s*%(?SDH%)?$", ""):gsub("%s*·%s*$", "") end
            out[#out + 1] = { id = t.id, name = name or ("Track " .. t.id), selected = t.selected,
                code = t.lang and lang2(t.lang):upper() or "—", tag = tag }
        end
    end
    return out
end

-- ---------------------------------------------------------------- auto sync to audio
-- once per subtitle track the timing is matched to the speech in the audio (start_sync); the shift becomes sub-delay
local windows = package.config:sub(1, 1) == "\\"
local function temp_dir()
    local dir = windows and (os.getenv("TEMP") or os.getenv("TMP")) or os.getenv("TMPDIR")
    return ((dir or (windows and "." or "/tmp")):gsub("\\", "/"):gsub("/$", ""))
end

local function find_bin(names)
    local dirs = {}
    for d in (os.getenv("PATH") or ""):gmatch(windows and "[^;]+" or "[^:]+") do dirs[#dirs + 1] = d end
    for _, d in ipairs({ "/opt/homebrew/bin", "/usr/local/bin", (os.getenv("HOME") or "") .. "/.cargo/bin" }) do dirs[#dirs + 1] = d end
    for _, n in ipairs(names) do
        if windows then n = n .. ".exe" end
        for _, d in ipairs(dirs) do
            local f = io.open(d .. "/" .. n, "r")
            if f then f:close(); return d .. "/" .. n end
        end
    end
end
local function read_file(p)
    local f = p and io.open(p, "r")
    if not f then return nil end
    local s = f:read("*a")
    f:close()
    return s
end
local function secs(t)
    local hh, mm, ss = t:match("^(%d+):(%d+):([%d%.,]+)$")
    if not hh then hh, mm, ss = "0", t:match("^(%d+):([%d%.,]+)$") end
    if not mm then return nil end
    return tonumber(hh) * 3600 + tonumber(mm) * 60 + (tonumber((ss:gsub(",", "."))) or 0)
end
-- every line of an SRT / WebVTT / ASS file: { start, end, text }, in order
local function cues(text)
    local out = {}
    text = (text or ""):gsub("\r", "")
    for a, b, body in (text .. "\n\n"):gmatch("([%d:]+[,%.]%d+)%s*%-%->%s*([%d:]+[,%.]%d+)[^\n]*\n(.-)\n\n") do
        local s, e = secs(a), secs(b)
        if s and e then out[#out + 1] = { s, e, body } end
    end
    if #out == 0 then
        for a, b, body in text:gmatch("\nDialogue:%s*[^,]*,([%d:%.]+),([%d:%.]+),[^,]*,[^,]*,[^,]*,[^,]*,[^,]*,[^,]*,([^\n]*)") do
            local s, e = secs(a), secs(b)
            if s and e then out[#out + 1] = { s, e, (body:gsub("\\[Nn]", "\n")) } end
        end
    end
    table.sort(out, function(p, q) return p[1] < q[1] end)
    return out
end
-- the lines that stand for someone speaking: no music, sound labels ([door slams]), credits or empty lines, and each
-- time once (caption files often have one cue per row of text)
local function spoken(list)
    local out = {}
    for _, c in ipairs(list) do
        local len = c[2] - c[1]
        local t = (c[3] or ""):gsub("{[^}]*}", ""):gsub("<[^>]*>", ""):gsub("&%a+;", " ")
        local words = t:gsub("%b[]", ""):gsub("%b()", ""):gsub("[%s%p]", "")
        local prev = out[#out]
        if len >= 0.3 and len <= 12 and words ~= "" and not t:find("♪") and not t:lower():find("www%.") and not t:lower():find("http")
            and not (prev and math.abs(prev[1] - c[1]) < 0.01 and math.abs(prev[2] - c[2]) < 0.01) then
            out[#out + 1] = { c[1], c[2] }
        end
    end
    return out
end
local function sel_track(kind)
    for _, t in ipairs(mp.get_property_native("track-list") or {}) do
        if t.type == kind and t.selected then return t end
    end
end
local function forget_auto_delay()
    -- the delay auto sync set goes when it no longer applies (another track, sync off); one you changed by hand stays
    if sync.delay and math.abs((mp.get_property_number("sub-delay") or 0) - sync.delay) < 0.05 then mp.set_property_number("sub-delay", 0) end
    sync.delay = nil
end
-- the parts of a local HLS master (ani writes a trimmed copy of the stream's): audio and subtitle renditions with
-- their language, name and url, and the video variant's url
local function hls_parts(path)
    local parts, text = { audio = {}, subs = {} }, read_file(path)
    if not text then return nil end
    local next_is_video = false
    for line in text:gmatch("[^\r\n]+") do
        if line:find("^#EXT%-X%-MEDIA:") then
            local kind, uri = line:match('TYPE=([%u%-]+)'), line:match('URI="([^"]+)"')
            local r = { lang = line:match('LANGUAGE="([^"]*)"') or "", name = line:match('NAME="([^"]*)"') or "", uri = uri }
            if uri and kind == "AUDIO" then parts.audio[#parts.audio + 1] = r
            elseif uri and kind == "SUBTITLES" then parts.subs[#parts.subs + 1] = r end
        elseif line:find("^#EXT%-X%-STREAM%-INF") then next_is_video = true
        elseif next_is_video and not line:find("^#") then parts.video, next_is_video = parts.video or line, false end
    end
    return parts
end
-- the rendition that is this mpv track: same name (mpv's title), else same language, else the first
local function rendition(list, t)
    for _, r in ipairs(list) do if t and t.title and r.name == t.title then return r.uri end end
    for _, r in ipairs(list) do if t and t.lang and r.lang:sub(1, 2):lower() == t.lang:sub(1, 2):lower() then return r.uri end end
    return list[1] and list[1].uri
end
-- auto sync, the way cinejoy does it: where people speak in the audio against where the subtitles say they do.
-- ffmpeg fetches 3 minutes of the speech band (300-3000 Hz) at 4 kHz; its loudness every 0.1 s, less the 20 s
-- around it (music beds, loud scenes), is the speech signal. Each shift of the subtitles from -90 s to +90 s scores
-- the mean signal under their lines; the best one wins once it scores 1.8 times the next best (2 s or more away).
-- Until it does the next 3 minutes are added to the score, up to four times; then 1.5 times will do, or it stays
local SYNC_SPAN, SYNC_RANGE, SYNC_ROUNDS = 180, 900, 4 -- seconds a round, frames each way (0.1 s), rounds
-- a single file (a remux) has the video in the way: each second of its audio costs the whole stream's bytes
-- loudness minus its running mean (±10 s): speech stands out from music and noise at any level
local function detrend(env)
    local n, pre, sig = #env, { [0] = 0 }, {}
    for i = 1, n do pre[i] = pre[i - 1] + env[i] end
    for i = 1, n do
        local a, b = math.max(0, i - 101), math.min(n, i + 100)
        sig[i] = env[i] - (pre[b] - pre[a]) / (b - a)
    end
    return sig
end
local function speech_signal(path)
    local s = read_file(path)
    if not s then return nil end
    local n, byte, env = math.floor(#s / 800), string.byte, {}
    for i = 0, n - 1 do
        local sum, base = 0, i * 800
        for j = 0, 99 do -- every 4th of the frame's 400 samples is enough for a loudness
            local lo, hi = byte(s, base + j * 8 + 1, base + j * 8 + 2)
            local v = lo + hi * 256
            if v >= 32768 then v = v - 65536 end
            sum = sum + v * v
        end
        env[i + 1] = math.log(1 + sum / 100)
    end
    return detrend(env)
end
-- adds one stretch of audio (starting at from seconds) to the scores of every shift
local function score_round(acc, sig, from, lines)
    local f0, n = math.floor(from * 10 + 0.5), #sig
    for _, c in ipairs(lines) do
        local k0, k1 = math.floor(c[1] * 10 + 0.5), math.floor(c[2] * 10 + 0.5) - 1
        if k1 + SYNC_RANGE >= f0 and k0 - SYNC_RANGE < f0 + n then
            for o = -SYNC_RANGE, SYNC_RANGE do
                local lo, hi = math.max(k0, f0 - o), math.min(k1, f0 + n - 1 - o)
                if lo <= hi then
                    local sum = 0
                    for k = lo, hi do sum = sum + sig[k + o - f0 + 1] end
                    acc.sum[o] = (acc.sum[o] or 0) + sum
                    acc.cnt[o] = (acc.cnt[o] or 0) + hi - lo + 1
                end
            end
        end
    end
end
-- the best shift (frames), its score and how far it stands out from the best one 2 s or more away
local function best_shift(acc)
    local score = {}
    for o = -SYNC_RANGE, SYNC_RANGE do
        if (acc.cnt[o] or 0) >= 100 then score[o] = acc.sum[o] / acc.cnt[o] end -- 10 s of lines at least
    end
    local best
    for o, v in pairs(score) do if not best or v > score[best] then best = o end end
    if not best then return nil end
    local second = -math.huge
    for o, v in pairs(score) do if math.abs(o - best) > 20 and v > second then second = v end end
    return best, score[best], score[best] / math.max(second, 0.01)
end

-- the stream's own request headers, for a web url fetched outside mpv
local function web_headers()
    local ua, ref = mp.get_property("user-agent") or "", mp.get_property("referrer") or ""
    return ua, ref, mp.get_property_native("http-header-fields") or {}
end
local function url_join(base, u)
    if u:find("^%a+://") then return u end
    if u:sub(1, 1) == "/" then return (base:match("^(%a+://[^/]+)") or "") .. u end
    return (base:gsub("[?#].*$", ""):gsub("[^/]*$", "")) .. u
end
-- ffmpeg's -ss in an HLS stream starts at the beginning of the segment the time falls in and does not trim, yet
-- counts the first sample as the time asked for: up to a segment (10 s) off. So the stretch starts on a segment:
-- cb(at, real) with at the time to ask ffmpeg for and real where the audio it returns starts
local function hls_align(url, x, cb, depth)
    if not url:find("^https?://") or not url:find("%.m3u8") or not find_bin({ "curl" }) then return cb(x, x) end
    local ua, ref, hdr = web_headers()
    local args = { find_bin({ "curl" }), "-sL", "--max-time", "10" }
    if ua ~= "" then args[#args + 1] = "-A"; args[#args + 1] = ua end
    if ref ~= "" then args[#args + 1] = "-e"; args[#args + 1] = ref end
    for _, h in ipairs(hdr) do args[#args + 1] = "-H"; args[#args + 1] = h end
    args[#args + 1] = url
    mp.command_native_async({ name = "subprocess", args = args, playback_only = false, capture_stdout = true }, function(ok, r)
        local text = ok and r and r.status == 0 and r.stdout or ""
        if text:find("#EXT%-X%-STREAM%-INF") and (depth or 0) < 1 then
            -- a master: the audio rendition, else the first variant
            local u = text:match('#EXT%-X%-MEDIA:[^\n]*TYPE=AUDIO[^\n]*URI="([^"]+)"') or text:match("#EXT%-X%-STREAM%-INF[^\n]*\n%s*([^#%s][^\n]*)")
            if u then return hls_align(url_join(url, u), x, cb, (depth or 0) + 1) end
        end
        local t = 0
        for d in text:gmatch("#EXTINF:%s*([%d%.]+)") do
            local len = tonumber(d) or 0
            if t + len > x then return cb(t + math.min(0.3, len / 2), t) end
            t = t + len
        end
        cb(x, x)
    end)
end
-- a single web file (a remux, 30 Mbps and more): fetching its audio again would cost the whole stream's bytes and
-- fight playback for them. So mpv's own playback is listened to: a side branch of the audio filters prints the speech
-- loudness every 0.1 s with the file's timestamps; each minute heard is a round
local LISTEN_ROUND, LISTEN_MAX = 60, 8
local function stop_listen()
    if sync.listen then
        sync.listen.timer:kill()
        mp.commandv("af", "remove", "@anisync")
        os.remove(sync.listen.file)
        sync.listen = nil
    end
end
local function listen_sync(key, lines, decide)
    local dir = temp_dir()
    if dir:find("[,;%[%]']") then
        sync.state = "missing"
        return mp.msg.warn("Unsupported temporary path for subtitle sync")
    end
    local file = string.format("%s/ani-listen-%d-%d.txt", dir, mp.get_property_number("pid") or 0, os.time())
    local graph = "asplit=2[o][m];[m]aformat=channel_layouts=mono,highpass=f=300,lowpass=f=3000,aresample=4000,"
        .. "asetnsamples=n=400:p=0,astats=metadata=1:reset=1:measure_overall=RMS_level:measure_perchannel=none,"
        .. "ametadata=mode=print:key=lavfi.astats.Overall.RMS_level:direct=1:file=" .. "'" .. file:gsub(":", "\\:") .. "',anullsink"
    if not mp.commandv("af", "add", "@anisync:lavfi=[" .. graph .. "]") then
        return mp.msg.warn("auto sync failed: mpv would not take the listening filter")
    end
    local heard, used, acc, round, off, tail, pts = {}, {}, { sum = {}, cnt = {} }, 0, 0, "", nil
    local st = mp.get_property_number("demuxer-start-time") or 0
    local L = { file = file }
    sync.listen = L
    L.timer = mp.add_periodic_timer(5, function()
        if sync.key ~= key or not sync.on then return stop_listen() end
        local f = io.open(file, "rb")
        if not f then return end
        f:seek("set", off)
        local chunk = f:read("*a") or ""
        f:close()
        off = off + #chunk
        chunk = tail .. chunk
        local cut = chunk:match("^.*()\n") or 0
        tail, chunk = chunk:sub(cut + 1), chunk:sub(1, cut)
        for line in chunk:gmatch("[^\n]+") do
            local p = line:match("pts_time:%s*([%-%d%.]+)")
            if p then pts = tonumber(p)
            elseif pts then
                local db = line:match("RMS_level=(.+)$")
                if db then
                    -- the same loudness scale as speech_signal's (natural log of the power); silence is -inf
                    heard[math.floor((pts - st) * 10 + 0.5)] = math.max(tonumber(db) or -120, -120) * 0.2303
                    pts = nil
                end
            end
        end
        -- the stretches heard without a gap (a seek starts a new one), a minute each, not scored yet
        local ks = {}
        for k in pairs(heard) do if not used[k] then ks[#ks + 1] = k end end
        table.sort(ks)
        mp.msg.debug(string.format("auto sync: heard %d frames to score (%s .. %s), file at %d bytes", #ks, tostring(ks[1]), tostring(ks[#ks]), off))
        local i = 1
        while i <= #ks do
            local j = i
            while j < #ks and ks[j + 1] == ks[j] + 1 do j = j + 1 end
            local n = LISTEN_ROUND * 10
            while j - i + 1 >= n do
                local env = {}
                for k = ks[i], ks[i] + n - 1 do env[#env + 1] = heard[k]; used[k] = true end
                score_round(acc, detrend(env), ks[i] / 10, lines)
                round = round + 1
                if decide(acc, round, round >= LISTEN_MAX, ks[i] / 10) then return stop_listen() end
                i = i + n
            end
            i = j + 1
        end
    end)
    mp.msg.verbose("auto sync: listening to playback (a single web file)")
end
local function start_sync()
    local t = sel_track("sub")
    local pos = mp.get_property_number("time-pos")
    if not t or not pos then return end
    local key = (mp.get_property("path") or "") .. "#" .. t.id
    if sync.key == key then return end
    sync.key = key
    stop_listen()
    forget_auto_delay()
    local ff = find_bin({ "ffmpeg" })
    if not ff then sync.state = "missing"; return end
    if (t.codec or ""):find("pgs") or (t.codec or ""):find("dvd") or (t.codec or ""):find("dvb") then sync.state = "image"; return end
    local ext = t.external and t["external-filename"]
    if not ext and not t["ff-index"] then sync.state = "failed"; mp.msg.warn("auto sync: the track has no index"); return end
    local function fail(why)
        mp.msg.warn("auto sync failed: " .. tostring(why))
        if sync.key == key then sync.state = "failed" end
    end
    local src = mp.get_property("stream-open-filename") or mp.get_property("path") or ""
    local a = sel_track("audio")
    local hls = src:find("%.m3u8") ~= nil
    if not ext and not hls then -- a track inside the video file itself is timed to it
        sync.state = "builtin"
        return
    end
    local SPAN = SYNC_SPAN
    -- a local playlist (ani's trimmed master): ffmpeg reads the renditions' own web urls, so the stream's headers
    -- apply and only the audio is downloaded, not the video
    local parts = not src:find("^%a+://") and src:find("%.m3u8$") and hls_parts(src)
    local au, amap, su, smap = src, "0:a:0?", nil, nil
    if parts then
        au, amap = rendition(parts.audio, a) or parts.video, "0:a:0"
        if not au then return fail("no audio in " .. src) end
        if not ext then su, smap = rendition(parts.subs, t), "1:s:0" end
        if not ext and not su then return fail("no subtitle playlist for track " .. t.id) end
    else
        if a and a.external and a["external-filename"] then au, amap = a["external-filename"], "0:a:0" -- its own track
        elseif a and a["ff-index"] then amap = "0:" .. a["ff-index"] end
        if not ext then su, smap = src, "1:" .. t["ff-index"] end
    end
    -- the stretches: from here on, then back before here when the film ends first
    local dur, starts = mp.get_property_number("duration") or 0, {}
    for i = 0, 2 * SYNC_ROUNDS do
        local from = i <= SYNC_ROUNDS and pos + i * SPAN or pos - (i - SYNC_ROUNDS) * SPAN
        if from >= 0 and (dur <= 0 or from < dur - 30) and #starts < SYNC_ROUNDS then starts[#starts + 1] = from end
    end
    if #starts == 0 then starts[1] = 0 end
    local lines, seen_line = ext and spoken(cues(read_file(ext))) or {}, {}
    local acc, round, t0, listen_only = { sum = {}, cnt = {} }, 0, mp.get_time(), false
    -- after each round: true when settled (moved, or no clear match after the last round)
    local function decide(acc, round, last, from)
        local best, sc, ratio = best_shift(acc)
        mp.msg.verbose(string.format("auto sync: round %d from %.0f s: %s (score %.3f, %.2fx) in %.1f s", round, from,
            best and string.format("%+.1f s", best / 10) or "-", sc or 0, ratio or 0, mp.get_time() - t0))
        local sure = best and sc > 0.1 and ratio >= 1.8
        if not sure and not last then return false end
        if not best or sc <= 0.05 or ratio < 1.5 then
            sync.state = "unsure"
            mp.msg.info("auto sync: no clear match, the timing stays")
            return true
        end
        local d = best / 10
        mp.msg.info(string.format("auto sync: %+.1f s (%.2fx, %d rounds)", d, ratio, round))
        sync.state, sync.delay = "done", d
        mp.set_property_number("sub-delay", d)
        return true
    end
    -- a single web file: listen to playback instead of downloading it again
    if src:find("^%a+://") and not hls and not (a and a.external) then
        sync.state = "running"
        return listen_sync(key, lines, decide)
    end
    local base = string.format("%s/ani-sync-%d-%d", temp_dir(), mp.get_property_number("pid") or 0, os.time())
    local raw, emb = base .. ".raw", base .. ".srt"
    sync.tmp = { raw, emb }
    sync.state = "running"
    local function run_round(from_at, from, sub_at, sfrom)
        local args = { ff, "-nostdin", "-v", "error", "-y" }
        local function add(...) for _, v in ipairs({ ... }) do args[#args + 1] = tostring(v) end end
        local function input(url, at, audio)
            if url:find("^https?://") then
                local ua, ref, hdr = web_headers()
                if ua ~= "" then add("-user_agent", ua) end
                if ref ~= "" then add("-referer", ref) end
                if #hdr > 0 then add("-headers", table.concat(hdr, "\r\n") .. "\r\n") end
                add("-rw_timeout", 15000000) -- a stalled host fails the round instead of hanging it
                -- some hosts name their segments .png; one segment at a time over one connection: playback shares
                -- the host, and busy ones answer a burst with 429 for everyone
                if url:find("%.m3u8") then add("-extension_picky", "0", "-http_multiple", "0", "-http_persistent", "1", "-seg_max_retry", "2") end
                -- and at most 12x real time after the first 20 s (a 3 minute round in ~15 s): hosts that limit requests
                -- per address (the anime ones) refuse playback's own segments when a round bursts, and ffmpeg in mpv
                -- then skips them
                if audio and url:find("%.m3u8") then add("-readrate", "12", "-readrate_initial_burst", "20") end
            end
            add("-ss", string.format("%.2f", at), "-i", url)
        end
        input(au, from_at, true)
        if su then input(su, sub_at) end
        add("-t", SPAN, "-map", amap, "-af", "highpass=f=300,lowpass=f=3000", "-ac", 1, "-ar", 4000, "-f", "s16le", raw)
        -- up to the end of the shift range past this stretch (one long file, like vidly's, starts at 0)
        if su then add("-t", from + SPAN + SYNC_RANGE / 10 - sfrom, "-map", smap, "-c:s", "srt", emb) end
        mp.msg.debug("auto sync: " .. table.concat(args, " "))
        mp.msg.verbose(string.format("auto sync: fetching from %.1f s (asked %.1f) at %.1f s", from, from_at, mp.get_time() - t0))
        mp.command_native_async({ name = "subprocess", args = args, playback_only = false, capture_stderr = true }, function(ok, r)
            local sig = speech_signal(raw)
            os.remove(raw)
            if su then
                -- lines already up when the stretch starts come out cut at 0:00: they say nothing about the timing
                for _, c in ipairs(spoken(cues(read_file(emb)))) do
                    local k = string.format("%.2f", c[1] + sfrom)
                    -- rounds overlap: a line counts once
                    if c[1] > 0.05 and not seen_line[k] then
                        seen_line[k] = true
                        lines[#lines + 1] = { c[1] + sfrom, c[2] + sfrom }
                    end
                end
                os.remove(emb)
            end
            if sync.key ~= key or not sync.on then return end
            local err = (r and r.stderr) or ""
            -- the host is rationing requests: playback needs them more, so the rest is heard from playback instead
            if (err:find("429") or err:find("Too Many")) and not listen_only then
                listen_only = true
                mp.msg.info("auto sync: the host is busy (429), listening to playback instead")
                return listen_sync(key, lines, decide)
            end
            if not ok or (r and r.status ~= 0) or not sig or #sig < 300 then
                return fail("ffmpeg: " .. (err ~= "" and err or "did not run"):sub(1, 400))
            end
            score_round(acc, sig, from, lines)
            if not decide(acc, round, round >= #starts, from) then sync.next_round() end
        end)
    end
    function sync.next_round()
        -- not while playback is still filling its buffer: the host would serve both at once
        local ahead = mp.get_property_number("demuxer-cache-duration") or 0
        if ahead < 20 and not mp.get_property_bool("demuxer-cache-idle") and (sync.waited or 0) < 30 then
            sync.waited = (sync.waited or 0) + 1
            return mp.add_timeout(1, function() if sync.key == key then sync.next_round() end end)
        end
        sync.waited = 0
        round = round + 1
        hls_align(au, starts[round], function(at, from)
            if sync.key ~= key then return end
            -- the lines of a built-in track: this stretch and the shift range around it
            if not su then return run_round(at, from) end
            hls_align(su, math.max(0, from - SYNC_RANGE / 10), function(sat, sfrom)
                if sync.key == key then run_round(at, from, sat, sfrom) end
            end)
        end)
    end
    mp.msg.verbose(string.format("auto sync: track %s, %d lines", t.id, #lines))
    sync.next_round()
end
local function set_autosync(on)
    sync.on = on
    if not on then forget_auto_delay() end
    sync.key, sync.state = nil, nil
    stop_listen()
    if on and not find_bin({ "ffmpeg" }) then sync.state = "missing" end
    save_subs()
end
local function sync_note()
    local s = sync.on and sync.state
    if s == "running" then return "Listening for the speech…"
    elseif s == "missing" then return "Needs ffmpeg: brew install ffmpeg"
    elseif s == "image" then return "Picture subtitles can't be synced"
    elseif s == "failed" then return "Couldn't hear this stream"
    elseif s == "unsure" then return "No clear match: the timing stays"
    elseif s == "builtin" then return "Built into the video: already in time"
    elseif s == "done" then
        return math.abs(sync.delay) < 0.05 and "Already in step with the speech" or string.format("Moved %+.1f s to match the speech", sync.delay)
    end
    return "Lines the subtitles up with the speech"
end
local function delay_text()
    local d = mp.get_property_number("sub-delay") or 0
    local v = string.format("%+.1f s", d)
    if sync.on and sync.state == "running" then return "Syncing…" end
    if sync.on and sync.state == "done" then return "Auto · " .. (math.abs(d) < 0.05 and "0.0 s" or v) end
    return math.abs(d) < 0.05 and "In sync" or v
end

-- ---------------------------------------------------------------- quality
-- what is really playing: the picture's size by its width (a 2.39:1 film at 1920x800 is 1080p) and the video's
-- bitrate, averaged over the last seconds. A copy under 600 kbps is poor (ani-cli prefers better ones when it can)
local vbr_avg
mp.observe_property("path", "string", function() vbr_avg = nil end)
local function quality()
    local vp = mp.get_property_native("video-params")
    if not vp or not vp.w then return nil end
    local res = vp.w >= 3200 and "2160p" or vp.w >= 1800 and "1080p" or vp.w >= 1200 and "720p" or vp.w >= 900 and "540p" or (vp.h .. "p")
    local br = mp.get_property_number("video-bitrate")
    if br and br > 0 then vbr_avg = vbr_avg and (vbr_avg * 0.95 + br * 0.05) or br end
    if not vbr_avg then return res, nil, false end
    local rate = vbr_avg >= 1e6 and string.format("%.1f Mbps", vbr_avg / 1e6) or string.format("%d kbps", math.floor(vbr_avg / 1000))
    return res, rate, vbr_avg < 600000
end

-- ---------------------------------------------------------------- menus
-- the menus are drawn like cinejoy's: a Mantle panel (12 px corners, a faint rim), a header over a divider, then
-- 40 px rows that light up under the mouse; the chosen row ends in a green check. Sizes are design px times u
local search = { text = "", focus = false }
local track_scroll = 0
local scroll_to_sel = true -- the next time the track list draws, it shows the chosen track
local KEYS = {
    { "Next episode", "n" }, { "Previous episode", "b" }, { "Skip opening / recap", "o" }, { "Skip ending", "e" },
    { "Forward / back 85 s", "shift ← →" }, { "Seek 5 s", "← →" }, { "Subtitles", "c" }, { "Next source", "S" },
    { "Pause", "space" }, { "Mute", "m" }, { "Fullscreen", "f" }, { "This list", "h" },
}
local function ulen(s) return select(2, s:gsub("[^\128-\191]", "")) end
local function fit(str, maxw, size)
    local n = math.max(4, math.floor(maxw / (size * 0.5))) -- Nunito averages about half an em a character
    if ulen(str) > n then return str:sub(1, n - 1) .. "…" end
    return str
end
local function panel(x, y, pw, ph)
    add_hit("pop", "rect", x, y, pw, ph)
    shape(rrect(x + 2 * u, y + 12 * u, pw - 4 * u, ph, 12 * u), { "000000", 140 }, nil, 0, 18 * u)
    shape(rrect(x, y, pw, ph, 12 * u), { C.mantle, 24 }, { C.text, 234 }, 1 * u)
end
local function hline(x, y, lw) shape(rrect(x, y, lw, math.max(1, 1 * u), 0), { C.text, 232 }) end
-- the header: a back arrow on sub-pages, the title, an action on the right ("Style ›" or a close cross), a divider
local function header(x, y, pw, title, back, link, link_id)
    local tx = x + 16 * u
    if back then
        local id = "page:" .. back
        local hot = hover == id
        add_hit(id, "rect", x + 6 * u, y + 6 * u, 32 * u, 34 * u)
        if hot then shape(rrect(x + 8 * u, y + 9 * u, 28 * u, 28 * u, 6 * u), { C.text, 238 }) end
        stroke(x + 22 * u, y + 23 * u, 18 * u, hot and C.text or C.sub, { { 14.5, 5.5 }, { 8, 12 }, { 14.5, 18.5 } }, 2.1)
        tx = x + 42 * u
    end
    label(title, tx, y + 23 * u, 15 * u, C.text, 0, 4, true)
    local rx = x + pw - 16 * u
    if link then
        local hot = hover == link_id
        local lw = (ulen(link) * 13 * 0.6 + 26) * u
        add_hit(link_id, "rect", rx - lw - 6 * u, y + 8 * u, lw + 12 * u, 30 * u)
        if hot then shape(rrect(rx - lw - 6 * u, y + 9 * u, lw + 12 * u, 28 * u, 6 * u), { C.text, 238 }) end
        label(link, rx - 14 * u, y + 23 * u, 13 * u, hot and C.text or C.sub, 0, 6, false)
        stroke(rx - 5 * u, y + 23 * u, 14 * u, hot and C.text or C.sub, { { 9, 5 }, { 16, 12 }, { 9, 19 } }, 2.2)
    else
        local hot = hover == "close"
        add_hit("close", "rect", rx - 26 * u, y + 8 * u, 32 * u, 30 * u)
        if hot then shape(rrect(rx - 24 * u, y + 9 * u, 28 * u, 28 * u, 6 * u), { C.text, 238 }) end
        local c = hot and C.text or C.overlay
        stroke(rx - 10 * u, y + 23 * u, 16 * u, c, { { 6, 6 }, { 18, 18 } }, 2.1)
        stroke(rx - 10 * u, y + 23 * u, 16 * u, c, { { 18, 6 }, { 6, 18 } }, 2.1)
    end
    hline(x, y + 46 * u, pw)
end
local function row_hit(id, x, y, rw, rh)
    if hover == id then shape(rrect(x, y, rw, rh, 8 * u), { C.text, 240 }) end
    add_hit(id, "rect", x, y, rw, rh)
end
local function check(cx, cy)
    shape(circle(cx, cy, 9 * u), { C.green, 0 })
    stroke(cx, cy, 18 * u, C.crust, { { 7, 12.5 }, { 10.5, 16 }, { 17, 8.5 } }, 2.4)
end
local function toggle_sw(rx, cy, on)
    local sw, sh = 36 * u, 20 * u
    local sx = rx - sw
    shape(rrect(sx, cy - sh / 2, sw, sh, sh / 2), { on and C.mauve or "45475a", 0 })
    shape(circle(on and sx + sw - sh / 2 or sx + sh / 2, cy, sh / 2 - 3 * u), { on and C.crust or C.text, 0 })
end
-- a Surface0 chip (key caps, language codes, quality); x is its left edge (anchor 4) or right edge (6); returns its width
local function chip(str, x, cy, anchor, fg, size, minw)
    size = size or 11.5
    local cw = math.max(minw or 0, (ulen(str) * size * 0.62 + 14) * u)
    local x0 = anchor == 6 and x - cw or x
    shape(rrect(x0, cy - 10 * u, cw, 20 * u, 6 * u), { C.surface, 0 })
    label(str, x0 + cw / 2, cy, size * u, fg or C.text, 0, 5, true)
    return cw
end
local function anchor_right(pw, ph) return g.pop.right - pw, g.pop.bottom - ph end
local function anchor_on(cx, pw, ph) return math.max(g.x0, math.min(w - g.x0 - pw, (cx or w / 2) - pw / 2)), g.pop.bottom - ph end

-- Subtitles, everything in one panel: on the left the tracks (Off and the languages, a search when there are many), on
-- the right Timing (auto sync and the delay) and Look (size, position, colour, background). Narrow windows stack them
local function draw_subs()
    local all = sub_tracks()
    local tracks = all
    if search.text ~= "" then
        tracks = {}
        local q = search.text:lower()
        for _, t in ipairs(all) do
            if t.name:lower():find(q, 1, true) or t.code:lower():find(q, 1, true) then tracks[#tracks + 1] = t end
        end
    end
    local cw, R, SR, LH = 344 * u, 36 * u, 38 * u, 28 * u -- column, track rows, setting rows, section labels
    local with_search = #all > 6
    local wide = w - 2 * g.x0 >= 2 * cw + 20 * u
    local settings_h = LH + 50 * u + SR + LH + 4 * SR + 10 * u
    local more = search.text == "" and (mp.get_property_native("user-data/ani/subs_more") or 0) or 0
    local list_fixed = LH + R + (with_search and 40 * u or 0) + (more > 0 and R or 0) + 8 * u
    local room = g.pop.bottom - 14 * u - 50 * u - (wide and 0 or settings_h) - list_fixed
    local rows = math.max(0, math.min(#tracks, math.floor(room / R), wide and math.max(5, math.floor((settings_h - list_fixed) / R)) or 4))
    if scroll_to_sel then -- opened: the list starts at the chosen track
        scroll_to_sel = false
        for i, t in ipairs(tracks) do if t.selected and i > rows then track_scroll = i - rows end end
    end
    track_scroll = math.max(0, math.min(track_scroll, #tracks - rows))
    local list_h = list_fixed + math.max(rows, #tracks == 0 and 1 or 0) * R
    local pw = wide and 2 * cw or cw
    local ph = 50 * u + (wide and math.max(list_h, settings_h) or list_h + settings_h)
    local x, y = anchor_right(pw, ph)
    panel(x, y, pw, ph)
    header(x, y, pw, "Subtitles")
    local cy = y + 50 * u
    local rx0, rw, right = x + 6 * u, cw - 12 * u, x + cw - 16 * u
    local function section(title, line)
        if line then hline(x + 16 * u, cy + 2 * u, cw - 32 * u) end
        label(title, x + 16 * u, cy + LH / 2 + 3 * u, 11 * u, C.overlay, 0, 4, true)
        cy = cy + LH
    end
    local function name(str, h) label(str, x + 16 * u, cy + (h or SR) / 2, 14 * u, C.text, 0, 4, false) end
    local function stepper(title, value, minus, plus, value_id, value_color)
        name(title)
        local bs = 28 * u
        local function btn(id, bx, is_plus)
            local hot = hover == id
            add_hit(id, "rect", bx - 2 * u, cy + SR / 2 - bs / 2 - 2 * u, bs + 4 * u, bs + 4 * u)
            shape(rrect(bx, cy + SR / 2 - bs / 2, bs, bs, 6 * u), { hot and "45475a" or C.surface, 0 })
            local mx0, my0 = bx + bs / 2, cy + SR / 2
            shape(rrect(mx0 - 5 * u, my0 - 0.75 * u, 10 * u, 1.5 * u, 0.75 * u), { C.text, 0 })
            if is_plus then shape(rrect(mx0 - 0.75 * u, my0 - 5 * u, 1.5 * u, 10 * u, 0.75 * u), { C.text, 0 }) end
        end
        btn(plus, right - bs, true)
        btn(minus, right - bs - 72 * u - bs, false)
        local vx = right - bs - 36 * u
        if value_id then -- the value itself is a button (the delay: back to where it belongs)
            local hot = hover == value_id
            add_hit(value_id, "rect", vx - 34 * u, cy + SR / 2 - 13 * u, 68 * u, 26 * u)
            if hot then shape(rrect(vx - 34 * u, cy + SR / 2 - 13 * u, 68 * u, 26 * u, 6 * u), { C.text, 238 }) end
        end
        label(value, vx, cy + SR / 2, 13.5 * u, value_color or C.text, 0, 5, true)
        cy = cy + SR
    end

    -- Track
    section("TRACK")
    local off = mp.get_property("sid") == "no"
    row_hit("track:off", rx0, cy, rw, R)
    label("Off", x + 16 * u, cy + R / 2, 14 * u, off and C.text or C.sub, 0, 4, off)
    if off then check(right - 9 * u, cy + R / 2) end
    cy = cy + R
    if with_search then
        local fx, fy, fw, fh = x + 14 * u, cy + 4 * u, cw - 28 * u, 32 * u
        add_hit("search", "rect", fx, fy, fw, fh)
        shape(rrect(fx, fy, fw, fh, 6 * u), { C.crust, 40 }, { search.focus and C.mauve or C.text, search.focus and 60 or 228 }, 1 * u)
        stroke(fx + 16 * u, fy + fh / 2, 15 * u, C.overlay, concat(arc(10.5, 10.5, 6.5, 0, 360, 16), { { 15.5, 15.5 }, { 20.5, 20.5 } }), 2.0)
        local tx = search.text ~= "" and search.text or (search.focus and "" or string.format("Search %d languages", #all))
        label(tx, fx + 30 * u, fy + fh / 2, 13 * u, search.text ~= "" and C.text or C.overlay, 0, 4, false)
        if search.focus and (mp.get_time() * 2) % 2 < 1.2 then
            local cxp = fx + 31 * u + ulen(search.text) * 13 * 0.6 * u
            shape(rrect(cxp, fy + 8 * u, 1.6 * u, fh - 16 * u, 0), { C.mauve, 0 })
        end
        cy = cy + 40 * u
    end
    if #tracks == 0 then
        label(#all == 0 and "No subtitles for this one" or "No language matches", x + 16 * u, cy + R / 2, 13 * u, C.overlay, 0, 4, false)
        cy = cy + R
    end
    local list_top = cy
    for i = track_scroll + 1, track_scroll + rows do
        local t = tracks[i]
        row_hit("track:" .. t.id, rx0, cy, rw, R)
        chip(t.code, x + 16 * u, cy + R / 2, 4, t.selected and C.text or C.sub, 10.5, 34 * u)
        local tagw = t.tag ~= "" and (ulen(t.tag) * 11 * 0.62 + 10) * u or 0
        label(fit(t.name, cw - 60 * u - 40 * u - tagw, 14 * u), x + 60 * u, cy + R / 2, 14 * u, t.selected and C.text or C.sub, 0, 4, t.selected)
        if t.tag ~= "" then label(t.tag, right - 28 * u, cy + R / 2, 11 * u, C.overlay, 0, 6, false) end
        if t.selected then check(right - 9 * u, cy + R / 2) end
        cy = cy + R
    end
    if #tracks > rows and rows > 0 then -- a thin scroll bar: the wheel moves the list
        local th = rows * R
        local bh = math.max(18 * u, th * rows / #tracks)
        local by = list_top + (th - bh) * track_scroll / (#tracks - rows)
        shape(rrect(x + cw - 5 * u, by + 4 * u, 3 * u, bh - 8 * u, 1.5 * u), { C.text, 200 })
    end
    g.list = { x = x, y = list_top, w = cw, h = rows * R, more = #tracks > rows }
    if more > 0 then -- the other versions ani-cli found, three at a time
        row_hit("subs:more", rx0, cy, rw, R)
        local hot = hover == "subs:more"
        label(string.format("Load more versions (%d)", more), x + 16 * u, cy + R / 2, 13.5 * u, hot and C.text or C.mauve, 0, 4, false)
        cy = cy + R
    end

    -- the settings: a second column, or under the tracks
    if wide then
        shape(rrect(x + cw, y + 47 * u, math.max(1, 1 * u), ph - 47 * u, 0), { C.text, 232 })
        x, cy = x + cw, y + 50 * u
        rx0, right = x + 6 * u, x + cw - 16 * u
    else
        cy = y + 50 * u + list_h
    end
    -- Timing: auto sync, then the delay (− shows them sooner, + later; the value goes back to where it belongs)
    section("TIMING", not wide)
    local sh = 50 * u
    row_hit("autosync", rx0, cy, rw, sh)
    label("Auto sync to speech", x + 16 * u, cy + 17 * u, 14 * u, C.text, 0, 4, false)
    local warn = sync.on and (sync.state == "missing" or sync.state == "failed" or sync.state == "unsure")
    label(fit(sync_note(), cw - 92 * u, 11.5 * u), x + 16 * u, cy + 35 * u, 11.5 * u, warn and C.peach or C.overlay, 0, 4, false)
    toggle_sw(right, cy + sh / 2, sync.on)
    cy = cy + sh
    local d = mp.get_property_number("sub-delay") or 0
    local home = (sync.on and sync.delay) or 0
    local auto = sync.on and sync.state == "done" and math.abs(d - home) < 0.05
    local dv = sync.on and sync.state == "running" and "…" or (math.abs(d) < 0.05 and "0.0 s" or string.format("%+.1f s", d))
    stepper("Delay", dv, "delay-", "delay+", math.abs(d - home) >= 0.05 and "delay0" or nil, auto and C.mauve or C.text)

    -- Look
    section("LOOK", true)
    stepper("Size", string.format("%d%%", math.floor((mp.get_property_number("sub-scale") or 1) * 100 + 0.5)), "size-", "size+")
    stepper("Position", string.format("%d", mp.get_property_number("sub-pos") or 100), "pos-", "pos+")
    name("Colour")
    local cur = (mp.get_property("sub-color") or ""):sub(-6):lower()
    for i, hexc in ipairs(SUB_COLORS) do
        local sx = right - 10 * u - (#SUB_COLORS - i) * 26 * u
        local on = cur == hexc
        add_hit("color:" .. hexc, "circle", sx, cy + SR / 2, 12 * u)
        if on then shape(circle(sx, cy + SR / 2, 12.5 * u), nil, { C.text, 0 }, 1.6 * u) end
        shape(circle(sx, cy + SR / 2, (on and 8.5 or 10) * u), { hexc, 0 })
    end
    cy = cy + SR
    stepper("Background", sub_bg == 0 and "Off" or string.format("%d%%", sub_bg), "bg-", "bg+")
end

-- Source: every stream ani-cli found for this episode; picking one reloads it at the same moment
local function draw_sourcemenu()
    local names = mp.get_property_native("user-data/ani/sources") or {}
    local cur = mp.get_property_native("user-data/ani/source")
    local pw, R = 344 * u, 40 * u
    local shown = math.min(#names, 10)
    local ph = 46 * u + 6 * u + shown * R + 36 * u
    local x, y = anchor_on(g.src_cx, pw, ph)
    panel(x, y, pw, ph)
    header(x, y, pw, "Source")
    local cy = y + 52 * u
    local right = x + pw - 16 * u
    for i = 1, shown do
        local id, sel = "src:" .. i, i == cur
        row_hit(id, x + 6 * u, cy, pw - 12 * u, R)
        -- "kiwi/hd-1 (sub)" → kiwi/hd-1 + a "sub" chip; "vidly 1080p" → vidly + a "1080p" chip
        local nm, tag = names[i]:match("^(.-)%s*%((.-)%)$")
        if not nm then
            tag = names[i]:match("(%d%d%d%d?p)")
            nm = tag and names[i]:gsub("%s*·?%s*" .. tag, "") or names[i]
        end
        label(tostring(i), x + 22 * u, cy + R / 2, 12 * u, C.overlay, 0, 5, true)
        label(fit(nm, pw - 150 * u, 14 * u), x + 40 * u, cy + R / 2, 14 * u, sel and C.text or C.sub, 0, 4, sel)
        if tag and tag ~= "" then chip(tag, right - 30 * u, cy + R / 2, 6, sel and C.text or C.sub, 10.5) end
        if sel then check(right - 9 * u, cy + R / 2) end
        cy = cy + R
    end
    hline(x, cy + 2 * u, pw)
    label(#names > 1 and "Keeps your place · S for the next one" or "The only stream found for this one", x + 16 * u, cy + 20 * u, 11.5 * u, C.overlay, 0, 4, false)
end

-- Settings (the speed button): four tiles, the auto switches, then a link to the shortcuts
local function draw_settings()
    local as_on = mp.get_property_native("user-data/ani/auto_skip")
    local has_ani = as_on ~= nil
    local pw, R = 344 * u, 44 * u
    local th = 54 * u
    local ph = 46 * u + 14 * u + 2 * th + 8 * u + 10 * u + (has_ani and 3 * R + 10 * u or 0) + 40 * u + 8 * u
    local x, y = anchor_right(pw, ph)
    panel(x, y, pw, ph)
    header(x, y, pw, "Settings")
    local cy = y + 60 * u
    local right = x + pw - 16 * u
    local tw = (pw - 32 * u - 8 * u) / 2
    local names = mp.get_property_native("user-data/ani/sources") or {}
    local n = mp.get_property_native("user-data/ani/source")
    local src = (n and names[n]) and (names[n]:match("^(.-)%s*%(") or names[n]) or "—"
    local st = sel_track("sub")
    local subv = st and ((st.lang and (LANG[st.lang:sub(1, 2):lower()] or st.lang)) or st.title or "On") or "Off"
    local tiles = {
        { "SOURCE", src, #names > 0 and "page:src" or nil },
        { "QUALITY", quality() or "—", nil },
        { "SUBTITLES", subv, "page:subs" },
        { "SPEED", string.format("%gx", mp.get_property_number("speed") or 1), "speed:cycle" },
    }
    for i, t in ipairs(tiles) do
        local tx = x + 16 * u + ((i - 1) % 2) * (tw + 8 * u)
        local ty = cy + math.floor((i - 1) / 2) * (th + 8 * u)
        local hot = t[3] and hover == t[3]
        if t[3] then add_hit(t[3], "rect", tx, ty, tw, th) end
        shape(rrect(tx, ty, tw, th, 8 * u), { hot and "45475a" or C.surface, hot and 0 or 70 }, { C.text, 236 }, 1 * u)
        label(t[1], tx + 12 * u, ty + 17 * u, 9.5 * u, C.overlay, 0, 4, true)
        label(fit(t[2], tw - 24 * u, 14 * u), tx + 12 * u, ty + 36 * u, 14 * u, C.text, 0, 4, true)
    end
    cy = cy + 2 * th + 8 * u + 10 * u
    if has_ani then
        local function sw(id, title, key, on)
            row_hit(id, x + 6 * u, cy, pw - 12 * u, R)
            label(title, x + 16 * u, cy + R / 2, 14 * u, C.text, 0, 4, false)
            chip(key, right - 48 * u, cy + R / 2, 6, C.sub, 11)
            toggle_sw(right, cy + R / 2, on)
            cy = cy + R
        end
        sw("auto_skip", "Auto skip openings & endings", "a", as_on)
        sw("auto_next", "Auto next episode", "N", mp.get_property_native("user-data/ani/auto_next"))
        sw("skip_filler", "Skip filler episodes", "F", mp.get_property_native("user-data/ani/skip_filler"))
        hline(x, cy + 5 * u, pw)
        cy = cy + 10 * u
    end
    local function link(id, title, key)
        row_hit(id, x + 6 * u, cy, pw - 12 * u, 40 * u)
        label(title, x + 16 * u, cy + 20 * u, 14 * u, C.text, 0, 4, false)
        if key then chip(key, right - 18 * u, cy + 20 * u, 6, C.sub, 11) end
        stroke(right - 5 * u, cy + 20 * u, 14 * u, C.overlay, { { 9, 5 }, { 16, 12 }, { 9, 19 } }, 2.2)
        cy = cy + 40 * u
    end
    link("page:keys", "Keyboard shortcuts", "?")
end

-- Keyboard shortcuts (a page of Settings; ? on the dock and h open it straight away)
local function draw_keys()
    local pw, R = 344 * u, 30 * u
    local ph = 46 * u + 10 * u + #KEYS * R + 10 * u
    local x, y = anchor_right(pw, ph)
    panel(x, y, pw, ph)
    header(x, y, pw, "Keyboard shortcuts", "set")
    local cy = y + 56 * u
    for _, k in ipairs(KEYS) do
        label(k[1], x + 16 * u, cy + R / 2, 13.5 * u, C.sub, 0, 4, false)
        chip(k[2], x + pw - 16 * u, cy + R / 2, 6, C.text, 11)
        cy = cy + R
    end
end

-- the Auto skip dropdown (the ▾ half of the button): openings & endings, and filler episodes
local function draw_skipmenu()
    local pw, R = 344 * u, 56 * u
    local ph = 46 * u + 6 * u + 2 * R + 6 * u
    local x, y = anchor_on(g.skip_cx, pw, ph)
    panel(x, y, pw, ph)
    header(x, y, pw, "Auto skip")
    local cy = y + 52 * u
    local right = x + pw - 16 * u
    local function item(id, title, note, key, on)
        row_hit(id, x + 6 * u, cy, pw - 12 * u, R)
        label(title, x + 16 * u, cy + R / 2 - 9 * u, 14 * u, C.text, 0, 4, false)
        label(note, x + 16 * u, cy + R / 2 + 10 * u, 11.5 * u, C.overlay, 0, 4, false)
        chip(key, right - 48 * u, cy + R / 2, 6, C.sub, 11)
        toggle_sw(right, cy + R / 2, on)
        cy = cy + R
    end
    item("auto_skip", "Openings & endings", "Recaps too, from AniSkip", "a", mp.get_property_native("user-data/ani/auto_skip"))
    item("skip_filler", "Filler episodes", "Next and auto-next jump over them", "F", mp.get_property_native("user-data/ani/skip_filler"))
end

-- ---------------------------------------------------------------- the popover
local function draw_popover()
    if pop_kind == "keys" then return draw_keys() end
    if pop_kind == "src" then return draw_sourcemenu() end
    if pop_kind == "skip" then return draw_skipmenu() end
    if pop_kind == "set" then return draw_settings() end
    return draw_subs()
end

-- ---------------------------------------------------------------- frame
local function layout()
    local fs = mp.get_property_native("fullscreen")
    ub = math.max(0.8, math.min(2.4, h / 620)) * (fs and 1.05 or 1) -- follows the real window size, so it stays sharp at any resolution
    u = ub * 0.86 -- the dock is drawn a little smaller than the popover
    g = { dh = 54 * u, x0 = 16 * u, margin = 16 * u + 24 * u, gap = 10 * u }
    g.dw = w - 2 * g.x0
    g.dy = h - g.dh - 16 * u
    g.cy = g.dy + g.dh / 2
    g.ph = g.dh -- used to lift subtitles
end

local function trunc(str, maxw, fs_px)
    local n = math.max(4, math.floor(maxw / (fs_px * 0.52)))
    if #str > n then return str:sub(1, n - 1) .. "…" end
    return str
end

-- loading indicator in the middle of the video: a ring of dots chasing each other, plus what is going on
-- an indeterminate loading sweep inside the rect x,y,bw,bh: a mauve segment gliding left to right (eased), clipped
local function sweep(x, y, bw, bh)
    if bar_anim <= 0.002 then return end
    local sa = amul
    amul = sa * bar_anim
    local t = (mp.get_time() * 0.75) % 1
    local e = t * t * (3 - 2 * t)
    local sw = bw * 0.28
    local sx = x - sw + (bw + sw) * e
    shape(rrect(sx, y, sw, bh, bh / 2), { C.mauve, 0 }, nil, 0, 0, { math.floor(x), math.floor(y) - 1, math.ceil(x + bw), math.ceil(y + bh) + 1 })
    amul = sa
end

local function draw_spinner()
    if load_anim <= 0.002 then return end
    local cx, cy = w / 2, h / 2
    local k = ub
    amul, yoff, u = load_anim * load_anim * (3 - 2 * load_anim), 0, ub
    shape(circle(cx, cy + 6 * k, 42 * k), { "000000", 150 }, nil, 0, 16 * k)
    shape(circle(cx, cy, 40 * k), { "0a0a10", 70 })
    -- track ring, then the arc: it turns steadily while its length breathes between 30 and 270 degrees
    local t = mp.get_time()
    local size = 52 * k
    local rr = 8.5 * size / 24
    shape(circle(cx, cy, rr), nil, { C.text, 215 }, 1.1 * size / 24) -- faint track ring (an outline, so no overlap beads)
    local len = 30 + 240 * (0.5 - 0.5 * math.cos(t * 2.4))
    local start = (t * 300 + 120 * math.sin(t * 1.2)) % 360
    stroke(cx, cy, size, C.mauve, arc(12, 12, 8.5, start, start + len, math.max(6, math.floor(len / 6))), 2.4)
    shape(rrect(cx - 78 * k, cy + 56 * k, 156 * k, 28 * k, 14 * k), { "0a0a10", 70 })
    label(load_text, cx, cy + 70 * k, 14 * k, C.text, 0, 5, false)
    amul = 1
end

-- "Skip intro / recap / ending": bottom right, above the dock, while the playhead is in an AniSkip range and auto skip is
-- off. It shows with the controls hidden too, like on the streaming sites
local function skip_button_range()
    if mp.get_property_native("user-data/ani/auto_skip") ~= false then return nil end
    local pos = mp.get_property_number("time-pos")
    return pos and current_range(pos) or nil
end
local function draw_skipbtn(r)
    if not r then return end
    local k = ub * 0.86
    local text = skip_label(r.kind)
    local bw, bh = (#text * 7.4 + 54) * k, 38 * k
    local x, y = w - 16 * k - bw, h - 16 * k - 54 * k - 14 * k - bh
    local hot = hover == "skipbtn"
    local sa, sy = amul, yoff
    amul, yoff = 1, 0
    add_hit("skipbtn", "rect", x, y, bw, bh)
    shape(rrect(x, y + 6 * k, bw, bh, bh / 2), { "000000", 150 }, nil, 0, 12 * k)
    shape(rrect(x, y, bw, bh, bh / 2), { hot and "1e1e2e" or "11111b", 60 }, { C.text, hot and 120 or 165 }, 1.5 * k)
    label(text, x + 18 * k, y + bh / 2, 13.5 * k, "ffffff", 0, 4, 0.3)
    local gx, gy, gs = x + bw - 22 * k, y + bh / 2, 5 * k -- ⏭ glyph
    shape(string.format("m %.1f %.1f l %.1f %.1f l %.1f %.1f", gx - gs, gy - gs, gx + gs * 0.5, gy, gx - gs, gy + gs), { "ffffff", 0 })
    shape(rrect(gx + gs * 0.6, gy - gs, 2 * k, 2 * gs, 1 * k), { "ffffff", 0 })
    amul, yoff = sa, sy
end

local function dump_ass()
    if opts.dump == "" then return end
    local f = io.open(opts.dump, "w")
    if not f then return end
    f:write(string.format("[Script Info]\nScriptType: v4.00+\nPlayResX: %d\nPlayResY: %d\nWrapStyle: 2\n\n[V4+ Styles]\n", w, h))
    f:write("Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n")
    f:write("Style: Default,Nunito,20,&H00FFFFFF,&H00FFFFFF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,0,0,7,0,0,0,1\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n")
    for _, l in ipairs(lines) do f:write("Dialogue: 0,0:00:00.00,0:01:00.00,Default,,0,0,0,," .. l .. "\n") end
    -- the hit areas too, as comments (libass skips them): tests aim the mouse at a control by its id
    for _, q in ipairs(hits) do
        f:write(string.format("Comment: 0,0:00:00.00,0:00:00.00,Default,,0,0,0,,hit %s %s %.1f %.1f %.1f %s\n", q.id, q.kind, q.a, q.b, q.c, q.d and string.format("%.1f", q.d) or "-"))
    end
    f:close()
end

local function draw()
    lines, hits = {}, {}
    local skip_r = skip_button_range()
    if anim <= 0.002 and pop_anim <= 0.002 then
        if load_anim <= 0.002 and bar_anim <= 0.002 and not skip_r then ov.data = ""; ov:update(); return end
        layout()
        if bar_anim > 0.002 then -- controls hidden: a thin loading line along the bottom edge
            local lh = math.max(2, math.floor(3 * ub + 0.5))
            local sa = amul
            amul = bar_anim
            shape(rrect(0, h - lh, w, lh, 0), { C.text, 200 })
            amul = sa
            sweep(0, h - lh, w, lh)
        end
        draw_skipbtn(skip_r)
        draw_spinner()
        dump_ass()
        ov.res_x, ov.res_y = w, h
        ov.data = table.concat(lines, "\n")
        ov:update()
        return
    end
    layout()
    local function ss(x) x = math.max(0, math.min(1, x)); return x * x * (3 - 2 * x) end
    local function back(x) x = math.max(0, math.min(1, x)); local c1 = 1.35; local c3 = c1 + 1; return 1 + c3 * (x - 1) ^ 3 + c1 * (x - 1) ^ 2 end
    local body, content = ss(anim / 0.7), ss((anim - 0.22) / 0.78)
    local rise = appearing and back(anim) or ss(anim) -- springy on the way in, smooth on the way out
    local dock_off = (1 - rise) * 46 * u
    amul, yoff = body, -(1 - rise) * 26 * u
    local paused = mp.get_property_native("pause")
    local dur = mp.get_property_number("duration") or 0
    local pos = mp.get_property_number("time-pos") or 0
    local title = mp.get_property("media-title") or ""
    local show, ep, rest = title:match("^(.-)%s+[Ee]pisode%s+([%d%.]+)(.*)$") -- ani-cli adds " · filler" to filler episodes
    local filler = rest ~= nil and rest:lower():find("filler") ~= nil
    local eplabel = ep and ("Episode " .. ep) or nil
    if not show then
        -- series from the movies & series mode: "Show · S1E2 · Episode name"
        local s, se = title:match("^(.-)%s+·%s+(S%d+E%d+.*)$")
        if s then show, ep, eplabel = s, se, se else show, ep = title, nil end
    end

    -- top bar like design A: a soft shade, then top left the show (small mauve capitals), the episode's title large and
    -- a meta line
    local scrim_h = 175 * u
    for i = 0, 15 do
        shape(string.format("m 0 0 l %d 0 l %d %d l 0 %d", w, w, scrim_h, scrim_h), { "000000", lerp(110, 255, (i + 0.5) / 16) }, nil, 0, 0,
            { 0, math.floor(scrim_h * i / 16), w, math.floor(scrim_h * (i + 1) / 16) })
    end
    local kicker, big, meta = show, eplabel, {}
    local se_s, se_e, se_name = (eplabel or ""):match("^S(%d+)E(%d+)%s*·?%s*(.*)$")
    if se_s then -- series: "Show · S2E3 · Name"
        big = se_name ~= "" and se_name or ("Episode " .. se_e)
        meta[#meta + 1] = "Season " .. se_s .. " · Episode " .. se_e
    elseif not ep then -- a movie: "Title (2010)"
        local mt, yr = show:match("^(.-)%s*%((%d%d%d%d)%)$")
        kicker, big = "Movie", mt or show
        if yr then meta[#meta + 1] = yr end
    end
    if dur > 0 then meta[#meta + 1] = math.floor(dur / 60 + 0.5) .. " min" end
    -- macOS-style traffic lights top left (close, minimise, fullscreen), the title block below them
    local lx, ly, lgap = 30 * u, 30 * u, 24 * u
    local lights, glyph = { C.red, C.yellow, C.green }, { "×", "–", "+" }
    for i = 0, 2 do add_hit("light" .. i, "circle", lx + i * lgap, ly, 11 * u) end
    local hot_lights = hover and hover:find("^light")
    for i = 0, 2 do
        local cx = lx + i * lgap
        shape(circle(cx, ly, 7.5 * u), { lights[i + 1], 0 })
        if hot_lights then label(glyph[i + 1], cx, ly - 0.5 * u, 12 * u, C.crust, 40, 5, true) end
    end
    local tx0, ty0 = 30 * u - 7.5 * u, 66 * u
    local tmax = w - tx0 - 60 * u
    label(trunc(kicker:upper(), tmax, 12 * u), tx0, ty0, 12 * u, C.mauve, 0, 4, true)
    label(trunc(big or "", tmax, 24 * u), tx0, ty0 + 30 * u, 24 * u, "ffffff", 0, 4, true)
    local mline = table.concat(meta, "  ·  ")
    local my0 = ty0 + 58 * u
    local mx = tx0
    -- the quality chip: resolution and bitrate, peach for a poor copy
    local res, rate, poor = quality()
    if res then
        mx = mx + chip(rate and (res .. "  ·  " .. rate) or res, mx, my0, 4, poor and C.peach or C.text, 10.5) + 10 * u
    end
    if filler then
        shape(rrect(mx, my0 - 8 * u, 46 * u, 16 * u, 8 * u), { C.peach, 0 })
        label("FILLER", mx + 23 * u, my0, 9.5 * u, C.crust, 0, 5, true)
        mx = mx + 56 * u
    end
    if mline ~= "" then label(mline, mx, my0, 13 * u, C.sub, 0, 4, false) end
    -- dock: three floating glass pills (playback · progress · settings) that rise with a little spring
    yoff = dock_off
    local cy = g.cy
    local ph = g.dh
    local function button(id, cx, r, drawer)
        add_hit(id, "circle", cx, cy, r * 1.35)
        if hover == id then shape(circle(cx, cy, r * 1.2), { "ffffff", 222 }) end
        drawer(hover == id and "ffffff" or C.text)
    end
    local as_on = mp.get_property_native("user-data/ani/auto_skip")
    local an_on = mp.get_property_native("user-data/ani/auto_next")
    local has_eps = as_on ~= nil and ep ~= nil -- next / previous only for episodes played through ani
    local step2 = 40 * u

    -- left pill: (previous) -10s play +10s (next)
    local lw = (has_eps and 5 or 3) * step2 + 16 * u
    local lx0 = g.x0
    add_hit("panel", "rect", lx0, g.dy, lw, ph)
    glass(lx0, g.dy, lw, ph, ph / 2)
    amul = content
    local bx = lx0 + 8 * u + step2 / 2
    if has_eps then
        local px = bx
        button("prev", px, 13 * u, function(c) oicon("prev", px, cy, 22 * u, c == "ffffff" and c or C.sub) end)
        bx = bx + step2
    end
    local backx = bx
    button("back", backx, 13 * u, function(c) oicon("back", backx, cy, 25 * u, c) end)
    local tx = bx + step2
    add_hit("play", "circle", tx, cy, 20 * u)
    local pr = 17 * u * (hover == "play" and 1.08 or 1)
    shape(circle(tx, cy + 3 * u, 17 * u), { C.mauve, 135 }, nil, 0, 10 * u)
    shape(circle(tx, cy, pr), { C.mauve, 0 })
    svg(paused and "play_arrow" or "pause", tx, cy, 22 * u, C.crust)
    local fwdx = tx + step2
    button("fwd", fwdx, 13 * u, function(c) oicon("fwd", fwdx, cy, 25 * u, c) end)
    if has_eps then
        local nx2 = fwdx + step2
        button("next", nx2, 13 * u, function(c) oicon("next", nx2, cy, 22 * u, c == "ffffff" and c or C.sub) end)
    end

    -- right pill: volume · Auto skip ▾ · Auto next · ? · CC · speed · fullscreen
    local show_auto = as_on ~= nil and w > 1050 * u
    local srcs = mp.get_property_native("user-data/ani/sources")
    local show_src = srcs and #srcs > 0 -- always there, so it does not come and go between titles (one source: it lists that one)
    local pw, cw, sph = 64 * u, 22 * u, 26 * u
    local rw = 16 * u + 24 * u + 8 * u + 60 * u + 14 * u + (show_auto and (pw + cw + 6 * u + pw + 8 * u + step2) or 0) + (show_src and step2 or 0) + 3 * step2 + 8 * u
    local rx0 = w - g.x0 - rw
    amul = body
    add_hit("panel", "rect", rx0, g.dy, rw, ph)
    glass(rx0, g.dy, rw, ph, ph / 2)
    amul = content
    local vol = mp.get_property_number("volume") or 100
    local muted = mp.get_property_native("mute")
    local mxc = rx0 + 16 * u + 12 * u
    local vicon = (muted or vol == 0) and "volume_off" or (vol < 50 and "volume_down" or "volume_up")
    button("mute", mxc, 13 * u, function(c) oicon(vicon, mxc, cy, 22 * u, c) end)
    local vw, vh = 60 * u, 4 * u
    local vx = mxc + 12 * u + 8 * u
    add_hit("vol", "rect", vx - 8 * u, cy - 16 * u, vw + 16 * u, 32 * u)
    shape(rrect(vx, cy - vh / 2, vw, vh, vh / 2), { C.text, 175 })
    local vf = muted and 0 or math.min(1, vol / 100)
    shape(rrect(vx, cy - vh / 2, math.max(vh, vw * vf), vh, vh / 2), { "ffffff", 0 })
    shape(circle(vx + vw * vf, cy, (hover == "vol" and 7 or 5.5) * u), { "ffffff", 0 })
    g.vol = { x = vx, w = vw }
    local cx2 = vx + vw + 14 * u
    local function tooltip(cx, tip)
        local tw2 = (#tip * 6.6 + 22) * u
        local tcx2 = math.max(tw2 / 2 + 8 * u, math.min(w - tw2 / 2 - 8 * u, cx))
        shape(rrect(tcx2 - tw2 / 2, g.dy - 46 * u, tw2, 30 * u, 15 * u), { "0a0a10", 60 })
        label(tip, tcx2, g.dy - 31 * u, 13 * u, C.text, 0, 5, 0.2)
    end
    if show_auto then
        local function bg(on, hot) return on and { C.mauve, hot and 40 or 0 } or { "ffffff", hot and 205 or 232 } end
        -- Auto skip is a split button: the label half toggles openings/endings, the ▾ half opens the dropdown and is lit
        -- while filler skip is on
        local sf_on = mp.get_property_native("user-data/ani/skip_filler")
        local menu_open = popup and pop_kind == "skip"
        local sx0 = cx2
        local hot_main, hot_menu = hover == "auto_skip", hover == "skip_menu"
        local whole = rrect(sx0, cy - sph / 2, pw + cw, sph, sph / 2)
        shape(whole, bg(as_on, hot_main), nil, 0, 0, { math.floor(sx0) - 2, math.floor(cy - sph / 2) - 2, math.floor(sx0 + pw), math.ceil(cy + sph / 2) + 2 })
        shape(whole, bg(sf_on or menu_open, hot_menu), nil, 0, 0, { math.floor(sx0 + pw), math.floor(cy - sph / 2) - 2, math.ceil(sx0 + pw + cw) + 2, math.ceil(cy + sph / 2) + 2 })
        shape(rrect(sx0 + pw - 0.5 * u, cy - sph / 2 + 5 * u, 1 * u, sph - 10 * u, 0.5 * u), { C.crust, (as_on or sf_on) and 120 or 200 })
        add_hit("auto_skip", "rect", sx0, cy - 19 * u, pw, 38 * u)
        add_hit("skip_menu", "rect", sx0 + pw, cy - 19 * u, cw, 38 * u)
        label("Auto skip", sx0 + pw / 2, cy, 11.5 * u, as_on and C.crust or (hot_main and "ffffff" or C.sub), 0, 5, false)
        local vx0, vc = sx0 + pw + cw / 2 - 0.5 * u, (sf_on or menu_open) and C.crust or (hot_menu and "ffffff" or C.sub)
        local dyc = menu_open and -1 or 1 -- the chevron points up while the dropdown is open
        shape(string.format("m %.1f %.1f l %.1f %.1f l %.1f %.1f", vx0 - 4 * u, cy - 2 * dyc * u, vx0 + 4 * u, cy - 2 * dyc * u, vx0, cy + 2.5 * dyc * u), { vc, 0 })
        g.skip_cx = sx0 + (pw + cw) / 2
        if hot_main then tooltip(sx0 + pw / 2, "Skip openings and endings automatically: " .. (as_on and "on" or "off")) end
        if hot_menu then tooltip(sx0 + pw + cw / 2, "Skip filler episodes: " .. (sf_on and "on" or "off") .. " · more options") end
        local ax = sx0 + pw + cw + 6 * u
        local hot = hover == "auto_next"
        add_hit("auto_next", "rect", ax, cy - 19 * u, pw, 38 * u) -- as tall as the round buttons' hit areas, not just the pill
        shape(rrect(ax, cy - sph / 2, pw, sph, sph / 2), bg(an_on, hot))
        label("Auto next", ax + pw / 2, cy, 11.5 * u, an_on and C.crust or (hot and "ffffff" or C.sub), 0, 5, false)
        if hot then tooltip(ax + pw / 2, "Play the next episode automatically: " .. (an_on and "on" or "off")) end
        local kx = ax + pw + 8 * u + step2 / 2
        local keys_open = popup and pop_kind == "keys"
        add_hit("keys", "circle", kx, cy, 19 * u)
        if hover == "keys" and not keys_open then shape(circle(kx, cy, 16 * u), { "ffffff", 222 }) end
        if keys_open then shape(circle(kx, cy, 16 * u), { C.mauve, 0 }) end
        label("?", kx, cy, 15 * u, keys_open and C.crust or (hover == "keys" and "ffffff" or C.text), 0, 5, 0.3)
        cx2 = kx + step2 / 2
    end
    if show_src then
        -- Source: two opposed arrows (switch stream); lit while its dropdown is open
        local scx = cx2 + step2 / 2
        local open_ = popup and pop_kind == "src"
        add_hit("src", "circle", scx, cy, 19 * u)
        if hover == "src" and not open_ then shape(circle(scx, cy, 16 * u), { "ffffff", 222 }) end
        if open_ then shape(circle(scx, cy, 16 * u), { C.mauve, 0 }) end
        local ic = open_ and C.crust or (hover == "src" and "ffffff" or C.text)
        local a, b, hy = 8 * u, 4 * u, 4 * u
        -- ASS closes every path, so each stroke runs out and back (like the checkmark)
        local function arrow(x0, x1, yy)
            local d = x1 > x0 and -b or b
            shape(string.format("m %.1f %.1f l %.1f %.1f l %.1f %.1f l %.1f %.1f l %.1f %.1f l %.1f %.1f", x0, yy, x1, yy, x1 + d, yy - b, x1, yy, x1 + d, yy + b, x1, yy), nil, { ic, 0 }, 0.75 * u) -- a border grows both ways: 1.5 px
        end
        arrow(scx - a, scx + a, cy - hy)
        arrow(scx + a, scx - a, cy + hy)
        g.src_cx = scx
        if hover == "src" and not open_ then
            local n = mp.get_property_native("user-data/ani/source")
            tooltip(scx, "Source: " .. ((n and srcs[n]) or "?") .. " · switch")
        end
        cx2 = cx2 + step2
    end
    local ccx = cx2 + step2 / 2
    local sub_on = mp.get_property("sid") ~= "no"
    local subs_open = popup and (pop_kind == "subs" or pop_kind == "style")
    add_hit("cc", "circle", ccx, cy, 19 * u)
    if hover == "cc" and not subs_open then shape(circle(ccx, cy, 16 * u), { "ffffff", 222 }) end
    if subs_open then shape(circle(ccx, cy, 16 * u), { C.mauve, 0 }) end
    oicon("cc", ccx, cy, 23 * u, subs_open and C.crust or (sub_on and (hover == "cc" and "ffffff" or C.text) or C.overlay))
    -- the speed shows on the Settings button (the speed tile in there changes it)
    local sx = ccx + step2
    local set_open = popup and pop_kind == "set"
    add_hit("speed", "circle", sx, cy, 19 * u)
    if hover == "speed" and not set_open then shape(circle(sx, cy, 16 * u), { "ffffff", 222 }) end
    if set_open then shape(circle(sx, cy, 16 * u), { C.mauve, 0 }) end
    label(string.format("%gx", mp.get_property_number("speed") or 1), sx, cy, 13 * u, set_open and C.crust or (hover == "speed" and "ffffff" or C.text), 0, 5, 0.3)
    local fx = sx + step2
    button("full", fx, 13 * u, function(c) oicon(mp.get_property_native("fullscreen") and "full_exit" or "full", fx, cy, 21 * u, c) end)
    g.pop = { right = w - g.x0 - 6 * u, bottom = g.dy - 14 * u }

    -- middle pill: elapsed · bar (AniSkip ranges marked) · remaining; it takes whatever room is left
    local mx0, mx1 = lx0 + lw + g.gap, rx0 - g.gap
    if mx1 - mx0 > 160 * u then
        amul = body
        add_hit("panel", "rect", mx0, g.dy, mx1 - mx0, ph)
        glass(mx0, g.dy, mx1 - mx0, ph, ph / 2)
        amul = content
        local bx0, bx1 = mx0 + 22 * u + 44 * u, mx1 - 22 * u - 54 * u
        g.bar = { x = bx0, y = cy - 3 * u, w = bx1 - bx0, h = 5 * u }
        local b = g.bar
        add_hit("bar", "rect", b.x - 10 * u, cy - 18 * u, b.w + 20 * u, 36 * u)
        local hot = hover == "bar" or dragging == "bar"
        local bh = b.h * (hot and 1.5 or 1)
        local by = cy - bh / 2
        label(fmt(pos), b.x - 12 * u, cy, 13 * u, C.text, 0, 6, 0.3)
        label("-" .. fmt(dur - pos), b.x + b.w + 12 * u, cy, 13 * u, C.sub, 0, 4, 0.3)
        shape(rrect(b.x, by, b.w, bh, bh / 2), { C.text, 200 })
        local cache = mp.get_property_number("demuxer-cache-time")
        if cache and dur > 0 then shape(rrect(b.x, by, b.w * math.min(1, cache / dur), bh, bh / 2), { C.text, 175 }) end
        for _, r in ipairs(ranges) do
            -- clamped to the bar: a range past the end (a wrong duration, an ending that runs over) never spills out
            local s0, e0 = math.max(0, math.min(r.s, dur)), math.max(0, math.min(r.e, dur))
            if dur > 0 and e0 > s0 then shape(rrect(b.x + b.w * s0 / dur, by, math.max(b.w * (e0 - s0) / dur, 4 * u), bh, bh / 2), { C.mauve, 90 }) end
        end
        local frac = dur > 0 and math.min(1, pos / dur) or 0
        shape(rrect(b.x, by, math.max(bh, b.w * frac), bh, bh / 2), { "ffffff", 0 })
        sweep(b.x, by, b.w, bh)
        local kr = (hot and 7.5 or 6) * u
        shape(circle(b.x + b.w * frac, cy + 1.5 * u, kr), { "000000", 170 }, nil, 0, 3.5 * u)
        shape(circle(b.x + b.w * frac, cy, kr), { "ffffff", 0 })
        if hover == "bar" and dur > 0 then
            local tx2 = math.max(44 * u, math.min(w - 44 * u, mx))
            shape(rrect(tx2 - 36 * u, g.dy - 46 * u, 72 * u, 30 * u, 15 * u), { "0a0a10", 60 })
            label(fmt(math.max(0, math.min(1, (mx - b.x) / b.w)) * dur), tx2, g.dy - 31 * u, 14 * u, C.text, 0, 5, 0.3)
        end
    else
        g.bar = { x = 0, y = 0, w = 1, h = 1 }
    end

    if pop_anim > 0.002 then -- the popover scales up from its corner of the dock
        local pa = ss(pop_anim)
        amul, yoff, u = pa, (1 - back(pop_anim)) * 18 * ub, ub
        draw_popover()
    end
    amul, yoff = 1, 0
    draw_skipbtn(skip_r)
    draw_spinner()

    ov.res_x, ov.res_y = w, h
    ov.data = table.concat(lines, "\n")
    ov:update()
    dump_ass()
end

-- ---------------------------------------------------------------- interaction
local SPEEDS = { 1, 1.25, 1.5, 2, 0.75 }
local function cycle_speed()
    local cur, nxt = mp.get_property_number("speed") or 1, 1
    for i, s in ipairs(SPEEDS) do if math.abs(s - cur) < 0.01 then nxt = SPEEDS[i % #SPEEDS + 1] end end
    mp.set_property_number("speed", nxt)
end
local function set_bar(x)
    mp.commandv("seek", string.format("%.2f", math.max(0, math.min(1, (x - g.bar.x) / g.bar.w)) * 100), "absolute-percent+keyframes")
end
local function set_vol(x)
    if not g.vol then return end
    mp.set_property_number("volume", math.floor(math.max(0, math.min(1, (x - g.vol.x) / g.vol.w)) * 100 + 0.5))
    mp.set_property_native("mute", false)
end
local function step(prop, delta, lo, hi, nd)
    local v = (mp.get_property_number(prop) or 0) + delta
    v = math.max(lo, math.min(hi, v))
    mp.set_property_number(prop, tonumber(string.format("%." .. nd .. "f", v)))
    save_subs()
end

local function on_click(ev)
    if ev.event == "up" then dragging = nil; return end
    if ev.event ~= "down" then return end
    local id = hover
    if id ~= "search" then search.focus = false end
    if id == "bar" then dragging = "bar"; set_bar(mx)
    elseif id == "vol" then dragging = "vol"; set_vol(mx)
    elseif id == "play" then mp.commandv("cycle", "pause")
    elseif id == "back" then mp.commandv("seek", "-10")
    elseif id == "fwd" then mp.commandv("seek", "10")
    elseif id == "prev" then mp.commandv("script-message-to", "ani", "prev")
    elseif id == "next" then mp.commandv("script-message-to", "ani", "next")
    elseif id == "skipbtn" then mp.commandv("script-message-to", "ani", "skip")
    elseif id == "mute" then mp.commandv("cycle", "mute")
    elseif id == "full" then mp.commandv("cycle", "fullscreen")
    elseif id == "speed" then if popup and pop_kind == "set" then popup = false else popup, pop_kind = true, "set" end
    elseif id == "speed:cycle" then cycle_speed()
    elseif id == "cc" then if popup and (pop_kind == "subs" or pop_kind == "style") then popup = false else popup, pop_kind, scroll_to_sel = true, "subs", true end
    elseif id and id:find("^page:") then
        popup, pop_kind, track_scroll, scroll_to_sel = true, id:match("^page:(%a+)"), 0, true
        if pop_kind == "style" then pop_kind = "subs" end
    elseif id == "close" then popup = false
    elseif id == "autosync" then set_autosync(not sync.on)
    elseif id == "subs:more" then mp.commandv("script-message", "ani-more-subs")
    elseif id == "search" then search.focus = true
    elseif id == "keys" then if popup and pop_kind == "keys" then popup = false else popup, pop_kind = true, "keys" end
    elseif id == "auto_skip" then mp.commandv("script-message-to", "ani", "toggle", "skip")
    elseif id == "auto_next" then mp.commandv("script-message-to", "ani", "toggle", "next")
    elseif id == "skip_filler" then mp.commandv("script-message-to", "ani", "toggle", "filler")
    elseif id == "skip_menu" then if popup and pop_kind == "skip" then popup = false else popup, pop_kind = true, "skip" end
    elseif id == "src" then if popup and pop_kind == "src" then popup = false else popup, pop_kind = true, "src" end
    elseif id and id:find("^src:") then popup = false; mp.commandv("script-message-to", "ani", "source", id:sub(5))
    elseif id == "light0" then mp.commandv("quit")
    elseif id == "light1" then mp.set_property_native("window-minimized", true)
    elseif id == "light2" then mp.commandv("cycle", "fullscreen")
    elseif id == "size-" then step("sub-scale", -0.1, 0.4, 3, 2)
    elseif id == "size+" then step("sub-scale", 0.1, 0.4, 3, 2)
    elseif id == "delay-" then step("sub-delay", -0.1, -60, 60, 1)
    elseif id == "delay+" then step("sub-delay", 0.1, -60, 60, 1)
    elseif id == "delay0" then mp.set_property_number("sub-delay", (sync.on and sync.delay) or 0); save_subs()
    elseif id == "pos-" then step("sub-pos", -3, 0, 150, 0)
    elseif id == "pos+" then step("sub-pos", 3, 0, 150, 0)
    elseif id and id:find("^color:") then mp.set_property("sub-color", "#" .. id:sub(7)); save_subs()
    elseif id and id:find("^bars:") then mp.set_property("background-color", "#" .. id:sub(6)); save_subs()
    elseif id == "outline-" then step("sub-outline-size", -0.5, 0, 6, 2)
    elseif id == "outline+" then step("sub-outline-size", 0.5, 0, 6, 2)
    elseif id == "shadow-" then step("sub-shadow-offset", -0.5, 0, 6, 1)
    elseif id == "shadow+" then step("sub-shadow-offset", 0.5, 0, 6, 1)
    elseif id == "bg-" then set_bg(sub_bg - 25); save_subs()
    elseif id == "bg+" then set_bg(sub_bg + 25); save_subs()
    elseif id and id:find("^track:") then
        local t = id:sub(7)
        mp.set_property("sid", t == "off" and "no" or t)
    elseif id == nil and popup then popup = false; search.text = "" end
end

local function update_binding()
    local want = (hover ~= nil and hover ~= "panel") or dragging ~= nil or popup
    if want and not binding_on then
        mp.add_forced_key_binding("mbtn_left", "glass_click", on_click, { complex = true }); binding_on = true
    elseif not want and binding_on then
        mp.remove_key_binding("glass_click"); binding_on = false
    end
    -- mpv sends a double click as its own key (mbtn_left_dbl), bound to fullscreen by default: on the HUD (its
    -- background too) or with a popover open it is swallowed, so quick clicks on buttons never toggle fullscreen.
    -- Double-clicking the video itself still does
    local eat = hover ~= nil or dragging ~= nil or popup
    if eat and not dbl_on then
        mp.add_forced_key_binding("mbtn_left_dbl", "glass_dbl", function() end); dbl_on = true
    elseif not eat and dbl_on then
        mp.remove_key_binding("glass_dbl"); dbl_on = false
    end
    -- the wheel scrolls a long track list while the mouse is over it (it seeks everywhere else)
    local L = g.list
    local wheel = popup and pop_kind == "subs" and L and L.more and mx >= L.x and mx <= L.x + L.w and my >= L.y and my <= L.y + L.h
    if wheel and not wheel_on then
        mp.add_forced_key_binding("WHEEL_UP", "glass_wheel_up", function() track_scroll = math.max(0, track_scroll - 1) end, { repeatable = true })
        mp.add_forced_key_binding("WHEEL_DOWN", "glass_wheel_down", function() track_scroll = track_scroll + 1 end, { repeatable = true })
        wheel_on = true
    elseif not wheel and wheel_on then
        mp.remove_key_binding("glass_wheel_up"); mp.remove_key_binding("glass_wheel_down"); wheel_on = false
    end
    -- typing into the language search: letters go to it (not to mpv's keys) until Enter, Esc or a click elsewhere
    if search.focus and not (popup and pop_kind == "subs") then search.focus = false end
    if search.focus and not typing_on then
        mp.add_forced_key_binding("ANY_UNICODE", "glass_type", function(e)
            -- key_text is what the key types; keys sent over IPC carry only their name
            local c = e.key_text or (e.key_name == "SPACE" and " ") or (e.key_name and #e.key_name == 1 and e.key_name)
            if e.event ~= "up" and c and c:match("^[%w%s%-]$") then search.text = search.text .. c; track_scroll = 0 end
        end, { complex = true, repeatable = true })
        mp.add_forced_key_binding("BS", "glass_type_bs", function() search.text = search.text:gsub("[%z\1-\127\194-\244][\128-\191]*$", ""); track_scroll = 0 end, { repeatable = true })
        mp.add_forced_key_binding("ENTER", "glass_type_enter", function() search.focus = false end)
        mp.add_forced_key_binding("ESC", "glass_type_esc", function() search.focus, search.text = false, "" end)
        typing_on = true
    elseif not search.focus and typing_on then
        for _, n in ipairs({ "glass_type", "glass_type_bs", "glass_type_enter", "glass_type_esc" }) do mp.remove_key_binding(n) end
        typing_on = false
    end
end

local function tick()
    -- auto sync works on the stream, not the window: it runs while the window is minimized or not drawn yet too
    if sync.on and (not sync_check or mp.get_time() - sync_check > 0.5) then sync_check = mp.get_time(); start_sync() end
    w, h = mp.get_osd_size()
    if (not w or w == 0) and opts.dump ~= "" then w, h = 1280, 720 end -- offscreen check without a window
    if not w or w == 0 then return end
    sync_ranges()
    local was = hover
    hover = inside and find_hit(mx, my) or nil
    if hover ~= was then mp.set_property_native("user-data/glass/hover", hover or "") end -- for testing the hit areas over IPC
    if dragging == "bar" then set_bar(mx) elseif dragging == "vol" then set_vol(mx) end
    update_binding()
    local now = mp.get_time()
    local idle_for = now - last_move
    -- a drag whose button-up happened outside the window never ends on its own
    if dragging and (not inside or idle_for > 8) then dragging = nil end
    -- what keeps the HUD up: moving the mouse (2.4 s), resting on a real control (6 s), being paused (5 s), a drag or an
    -- open popover. Resting on the dock's background or the top/bottom edge no longer keeps it up forever
    local on_control = hover ~= nil and hover ~= "panel"
    local target = (opts.show == "1" or popup or dragging or mp.get_property_native("idle-active")
        or (inside and (idle_for < 2.4 or (on_control and idle_for < 6) or (mp.get_property_native("pause") and idle_for < 5)))) and 1 or 0
    -- the cursor goes with the HUD (mpv's own cursor-autohide timer is unreliable on macOS)
    local hide_cursor = target == 0 and inside
    if hide_cursor ~= cursor_hidden then
        cursor_hidden = hide_cursor
        mp.set_property("cursor-autohide", hide_cursor and "always" or "no")
    end
    layout()
    if target ~= lifted then -- keep subtitles above the panel while it is up
        lifted = target
        mp.set_property_number("sub-margin-y", lifted == 1 and math.ceil((g.dh + 18 * u + 26 * u) * 720 / h) or 36)
    end
    local dt = last_tick and math.min(0.1, now - last_tick) or 0.033
    last_tick = now
    appearing = target == 1
    anim = math.max(0, math.min(1, anim + (appearing and dt / 0.42 or -dt / 0.5)))
    pop_anim = math.max(0, math.min(1, pop_anim + (popup and dt / 0.28 or -dt / 0.2)))
    -- loading: before the first frame, or stalled on the network. Short hiccups (seeks) stay invisible for 0.35s.
    local busy, text = false, nil
    if not mp.get_property_native("idle-active") then
        if mp.get_property_native("time-pos") == nil then busy, text = true, "Loading episode…"
        elseif mp.get_property_native("paused-for-cache") then busy, text = true, "Buffering…" end
    elseif mp.get_property_native("user-data/ani/state") == "waiting" then
        busy, text = true, mp.get_property_native("user-data/ani/text") -- opened before the stream was found
    end
    if opts.load == "1" then busy, text = true, "Loading episode…" end -- screenshots
    if busy then load_since = load_since or now else load_since = nil end
    if text then load_text = text end
    local show_spin = busy and now - load_since > (text == "Buffering…" and 0.35 or 0)
    load_anim = math.max(0, math.min(1, load_anim + (show_spin and dt / 0.25 or -dt / 0.3)))
    -- loading bar: seeking or waiting for the network while a file plays (0.12 s grace so instant seeks don't flash it)
    local bar_busy = not mp.get_property_native("idle-active") and mp.get_property_native("time-pos") ~= nil
        and (mp.get_property_native("seeking") or mp.get_property_native("paused-for-cache"))
    if opts.load == "2" then bar_busy = true end -- screenshots of the loading bar
    if bar_busy then bar_since = bar_since or now else bar_since = nil end
    local show_bar = bar_busy and now - bar_since > 0.12
    bar_anim = math.max(0, math.min(1, bar_anim + (show_bar and dt / 0.15 or -dt / 0.35)))
    draw()
end

mp.observe_property("mouse-pos", "native", function(_, p)
    if not p then return end
    inside = p.hover
    if p.x ~= mx or p.y ~= my then last_move = mp.get_time() end
    mx, my = p.x, p.y
end)
if opts.dump ~= "" then -- tests without a window: a pretend mouse ("script-message-to glass glass-mouse x y")
    mp.register_script_message("glass-mouse", function(x, y) mx, my, inside, last_move = tonumber(x), tonumber(y), true, mp.get_time() end)
end
mp.add_key_binding("c", "glass_subs", function()
    if popup and (pop_kind == "subs" or pop_kind == "style") then popup = false else popup, pop_kind, scroll_to_sel = true, "subs", true end
end)
mp.add_key_binding("h", "glass_keys", function()
    if mp.get_property_native("user-data/ani/auto_skip") == nil then return end
    if popup and pop_kind == "keys" then popup = false else popup, pop_kind = true, "keys" end
end)
mp.add_key_binding("ESC", "glass_close", function() if popup then popup = false else mp.commandv("set", "fullscreen", "no") end end)
mp.add_periodic_timer(1 / 60, tick) -- 60 fps: animations follow the display instead of stepping
mp.register_event("shutdown", function()
    ov:remove()
    -- a sync round or the listening still going: mpv ends its ffmpeg, its files stay otherwise
    stop_listen()
    for _, f in ipairs(sync.tmp or {}) do os.remove(f) end
end)
