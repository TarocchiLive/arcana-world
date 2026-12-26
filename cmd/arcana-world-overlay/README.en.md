# Arcana World Overlay

[中文](README.md) · **English**

The desktop overlay shows room status and live chat in a fixed area of the screen. It is translucent, never takes focus, and lets mouse input pass through. It can also run on its own to show notices, a clock, or text from another program.

[Back to Arcana World](../../README.en.md)

## Two overlays

| Overlay | Highlights |
| --- | --- |
| Native overlay | Simple text display with adjustable font, colors, outline, and opacity |
| Elegant overlay | Adds message entrance animations, gradients, rounded corners, and shadows, with finer layout and motion settings; can hide when no new messages arrive |

Both overlays share content, position, size, fonts, colors, and display selection. Switching to the native overlay preserves the Elegant overlay's extra layout and motion settings.

## Supported platforms

| Platform | Native overlay | Elegant overlay |
| --- | --- | --- |
| macOS (Apple silicon) | Supported | Supported |
| Windows x64 (10 1803 or later) | Supported | Supported |
| Windows ARM64 (10 1803 or later) | Supported | Not supported |
| Linux Wayland (KDE Plasma, niri, and other layer-shell desktops) | Supported | Supported |
| GNOME Wayland | Not supported | Requires an extension; see [GNOME Elegant overlay](../../docs/gnome-overlay.md) (Chinese) |
| Linux X11 | Not supported | Not supported |

On macOS the overlay appears on every desktop space and needs no Accessibility or Screen Recording permission. No platform guarantees visibility over lock screens, secure system surfaces, or exclusive fullscreen games.

## Turn on the overlay

Extract the full archive and keep `libexec/` next to the main program. The overlay appears on the computer running Arcana World and closes when the main program exits.

- **Native window (`--gui`):** Under Outputs → Position & size, choose an overlay style and content mode. Click Choose displays, select the monitors, then click Apply. Pick events under Overlay events and turn on Desktop overlay.
- **Terminal (`--tui`):** Press `3` to open Danmaku overlay, choose an Overlay style, and turn on Overlay. Use Select overlay displays to pick monitors and `r` to refresh the list. Choose what to show under Select events.

Both interfaces support multiple displays. Selecting none hides the overlay. When a selected display disconnects, its overlay does not move to another screen and returns when the display reconnects.

`--overlay` or `--overlay=false` overrides the saved switch for this launch without changing it. The GUI locks the switch when you use either option. Restart without the option to toggle it in the window.

### Content

Choose Live danmaku, Room status, or Status and danmaku. In the terminal, find Content mode under Overlay content and appearance. Turning off chat listening clears the messages but can still leave the room status visible.

In the terminal, messages come from the main chat list. The GUI reads recent events for the current room independently, so pausing the list does not pause the overlay. Both use the chat limit, up to 100 messages. The panel gives priority to the newest messages that fit. The Elegant overlay also applies its Visible messages limit.

Overlay and speech events are selected separately. [Global block words](../../docs/blocklist.md) apply to both. To change the wording, edit `templates/overlay.en.yaml` or `templates/overlay.zh-CN.yaml` in the data directory and restart. For examples, see Customize overlay and TTS formats in terminal help.

### Appearance

- With the overlay on, use Sample preview to check its appearance without signing in or waiting for messages. Samples are not saved to history or read aloud. Turn off preview or leave the page to restore actual content.
- In the GUI, use Outputs to adjust position, size, padding, typography, and colors. In the terminal, use Overlay content and appearance. Valid input previews live; `Enter` saves, `Esc` reverts, and `↑` / `↓` step through numeric values.
- The Elegant overlay adds layout and motion controls. With Hide when no new messages on, the panel fades out after the text stays unchanged for the set time and fades back in when it changes.
- On macOS or Windows, enable Show in Dock or Show in taskbar for the Elegant overlay to help OBS find it. Capture still depends on system permissions and the capture method.

Restoring the default appearance resets position, size, displays, fonts, and other appearance settings. It keeps the overlay style, content mode, and on/off switch.

### Overlay not visible

- See Settings → Activity (GUI) or Logs (terminal). Run `arcana-world --doctor --overlay` to check the selected helper's path and desktop environment without starting the overlay. After fixing the problem, switch the overlay off and back on.
- Check the selected displays, that chat listening is on, that the events are selected, and that block words are not hiding the messages.
- With automatic hiding on, the panel hides while there are no new messages.

