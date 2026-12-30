# Attribution and licences for the Wurda voice pack

The Wurda voice pack ("Free man 2") bundles separately licensed models and WavLM-encoded features of public-domain speech recordings. No models or recordings are committed to this repository; they are downloaded by `scripts/build_voice_pack.py` with pinned versions and SHA-256 checksums. Every built pack includes this file and the four full licence texts in the pack root (`ATTRIBUTION.md`, `Apache-2.0.txt`, `MIT-knn-vc.txt`, `CC-BY-SA-3.0.txt`, and `CC0-1.0.txt`), listed with sizes and SHA-256 checksums in `manifest.json` using flat paths.

**This voice is made by a computer. It is not a recording of a real person speaking historical languages. Thorsten Müller has not endorsed this project or this voice, and this voice must not be used to impersonate him.**

## Upstream components (verified at source on 2026-12-29)

| Component | Work title & source | Copyright | Licence (SPDX) | Full text |
| --- | --- | --- | --- | --- |
| Kokoro 82M 1.0 (`kokoro_d.onnx`, `kokoro_tokens.txt`, guide voice `em_alex.bin`) | *Kokoro-82M* (`https://huggingface.co/hexgrad/Kokoro-82M`), packaged by *sherpa-onnx* (`kokoro-multi-lang-v1_0.tar.bz2`) | Copyright hexgrad; packaging Copyright k2-fsa / sherpa-onnx authors | `Apache-2.0` | `Apache-2.0.txt` |
| kNN-VC vocoder (`hifigan_vocoder.onnx` from `prematch_g_02500000.pt`) and source code | *bshall/knn-vc* at commit `c616845c4e309e24d5927f15adbdf277a3d65358` (vocoder weight from release `v0.1`) | Copyright 2023 MediaLab, Stellenbosch University | `MIT` | `MIT-knn-vc.txt` |
| WavLM-Large (`wavlm_enc6.onnx`, first 6 encoder layers of `WavLM-Large.pt`) | *WavLM-Large* (`https://huggingface.co/microsoft/wavlm-large`, `https://github.com/microsoft/unilm/tree/master/wavlm`) | Copyright Microsoft Corporation | `CC-BY-SA-3.0` (project's chosen conservative treatment) | `CC-BY-SA-3.0.txt` |
| Thorsten-Voice Dataset 2022.10 (`thorsten_pool.bin`, WavLM layer-6 feature frames of trimmed clips) | *Thorsten-Voice Dataset 2022.10* (`https://zenodo.org/records/7265581`) | Thorsten Müller and Dominik Kreutz (CC0 waiver; personality rights remain under CC0 §4a) | `CC0-1.0` source recordings; output of `CC-BY-SA-3.0` encoder | `CC0-1.0.txt` and `CC-BY-SA-3.0.txt` |

### Kokoro-82M training audio credits

As requested by the *Kokoro-82M* model card, the underlying English/multilingual training datasets credited there include:
- Koniwa `tnc` corpus (CC BY 3.0)
- SIWIS French Speech Synthesis Database (CC BY 4.0)

### Modification notices

- **`kokoro_d.onnx` (Apache-2.0 §4(b)):** Derived from `kokoro-multi-lang-v1_0/model.onnx`. Two modifications were made by `scripts/build_voice_pack.py`:
  1. The duration tensor output (`/Clip_output_0` or its upstream `Round` node) is exposed as an additional graph output for word-boundary slicing.
  2. Upstream `RandomUniformLike` and `RandomNormalLike` nodes in the neural source filter are replaced with fixed-seed deterministic constant tables so synthesis is bit-identical across runs and call order.
- **`wavlm_enc6.onnx` (CC-BY-SA-3.0 §4(c)):** Derived from Microsoft *WavLM-Large* (`WavLM-Large.pt`, `https://huggingface.co/microsoft/wavlm-large`). Truncated to the first 6 transformer encoder layers and exported to ONNX.
- **`thorsten_pool.bin`:** Contains WavLM layer-6 feature frames extracted by `wavlm_enc6.onnx` from trimmed clips of *Thorsten-Voice Dataset 2022.10* (`CC0-1.0`). Because these features are outputs of `wavlm_enc6.onnx` (and the kNN-VC HiFi-GAN vocoder was trained on WavLM features), this file is documented as derived from both the `CC0-1.0` recordings and the `CC-BY-SA-3.0` encoder.

## WavLM-Large licence note

There is an upstream ambiguity in Microsoft's published licence files for `WavLM-Large.pt`:

- `microsoft/unilm/wavlm/README.md` points to the repository root `LICENSE` (MIT License, Copyright Microsoft Corporation).
- Hugging Face `microsoft/wavlm-large/README.md` points to `https://github.com/microsoft/UniSpeech/blob/main/LICENSE` (Creative Commons Attribution-ShareAlike 3.0 Unported).
- `microsoft/unilm` issue #1757 asks Microsoft to clarify which licence governs the pretrained weights; it is still open as of 2026-12-29.

Under the maintainer's decision of 2026-12-29, this project chooses to treat `wavlm_enc6.onnx` conservatively under **CC-BY-SA-3.0** (`https://creativecommons.org/licenses/by-sa/3.0/`) as its own file with its own licence text in `CC-BY-SA-3.0.txt` (in this repository under `LICENSES/CC-BY-SA-3.0.txt`). The `wurda-voice` Rust source code remains **MPL-2.0**.

## Speaker reference selection

The Thorsten-Voice 2022.10 reference pool is built deterministically from the WAV files in `ThorstenVoice-Dataset_2022.10.zip` (count recorded dynamically in `manifest.json` under `pool.zip_wav_count`):

1. Sort all WAV filenames alphabetically.
2. Shuffle with Python `random.Random(2)`.
3. Keep the first 200 files as `000.wav` to `199.wav`.
4. Read in that order, resample to 16 kHz, trim silence, normalize peak to 0.8, extract WavLM layer-6 features, and stop once total trimmed speech exceeds 420 seconds.

## Citations

- Chen et al. (2021), *WavLM: Large-Scale Self-Supervised Pre-Training for Full Stack Speech Processing*, arXiv:2110.13900.
- Baas, van Niekerk, and Kamper (2023), *Voice Conversion With Just Nearest Neighbors*, Interspeech 2023 (`bshall/knn-vc`).
- Müller and Kreutz (2022), *Thorsten-Voice Dataset 2022.10*, DOI:10.5281/zenodo.7265581.
- `hexgrad/Kokoro-82M` and `k2-fsa/sherpa-onnx` contributors.
