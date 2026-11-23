# Models

saola uses three models. The files are too large for git. They are on the release `models-v1` of this repository. `MANIFEST.tsv` gives the name, the size and the SHA-256 value of each file.

| ID | Model | Job | License |
|---|---|---|---|
| `parakeet-tdt-v2` | NVIDIA Parakeet TDT 0.6B v2, GGUF Q8_0, converted by handy-computer | Changes speech into text in Handy | CC-BY-4.0 |
| `s1-mini` | "S1-mini" by "Superwhisper", GGUF Q4_K_M, not changed | Cleans the text: punctuation, filler words | Apache-2.0 with an added name term |
| `streaming-80ms` | NVIDIA NeMo streaming fast-conformer, ONNX int8 export by sherpa-onnx | Shows words while you speak in `handy-live` | CC-BY-4.0 |

## Download the models

Run this command from the root of the repository:

```sh
scripts/fetch-models.sh
```

The script puts the files in `~/.local/share/saola/models`. It makes sure that the SHA-256 value of each file is correct. If a value is not correct, the script erases the file and stops.

If the release is not available, the script downloads `parakeet-tdt-v2` and `s1-mini` from Hugging Face. The upstream files are the same files, with the same SHA-256 values.

## License terms

The license text and the NOTICE text of each model are in `licenses/`. If you distribute a model again, you must include its files from `licenses/`.

The license of S1-mini has an added term. Each use, distribution or integration of the model must identify it as "S1-mini" by "Superwhisper", with that exact capitalization.
