# saola

saola is a local voice dictation system for Linux on Wayland. You push one key, you speak, and clean text comes into the window that has focus. No audio and no text goes to a cloud service.

The name comes from the saola, a rare forest animal of Vietnam and Laos.

## Status

All parts operate every day on one computer (Arch Linux, sway, AMD GPU with Vulkan). `install.sh` installs the system on a second computer, but nobody has done that install yet. If the install fails on your computer, open an issue.

## License

saola is licensed under the PolyForm Noncommercial License 1.0.0. See `LICENSE.md` and `NOTICE`. You can use, change and share saola for a noncommercial purpose. A commercial use needs a separate license from the author.

The models have their own licenses. See `models/README.md`.

## Install

You need these tools: `cargo`, `python3`, `uv`, `ollama`, `curl`, `pw-record` (PipeWire), `sway`, the `gtk-layer-shell` library, and [Handy](https://handy.computer). Start Handy one time before the install, so that it writes its settings file.

Do a dry run first. The dry run shows each step and changes nothing:

```sh
./install.sh --dry-run
```

Then install:

```sh
./install.sh
```

The script downloads the models (about 1.3 GB) and builds the Rust parts. It also installs the user services, sets Handy and adds the keys to sway. A step that is already done is skipped. Each configuration file that the script changes gets a backup with the suffix `.bak-saola-DATE`.

To remove saola, do `./install.sh --uninstall`. This keeps the models, the dictation archive and Handy.

## Keys

| Key | Result |
|---|---|
| `Home` | Dictation with cleanup. Push one time to start and one time to stop. |
| `Shift+Home` | Dictation with no cleanup (the raw text). |
| `Page Up` | Live caption demo. The words show while you speak. It types nothing. |

## How a dictation goes through the system

1. You push the `Home` key. Sway starts `handy-key`, which tells Handy to record.
2. `handy-glow` shows a colored glow at the edges of the screen while Handy records.
3. Handy changes the speech into text with the Parakeet TDT 0.6B v2 model on the GPU.
4. Handy sends the text to `handy-guard` on port 11436. handy-guard applies exact word rules, for example the names of your tools.
5. handy-guard sends the text to a dedicated Ollama server on port 11435. This server keeps the S1-mini model loaded on the GPU. S1-mini adds punctuation and removes filler words.
6. `handy-type` types the result as key presses through a virtual keyboard. It does not use the clipboard.
7. `handy-sweep` archives each dictation and makes a report at set counts. See "The sweep" below.

If Ollama stops or takes more than 8 seconds, handy-guard gives back the raw text. Thus a dictation does not stop because of the cleanup step.

## Models

The models are on the release `models-v1` of this repository, because git does not accept files of more than 100 MB. `scripts/fetch-models.sh` downloads them and makes sure that each SHA-256 value is correct.

| Model | Job | License |
|---|---|---|
| NVIDIA Parakeet TDT 0.6B v2 (GGUF Q8_0) | Speech to text | CC-BY-4.0 |
| "S1-mini" by "Superwhisper" (GGUF Q4_K_M) | Text cleanup | Apache-2.0 with a name term |
| NVIDIA NeMo streaming fast-conformer, 80 ms, int8 | Live captions | CC-BY-4.0 |

`models/README.md` gives the source of each file and the license terms.

## The sweep

handy-sweep copies each new dictation from the Handy history into its own archive. Handy keeps only its last 200 dictations, but the archive keeps all of them.

The sweep does not use a timer. A systemd path unit starts `handy-sweep tick` each time Handy saves a dictation. The tick makes a report when the archive gets to 10, 50, 100, 200, 400, 800 dictations, and so on. After 100, each point is double the point before. Each report covers only the dictations that came after the last report. Thus the first reports come fast, when the most errors are new. Later reports come less frequently and have more data.

To see the next point, do `handy-sweep status`.

### What the sweep can find

The sweep has no ground truth (a correct text that a person wrote). It compares two outputs of the system:

1. The raw text from Parakeet.
2. The text after S1-mini.

The report gives two lists. The first list counts word pairs that the author knows Parakeet confuses, for example "scale" and "skill". The second list gives the words and word pairs that are in the raw text but not in the cleaned text. These are the words that S1-mini removed or changed.

A person reads the report and writes handy-guard rules. The sweep does not know what a word means, and it does not make rules. The cleaned text can also be wrong, so a word on the second list is only a candidate.

## Contents

| Path | Content |
|---|---|
| `install.sh` | The one-command install, dry run and uninstall. |
| `components/handy-type` | Rust. Types text through the Wayland virtual keyboard protocol. Also holds `handy-key` (the key handler) and `handy-live` (the live caption demo). |
| `components/handy-guard` | Rust. A proxy between Handy and Ollama that applies exact word rules. It fails open. |
| `components/handy-glow` | Rust. The glow at the edges of the screen during a recording. |
| `components/handy-sweep` | Python, standard library only. The archive and the count-based reports. |
| `models/` | The model manifest, the license files and the model README. |
| `scripts/fetch-models.sh` | Downloads the models and makes sure that the SHA-256 values are correct. |
| `system/systemd` | User units: the Ollama server, handy-guard, the keep-warm timer and the sweep path unit. |
| `system/ollama` | The Modelfile for S1-mini. |
| `system/bin` | `s1-mini-keepwarm` and `saola-configure-handy` (sets the Handy settings). |
| `system/sway` | The key bindings and the start lines for sway. |

Each component came into this repository with its git history (git subtree). Each component has its own README with more detail.

## Tests

CI (`.github/workflows/ci.yml`) does these tests on each push:

1. `cargo test` for handy-guard, handy-type and handy-glow.
2. The Python tests of handy-sweep and handy-live.
3. shellcheck on the scripts, and a dry run of `install.sh` in an empty home folder.

The end-to-end tests of handy-type start a headless sway and a Ghostty terminal. CI does not do them. To do them on your computer:

```sh
cd components/handy-type && cargo test --release --test e2e -- --ignored --test-threads=1
```

## Prior art

Many open source tools for local dictation on Linux exist. The table gives the closest ones, from a search on 2026-11-22.

| Project | Language | What it does |
|---|---|---|
| Handy | Rust, Tauri | Offline dictation for Windows, macOS and Linux. saola uses it as the speech engine. |
| OpenWhispr | Electron | Local Parakeet or Whisper, optional cloud models, about 11,000 stars. |
| Voxtype | Rust | Push-to-talk on Wayland and X11, nine speech engines, about 1,700 stars. |
| whisrs | Rust | Dictation, read-aloud, voice commands to coding agents and meeting notes, on Sway, Hyprland and others. About 160 stars. |
| hyprwhspr | Python | Dictation on Wayland with local Whisper. |
| FlowClone, SpeakoFlow | Python | Copies of Wispr Flow with a local LLM for cleanup. |

A local dictation app with LLM cleanup is not a new idea. saola does not compete as one more app.

## What saola adds

The other tools do not have these parts:

1. Exact word rules before the cleanup model. In a test of 200 dictations, the fuzzy custom words of Handy made 59 wrong changes. handy-guard makes a change only on an exact phrase.
2. A small cleanup model that stays on the GPU. S1-mini cleans one sentence in about 0.2 seconds when it is loaded.
3. Typing without the clipboard. Terminal apps show the text as typed text, not as a pasted block.
4. A loop that makes the system better. handy-sweep finds the words that the system gets wrong and gives them to a person as candidate rules.
5. Headless tests that operate in a private sway session.

## Privacy and security

No audio and no text goes out of the computer. handy-guard and the Ollama server listen only on 127.0.0.1. handy-guard refuses a request whose Host header is not `localhost` or `127.0.0.1`. It also refuses a request with the headers that a browser adds for a web page (`Origin`, `Sec-Fetch-Site`). The logs hold counts and times, not the dictated text. The saved last dictation and the transcript archive are readable only by their owner (mode 600).

Each model download has a SHA-256 value. A file with an incorrect value is erased.
