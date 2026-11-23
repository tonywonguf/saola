# handy-glow

handy-glow shows a Siri-style glow around the screen edges while [Handy](https://handy.computer) records your voice. The glow is blue, purple, pink and orange. It flows and wobbles around all four edges, and it fades out when the recording stops.

It works on Wayland compositors that support the layer-shell protocol, for example sway.

## How it works

- handy-glow watches PipeWire with `pactl subscribe`. Handy shows up on the microphone as `PipeWire ALSA [handy]`.
- While that stream exists, handy-glow puts a click-through overlay on every monitor. A GPU shader draws the glow.
- When the stream ends, the glow fades out and handy-glow removes the overlays.

## Cost

These numbers come from an AMD Radeon RX 5700 at 1920x1080:

| State | CPU | Memory |
|---|---|---|
| Idle (Handy does not record) | 0% | 4 MB |
| Glow shows | less than 1% of one core | about 70 MB |

handy-glow loads the GPU driver at the first recording only. After that, it keeps the driver loaded, so later recordings start without a delay.

## Requirements

- A Wayland compositor with layer-shell support
- PipeWire with `pactl` (package `libpulse`)
- A GPU with Vulkan or OpenGL drivers
- Rust, to build it

## Install

1. Build it:

   ```sh
   cargo build --release
   ```

2. Copy the program to a folder in your `PATH`:

   ```sh
   install -m 755 target/release/handy-glow ~/.local/bin/handy-glow
   ```

3. Add this line to `~/.config/sway/config`, so that sway starts it at login:

   ```
   exec ~/.local/bin/handy-glow
   ```

To see the glow without a recording, run `handy-glow --demo`. Press `ctrl+c` to stop it.

## Settings

The settings are constants in the source code. Change them, then build again.

| Setting | File | Default |
|---|---|---|
| Glow depth in pixels | `DEPTH` in `src/main.rs` | 60 |
| Fade-in and fade-out time | `FADE_IN`, `FADE_OUT` in `src/main.rs` | 0.25 s, 0.35 s |
| Frames per second | `FRAME` in `src/main.rs` | 30 |
| Colors | `palette` in `src/glow.wgsl` | 5 colors |
| Stream name to watch | `MATCH` in `src/main.rs` | `[handy]` |
