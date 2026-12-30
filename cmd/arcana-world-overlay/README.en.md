# Arcana World Overlay

[中文](README.md) · **English** · [Back to Arcana World](../../README.en.md)

The desktop overlay shows room status and live chat. By default it lets clicks pass through and leaves focus on your current window. You can also [run it on its own](#standalone-use) to show a notice, a clock, or text from another program.

## Turn on the overlay

Extract the archive and keep `libexec/` next to the main program. The overlay appears on this computer and closes when Arcana World exits.

- **Terminal (`--tui`):** Press `3` for Danmaku overlay, choose an Overlay style, and turn on Overlay. Pick screens under Select overlay displays (`r` refreshes the list) and events under Select events.
- **Native window (`--gui`):** Under Overlay → Position & size, choose a style and content mode. Click Choose displays, select screens, then click Apply. Pick events under Overlay events and turn on Desktop overlay.

Select multiple screens to show the overlay on each, or select none to hide it. If a selected screen disconnects, its overlay returns when it reconnects.

`--overlay` and `--overlay=false` override the saved switch for this run and lock it in the GUI. If you set `--overlay-executable`, choose a helper matching the main program's version and the selected style.

### Content

Choose Live danmaku, Room status, or Status and danmaku. In the terminal, use Overlay content and appearance. Room status can stay visible when chat listening is off.

The terminal uses the main chat list. The GUI reads recent room events independently, so pausing the list leaves the overlay running. Both use the chat limit up to 100 messages, prioritizing the newest complete messages that fit. The Elegant overlay lets you lower the limit under Typography → Visible messages and may skip messages during bursts.

The overlay hides likes by default. Enable them in the event list. Overlay and speech have separate event selections but share [global block words](../../docs/blocklist.md). To change the wording, edit `templates/overlay.en.yaml` or `templates/overlay.zh-CN.yaml` in the data directory and restart. See Customize overlay and TTS formats in terminal help for examples.

### Appearance

Turn on Sample preview to check the overlay without signing in. Samples stay out of history and speech. Leaving the page restores live content.

- Adjust position, size, padding, fonts, and colors under Overlay content and appearance (terminal) or Overlay (GUI). The terminal previews changes live. Use `↑` / `↓` to adjust numbers, `Enter` to save, and `Esc` to revert.
- Move the Elegant overlay: click Unlock overlay under Overlay → Position & size. Start dragging within 10 seconds and release to save. If you don't drag, click-through resumes after 10 seconds.
- In the Elegant overlay, chat and cards scroll together. Messages are clipped at the top edge without fading out.
- Fade out each message: each message has its own timer starting when it arrives. The lifetime defaults to 8 seconds (1–600 seconds), including a 0.4-second fade at the end. Room status and the panel background stay visible.
- Auto-hide: enable Hide when no new messages on the Elegant overlay. The panel fades out after the text stays unchanged for the specified interval and fades back in on update.
- OBS capture: enable Show in Dock (macOS) or Show in taskbar (Windows) to help OBS find the Elegant overlay window.

Restoring default appearance resets position, size, displays, fonts, and other appearance settings. It keeps the style, content mode, and on/off switch.

### Overlay not visible

Check the selected displays and auto-hide settings, then try Sample preview:

- Samples appear: check chat listening, selected events, and block words.
- No samples appear: check Logs (terminal) or Activity (GUI). Run `arcana-world --doctor --overlay` to check the selected helper's path and desktop environment. After fixing the problem, turn the overlay off and back on.

## Two overlays

- **Native overlay:** text with type labels for gifts, memberships, paid messages and notices. Outline and opacity are adjustable.
- **Elegant overlay (default):** gifts, mystery boxes, memberships and paid messages appear on colored cards. The amount and gift name appear below the sender’s name, with the quantity and icon on the right. Supports avatars, fan medals and inline emotes, with adjustable layout, gradients, rounded corners, shadows and entrance animations. Text remains visible if images fail to load.

Both overlays use amount-based colors by default. Custom membership and Super Chat colors take precedence. Mystery boxes show the source box and reward. The total reward value determines the displayed amount and color. Unknown amounts are omitted. Mystery boxes use dedicated wording instead of the regular gift template.

Both styles share content, position, size, fonts, colors, and display selection. Switching styles preserves the Elegant overlay's layout and motion settings.

## Supported platforms

| Platform | Native overlay | Elegant overlay |
| --- | --- | --- |
| macOS (Apple silicon) | Supported | Supported |
| Windows 10 1803 or later (x64, ARM64) | Supported | Requires a Direct3D 11 driver |
| Linux Wayland (KDE Plasma, niri, or another layer-shell desktop) | Supported | Supported |
| GNOME Wayland | Not supported | Requires the [GNOME extension](../../docs/gnome-overlay.md) (Chinese) |
| Linux X11 | Not supported | Supported; transparency requires a desktop compositor |

Wayland sessions do not fall back to XWayland. On macOS the overlay spans desktop spaces without Accessibility or Screen Recording permission. Lock screens, secure system surfaces, and exclusive fullscreen games may cover it.

## Standalone use

Run the helper from the extracted archive directory or `bin/` for local builds. Add `.exe` on Windows.

| Overlay | Helper |
| --- | --- |
| Native overlay | `libexec/arcana-world-overlay` |
| Elegant overlay (Linux, Windows) | `libexec/arcana-world-overlay-gpui` |
| Elegant overlay (macOS) | `libexec/Arcana World Elegant Overlay.app/Contents/MacOS/arcana-world-overlay-gpui` |

Use `-help` for all options and ranges. Press `Ctrl+C` to exit or add `-duration 30s` to exit after 30 seconds. Pass the following options to the helper.

### Position and appearance

```sh
./libexec/arcana-world-overlay -text 'Welcome to the stream' -anchor bottom-left -x 24 -y 24 -width 480 -height 200 -padding 20 -font-size 28 -background-alpha 0.25
```

The default is 420 × 236, centered on the left edge, with font size 14 and 35% background opacity. Position, dimensions, padding, and font size follow display scaling. Text wraps and newlines separate messages. The native overlay aligns text at the top; the Elegant overlay places the newest message at the bottom.

| Option | Purpose |
| --- | --- |
| `-anchor` | Top: `top-left`, `top`, `top-right`; middle: `left`, `center`, `right`; bottom: `bottom-left`, `bottom`, `bottom-right` |
| `-x`, `-y` | Positive offsets move inward from an edge or right/down when centered |
| `-width`, `-height`, `-padding` | Width, height, and padding. Use one padding value or four for top, right, bottom, left |
| `-font`, `-font-size`, `-font-weight` | Font family (system default), size, weight (100–900) |
| `-italic`, `-outline=false` | Enable italics, disable the outline |
| `-text-alpha`, `-background-alpha` | Text and background opacity (0–1) |

### Live text

Choose one mode:

```sh
# Update the clock every second
./libexec/arcana-world-overlay -text 'Current time' -clock
# Each line replaces all text (up to 1 MiB per line); the last stays after input ends
printf '%s\n' 'New notice' | ./libexec/arcana-world-overlay -stdin
# Loop sample chat messages
./libexec/arcana-world-overlay -demo
```

### Displays

Use `-list-displays` to print display IDs and names as JSON, then choose one method:

- Multiple screens: `-displays '["ID1","ID2"]'` mirrors the overlay; `-displays '[]'` hides it everywhere.
- One screen: on macOS use `-display <ID>`; on Windows use `-display 2` (second screen) or `-output <device name>`; on Linux use an output name such as `-output DP-1`.

### Elegant overlay options

| Purpose | Options |
| --- | --- |
| Allow dragging, disable motion, show in Dock or taskbar | `-unlocked`, `-reduced-motion`, `-show-in-taskbar` |
| Auto-hide and delay in seconds | `-idle-hide`, `-idle-seconds` |
| Layout | `-align`, `-history-scale`, `-latest-scale`, `-line-spacing`, `-message-spacing`, `-history-alpha`, `-max-messages`, `-max-lines` |
| Gradient and panel | `-gradient`, `-accent-start`, `-accent-end`, `-radius`, `-border-alpha`, `-shadow` |
| New-message animation | `-animation`, `-animation-ms`, `-animation-distance` |

## Build from source

Run `make` from the project root to build everything. To build one helper, use `make overlay` for Native or `bash scripts/build.sh overlay-gpui` for Elegant. See [Building from source](../../docs/building.md#浮层) (Chinese) for dependencies.
