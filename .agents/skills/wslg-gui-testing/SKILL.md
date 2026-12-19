---
name: wslg-gui-testing
description: Use when you need to actually run, play, or visually debug a native GUI app under WSLg from the terminal — for example grappl's speech bubble, menu, CRT shader, or animations — by sending key presses to the window and inspecting captured pixels instead of guessing from code.
---

# WSLg GUI testing

In this environment the Linux GUI (WSLg) renders into real Windows windows on a shared desktop. You can launch an app, focus its window, send keystrokes with PowerShell, capture only that window to a BMP, and inspect the pixels with Python standard-library code. Do not assume you can view images directly — models may not have vision; convert regions to ASCII/color statistics.

## Workflow

1. Build the binary first (e.g. from `mono/private`: `cargo build -p grappl --bin grappl-native`).
2. Start the app in the background with a log:
    ```sh
    ./target/debug/grappl-native >/tmp/grappl.log 2>&1 &
    ```
3. Write the PowerShell driving/capture logic to a `.ps1` file and run it with `-File`. Do **not** inline complex PowerShell in a shell one-liner: `$` and `$()` quoting gets mangled by the shell/terminal layer. Copy the script to a Windows-accessible path first (e.g. `/mnt/c/Users/<user>/AppData/Local/Temp/`).
4. Wait a few seconds for asset loading, then run the script. It should find the window by title prefix, activate it, send keys, and save a BMP to `C:\Users\<user>\AppData\Local\Temp\shot.bmp`.
5. Copy the BMP back into the repo temp path and inspect it with Python (`struct` only, no PIL/numpy needed). Print pixel-region ASCII art and exact bounding boxes of color masks.
6. Kill the background app (`kill %1` or by recorded PID) and delete any temporary scripts/images from the repo.

### Prefer the Windows binary when the Linux one is flaky

Running the cross-compiled Windows exe directly from WSL is often more reliable than the Linux WSLg binary (no WSLg decoration windows, real Windows input/focus):

```sh
# from mono/private
cargo build -p grappl --bin grappl-native --target x86_64-pc-windows-gnu
(cd target/x86_64-pc-windows-gnu/debug && ./grappl-native.exe >/tmp/grappl-win.log 2>&1 &)
```

It still resolves `CARGO_MANIFEST_DIR`-based assets fine and logs to the redirected file. The window title is still `Grappl`.

### Sending keys reliably

- `System.Windows.Forms.SendKeys` and plain `keybd_event(vk, 0, ...)` are unreliable with winit on the Windows backend (space/enter may land, arrows often don't). Use `keybd_event` with the **scan code** and the **extended flag** for arrow keys: `keybd_event(vk, scan, 0x0001, 0)`, release with `0x0001 | 0x0002`. Hold ~100-150ms between down and up.
    - Left: vk `0x25`, scan `0x4B`, extended
    - Right: vk `0x27`, scan `0x4D`, extended
    - Up: vk `0x26`, scan `0x48`, extended
    - Down: vk `0x28`, scan `0x50`, extended
    - Space: vk `0x20`, scan `0x39`; Enter: vk `0x0D`, scan `0x1C`
    - G: vk `0x47`, scan `0x22`; Z: `0x5A`/`0x2C`; R: `0x52`/`0x13`
- `SetForegroundWindow` can silently fail when another window stole focus. Retry in a loop: check `GetForegroundWindow() == hwnd`, click the window center (via `SetCursorPos` + `mouse_event`) or use the `AttachThreadInput` + ALT-tap trick, then re-check.
- Never pass `$var` through the WSL shell in a compound command (`for f in ...; do cp ...$f...` gets expanded to empty by the shell). Use literal paths or write a `.ps1` file.

Use `scripts/capture.ps1` as a starting point; it handles window lookup, key sending with waits, and window capture. Example:

```sh
cp .agents/skills/wslg-gui-testing/scripts/capture.ps1 /mnt/c/Users/benja/AppData/Local/Temp/capture.ps1
./target/debug/grappl-native >/tmp/grappl.log 2>&1 & sleep 4
powershell.exe -NoProfile -ExecutionPolicy Bypass -File 'C:\Users\benja\AppData\Local\Temp\capture.ps1' \
  -TitlePrefix Grappl -Keys '{ENTER};WAIT:900;{LEFT};WAIT:400;{LEFT};WAIT:400;{LEFT};WAIT:400;{LEFT};WAIT:400;{DOWN};WAIT:400;{DOWN};WAIT:650' \
  -OutFile 'C:\Users\benja\AppData\Local\Temp\shot.bmp'
cp /mnt/c/Users/benja/AppData/Local/Temp/shot.bmp /tmp/shot.bmp
kill %1
```

## WSLg window details

- WSLg exposes the app's main window plus several `sub-surface (archlinux)` windows for decorations. Pick the window whose title starts with the app title (e.g. `Grappl`); its `GetWindowRect` is the client content (for grappl: 960x540).
- The window position changes between launches. Always query `GetWindowRect` before copying from screen.
- Capture with `Graphics.CopyFromScreen` into a `Bitmap`, save as BMP (`ImageFormat.Bmp`) so Python can parse it with just `struct`.
- The captured window rect is ~976x579 for a 960x540 client (8px borders, ~31px title bar). Game world cells are 64 window pixels: pixel = (488 + 64 * grid_x, 301 + 64 * grid_y) for a room centered at grid (0,0), with grid y increasing downward.

## Reading the captured BMP from Python

BMP is usually 32-bit BI_RGB with a 54-byte header; rows are bottom-up unless height is negative. Compute:

```python
off = struct.unpack_from('<I', data, 10)[0]
w, h = struct.unpack_from('<ii', data, 18)
bpp = struct.unpack_from('<H', data, 28)[0]
stride = ((w * bpp + 31) // 32) * 4
def get(x, y):
    row = (h - 1 - y) if h > 0 else y
    i = off + row * stride + x * (bpp // 8)
    return data[i + 2], data[i + 1], data[i]  # R, G, B
```

Useful inspection techniques:

- Count colors with `collections.Counter` to identify known fills (grappl bubble fill is near white 245, CRT world is dark blue with 2-pixel scanline bands).
- Find bounding boxes of masks like `r > 220 and g > 220 and b > 220`.
- Print a zoomed ASCII grid of a region (e.g. 1 char per pixel or per 2 pixels) with thresholds; this makes triangles, arrows, gaps, and clipping visible. Mark text/holes distinctly.
- Remember the game's composite is 480x270 logical scaled 2x into the 960x540 window: `pixel = 2 * logical + (480, 270)`, `logical = (pixel - (480, 270)) / 2`. Pixel art in the world texture is CRT-distorted; overlay bubbles are not.
- Compare multiple captures at different times (e.g. line 1 vs line 2) by diffing masks/bboxes.

## Grappl quick recipe

- Room test sign trigger: start from the menu with Enter, then Left x4 and Down x2; the second Down bumps the sign at grid (-1,-1) from above and triggers speech. Line 1 (`...`) appears ~300-400ms after the bump; line 2 (`Hello there my slime`) starts ~1.2s after line 1 finishes revealing, then types at 30 chars/s. The sign at (2,2) is surrounded by chasm.
- Bubble fill color is `[245,245,245]`; text is black inside it. The arrow uses the same fill color. Screen center is pixel `(480, 270)`; world cell centers are at `(480 + 64*x, 270 + 64*y)` for cell coordinates relative to room center.
- Always remove temporary `.ps1`/`.bmp` files from the repo before finishing; keep user work untouched.
