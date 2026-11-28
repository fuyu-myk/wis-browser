# Scene files

Wis can draw your own launchpad scenes. In Settings, Appearance, open a workspace's background, pick Scene, then choose "Add scene file…" or drop a file on the scene tiles. A file named like one already kept replaces it. Backups of your workspaces carry your scene files; restoring one keeps your own file of a name and adds the others.

Two kinds are read: shader scenes and text reels. Examples are in [scene-examples](scene-examples).

## Shader scenes (`.wisscene`)

A GLSL ES 3.00 function that runs once for each character cell (7 by 12 px) of the launchpad, 15 times a second, after a few header comments:

```glsl
// wisscene 1
// name: Tide pools
// ramp: " .:-=+*#"
// fine: 2
// Ripples over water that follows the day where your time zone is.
vec4 scene(vec2 cell, vec2 grid, float t, inout int ramp, inout vec3 back) {
  vec2 p = (cell + 0.5 + gSub) / grid;
  float w = fbm(vec2(p.x * 6.0 + t * 0.05, p.y * 4.0 - t * 0.03));
  vec3 night = vec3(0.02, 0.05, 0.10), day = vec3(0.20, 0.45, 0.60);
  back = mix(night, day, daylight()) * (0.6 + 0.6 * w) + vec3(0.35, 0.18, 0.05) * golden();
  return vec4(0.7, 0.9, 1.0, w * w);
}
```

- **Header:** `// wisscene 1` comes first. `name` is up to 64 characters. Each of one to four `ramp` lines is a quoted space, then up to 63 glyphs from faint to bright. `fine` (1 to 3, default 1) draws the backdrop that many times across each cell, for sharp edges.
- **Inputs:** `cell` is the cell's column and row, row 0 at the top; `grid` is the whole grid's size in cells; `t` is seconds.
- **Output:** return the glyph's colour in `rgb` and its brightness (0 to 1) in `a`, which picks the glyph from ramp `ramp`. Set `back` to the colour behind the cell, blended smoothly between cells.
- **Clock:** `uHour` is the local hour (0 to 24), `uYear` how far through the year (0 to 1), and `uSun` the sun's altitude and azimuth in radians, all at your time zone's place. `gSub` is where in the cell a `fine` sample sits.
- **Helpers:** `hash11`, `hash21`, `noise`, `fbm`, `daylight()` (0 at night, 1 by day) and `golden()` (highest at sunrise and sunset). Names starting with `u` or `g` belong to Wis, so a scene defines its own under other names. A drop-in follows no live weather.
- **Limits:** up to 64 KB. Before keeping a file, Wis compiles it, naming the line of any error, and times one full-window frame: slower than 50 ms is refused. A file restored from a backup gets the same check the first time it is shown. A scene that fails it, or stops the graphics processor while drawing, is skipped until its file changes. Under Reduce Motion it shows one still frame of now.

## Text reels (`.wisreel`)

Frames of plain text, shown one after another in one colour over one background, centred on the launchpad:

```text
wisreel 1
name: Candle
fps: 3
colour: #f3c98b
background: #120d0a
---
(the first frame)
---
(the next frame)
```

- **Header:** `wisreel 1` comes first. `name` is up to 64 characters. `fps` is 1 to 15 (default 8); the launchpad draws about 12 frames a second, so a faster reel skips frames to keep time. `colour` and `background` are `#rrggbb`. `separator` names another frame line for art that needs `---`.
- **Frames:** each starts after a separator line and is cropped about its centre when larger than the window. Use spaces, not tabs. Each character takes one cell, so combining marks and emoji sequences take one for each part.
- **Limits:** up to 1 MB, 1000 frames of 400 by 200 characters, and 252 different characters. Under Reduce Motion it shows the first frame.
