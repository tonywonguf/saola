# handy-live

handy-live is a live caption demo for Handy dictation. It shows each word in a bubble while you speak. When you stop, it cleans the text with S1-mini and shows an animation from the raw text to the clean text. It types nothing.

## How it works

The demo has three parts:

1. The speech worker (`handy_live/asr.py`). It runs a streaming speech model from sherpa-onnx on the CPU. A streaming model gives new text while the audio comes in. The worker writes one JSON line each time the text changes.
2. The window (`handy_live/app.py`). It is a GTK layer-shell surface on the overlay layer. It never takes the keyboard focus, and clicks go through it. It records the microphone with `pw-record` and passes the audio to the worker.
3. The page (`handy_live/ui.html`). It shows the words, the sound level, and the cleanup animation. The bubble starts small and grows with the text.

The model is `sherpa-onnx-nemo-streaming-fast-conformer-transducer-en-80ms-int8` (132 MB). On 30 Handy recordings, it used 7.7 ms of compute for each 40 ms piece of audio. A word shows about 0.1 s after you say it.

The cleanup animation uses a word diff (`handy_live/cleanup.py`). Removed words turn red and close. Changed words turn yellow and change to their new form. Added words turn green and open.

## Install

1. Download the model to `~/.local/share/handy-live/models`. It is in the `asr-models` release of `k2-fsa/sherpa-onnx`.
2. Run `./install.sh`. It copies the app to `~/.local/share/handy-live/app` and writes the command `~/.local/bin/handy-live`.
3. Bind a key in sway: `bindsym --no-repeat Prior exec ~/.local/bin/handy-live`.

The system Python must have the GTK 3, WebKit2 4.1 and GtkLayerShell bindings. By default, S1-mini must run in Ollama on port 11434. If S1-mini does not answer, the demo shows the raw text.

To change a setting, write it in `~/.config/handy-live/env`, one `export NAME=value` line for each setting. The command `handy-live` reads this file before each start. For example, to send the cleanup to another endpoint:

```sh
export HANDY_LIVE_CLEANUP_URL=http://127.0.0.1:11436/v1/chat/completions
```

## Use

Press the key to start. Press it again to stop. The cleanup animation then runs, and the window closes 9 seconds later. A press after the animation closes the window at once.

## Tests

```sh
.venv/bin/python -m pytest tests     # diff, audio level, and speech worker tests
.venv/bin/python bench.py 30         # speed and word difference on Handy recordings
```
