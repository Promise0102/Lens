# Island component style cards

The bundled images use the native island renderer with sample data. The settings
page displays these examples without accessing the media session, system counters
or connected peripherals.

The flip and pixel clock cards added on 2026-11-09 use the same native drawing
entry point and 200 x 144 DIP canvas at 192 DPI. clock-flip.png and its -en
variant show 12:54 PM; clock-pixel.png and its -en variant show 15:06:00.
Flip uses system numeric glyphs and a bounded split-flap transition at minute
changes; pixel digits are square geometry with no font dependency. The four
PNG examples remain static and do not start timers in the settings page.

- `clock-simple.png`, `clock-progress.png`, `clock-digital.png`, `clock-date.png`
  (and their `-en` variants): `DrawIslandClockCard`,
  fixed local time 2026-11-09 Monday 16:28:36, 200 x 144 DIP at 192 DPI.
- The `music.png` and `music-en.png` cards use the centered `CaptionCard`
  renderer with the bundled `assets/island-preview/cover.png` artwork, a sample
  title (林间来信 or Forest) and Lens as the artist. The 232 × 144 DIP frame
  at 192 DPI has five resting dots. Hover or keyboard focus animates the dots
  with CSS when reduced motion is off.
- The `calendar-weather.png` and `todos.png` cards and their English variants
  use native `IslandWindow::Preview` output cropped to each component.
- The `countdown.png` and `countdown-en.png` cards use
  `DrawIslandCountdownCard` on a 200 × 144 DIP canvas at 192 DPI.
  The event is New Year on 2027-01-01, 26 days after the sample date 2026-12-06.
- The `system.png` and `system-en.png` cards use `DrawIslandPerformanceCard`
  with a 276 × 144 DIP canvas at 192 DPI. Sample usage is 13% CPU, 77% GPU
  and 57% memory. The lower rings show sample battery levels for a VGN
  DragonFly F2 Ultra+ mouse (76%) and an AULA F75 keyboard (26%).

The optional `-en` suffix selects the English rendering. Other files use Chinese.
Generate the other cards with `lume-dynamic-island-test`; output is under
`verification/dynamic-island/style-*.png` beside the test executable.
Keep the centered music card when refreshing these files. The test also renders
a separate playback control layout.