## Standalone use

Overlay helpers are in the release package's `libexec` directory, or `bin/libexec` for local builds. Windows helpers add `.exe`.

| Overlay | Helper |
| --- | --- |
| Native overlay | `libexec/arcana-world-overlay-native` |
| Elegant overlay (Linux, Windows) | `libexec/arcana-world-overlay-qt` |
| Elegant overlay (macOS) | `libexec/Arcana World Elegant Overlay.app/Contents/MacOS/arcana-world-overlay-qt` |

Press `Ctrl+C` in the terminal to close, or add `-duration 30s` to close after 30 seconds. `-help` lists every option and its range. Options in this section do not apply when the main program manages the overlay.

### Position and appearance

```sh
./libexec/arcana-world-overlay-native -text 'Welcome to the stream' -anchor bottom-left -x 24 -y 24 -width 480 -height 200 -padding 20 -font-size 28 -background-alpha 0.25
```

| Option | Purpose |
| --- | --- |
| `-text` | Text to display |
| `-anchor` | Screen anchor; see below |
| `-x`, `-y` | Offsets; positive values move inward from an edge, or right/down when centered |
| `-width`, `-height` | Width and height |
| `-padding` | Padding; one value for all sides, or four values for top, right, bottom, left |
| `-font` | Font family; system default if omitted |
| `-font-size`, `-font-weight` | Font size; weight 100–900 |
| `-italic` | Italic text |
| `-outline=false` | Disable the text outline |
| `-text-alpha`, `-background-alpha` | Text and background opacity, 0–1; a background of 0 shows text only |

| Left | Center | Right |
| --- | --- | --- |
| `top-left` | `top` | `top-right` |
| `left` | `center` | `right` |
| `bottom-left` | `bottom` | `bottom-right` |

By default the overlay sits on the left edge, vertically centered, at 420 × 180 with font size 16. Position, size, padding, and font size use logical units that follow display scaling.

Text is top-aligned and wraps. On overflow, complete messages at the end take priority; messages are separated by newlines. Text updates never move or resize the overlay.

### Live text

```sh
# Clock updated every second
./libexec/arcana-world-overlay-native -text 'Current time' -clock
# Each line read replaces all text; the last line stays after input ends
printf '%s\n' 'New notice' | ./libexec/arcana-world-overlay-native -stdin
# Loop sample chat messages
./libexec/arcana-world-overlay-native -demo
```

Use only one of `-clock`, `-stdin`, and `-demo`. Each `-stdin` line can be up to 1 MiB.

### Displays

- `-list-displays`: print display IDs and names as JSON.
- `-displays '["ID1","ID2"]'`: show the same content on several displays.
- `-display` or `-output`: select one display. On macOS use `-display <ID>`; on Windows use `-display 2` (the second display) or `-output <device name>`; on Linux use `-output <output name>`, such as `DP-1`.

`-displays '[]'` hides the overlay on all displays. `-displays` cannot be combined with `-display` or `-output`.

### Elegant overlay options

These options work only with Elegant overlay:

| Option | Purpose |
| --- | --- |
| `-unlocked` | Allow dragging the overlay |
| `-reduced-motion` | Disable motion |
| `-idle-hide`, `-idle-seconds` | Hide when no new messages arrive, and the delay in seconds |
| `-show-in-taskbar` | Show in the macOS Dock or Windows taskbar |
| `-align`, `-history-scale`, `-latest-scale`, `-line-spacing`, `-message-spacing`, `-history-alpha`, `-max-messages`, `-max-lines` | Layout |
| `-gradient`, `-accent-start`, `-accent-end`, `-radius`, `-border-alpha`, `-shadow` | Gradient and panel |
| `-animation`, `-animation-ms`, `-animation-distance` | New-message animation |

## Build from source

From the project root:

```sh
make overlay      # Native overlay
make overlay-qt   # Elegant overlay
make desktop      # Full version: native GUI, both overlays, and speech helper
```

`make desktop-native` builds the main executable with the native GUI, the native overlay, and the speech helper, without the Elegant overlay. Dependencies and Qt setup are covered in [Building from source](../../docs/building.md#浮层) (Chinese).
