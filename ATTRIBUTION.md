# Attribution and licences for the Wurda voice pack

The Wurda voice pack ("Free man 2") is a Collection of separately licensed models and public-domain speech features. No models or recordings are committed to this repository; they are downloaded by `scripts/build_voice_pack.py` with pinned versions and SHA-256 checksums.

**This voice is made by a computer. It is not a recording of a real person speaking historical languages. Thorsten Müller has not endorsed this project or this voice.**

## Upstream components (verified at source on 2026-12-29)

| Component | Source | Licence | Where verified |
| --- | --- | --- | --- |
| Kokoro 82M 1.0 (guide voice `em_alex`) | `hexgrad/Kokoro-82M` packaged by `k2-fsa/sherpa-onnx` (`kokoro-multi-lang-v1_0.tar.bz2`) | Apache-2.0 | Hugging Face API `hexgrad/Kokoro-82M` (`license: apache-2.0`); `k2-fsa/sherpa-onnx` `LICENSE` |
| kNN-VC vocoder (`prematch_g_02500000.pt`) and source code | `bshall/knn-vc` release `v0.1` | MIT | `bshall/knn-vc` `LICENSE` (Copyright 2023 MediaLab, Stellenbosch University) |
| WavLM-Large (`WavLM-Large.pt`, first 6 encoder layers exported as `wavlm_enc6.onnx`) | Microsoft UniLM / UniSpeech (`microsoft/unilm`, `microsoft/UniSpeech`, `microsoft/wavlm-large`) | CC BY-SA 3.0 Unported (conservative) | See note below |
| Thorsten-Voice Dataset 2022.10 (speaker reference features `thorsten_pool.bin`) | `https://zenodo.org/records/7265581` (Thorsten Müller and Dominik Kreutz) | CC0 1.0 Universal | Zenodo API record `7265581` (`license.id: cc-zero`) |

## WavLM-Large licence note

There is an upstream ambiguity in Microsoft's published licence files for `WavLM-Large.pt`:

- `microsoft/unilm/wavlm/README.md` points to the repository root `LICENSE` (**MIT License**, Copyright Microsoft Corporation).
- Hugging Face `microsoft/wavlm-large/README.md` points to `https://github.com/microsoft/UniSpeech/blob/main/LICENSE` (**Creative Commons Attribution-ShareAlike 3.0 Unported**).
- `microsoft/unilm` issue #1757 asks Microsoft to clarify which licence governs the pretrained weights; it is still open as of 2026-12-29.

Because CC BY-SA 3.0 Unported permits commercial and non-commercial redistribution of adaptations with attribution and share-alike, this voice pack treats `wavlm_enc6.onnx` conservatively as an **Adaptation under CC BY-SA 3.0 Unported**:

- Modification notice: `wavlm_enc6.onnx` is truncated to the first 6 transformer encoder layers of Microsoft `WavLM-Large.pt` and exported to ONNX (and, if selected, quantized).
- `wavlm_enc6.onnx` stays under **CC BY-SA 3.0 Unported** (`https://creativecommons.org/licenses/by-sa/3.0/`).
- The remaining files (`kokoro_d.onnx`, `em_alex.bin`, `hifigan_vocoder.onnx`, `thorsten_pool.bin`) are independent components bundled alongside it as a **Collection**, each under its own upstream licence above.
- The `wurda-voice` Rust source code remains **MPL-2.0**.

If the maintainer requires a strictly permissive-only pack without CC BY-SA 3.0 on the WavLM encoder weights, wait for Microsoft's response on `microsoft/unilm#1757` before publishing `wavlm_enc6.onnx`.

## Speaker reference selection

The Thorsten-Voice 2022.10 reference pool is built deterministically from the 12,449 WAV files in `ThorstenVoice-Dataset_2022.10.zip`:

1. Sort all WAV filenames alphabetically.
2. Shuffle with Python `random.Random(2)`.
3. Keep the first 200 files as `000.wav` to `199.wav`.
4. Read in that order, resample to 16 kHz, trim silence, normalize peak to 0.8, extract WavLM layer-6 features, and stop once total trimmed speech exceeds 420 seconds.

## Citations

- Chen et al. (2021), *WavLM: Large-Scale Self-Supervised Pre-Training for Full Stack Speech Processing*, arXiv:2110.13900.
- Baas, van Niekerk, and Kamper (2023), *Voice Conversion With Just Nearest Neighbors*, Interspeech 2023 (`bshall/knn-vc`).
- Müller and Kreutz (2022), *Thorsten-Voice Dataset 2022.10*, DOI:10.5281/zenodo.7265581.
- `hexgrad/Kokoro-82M` and `k2-fsa/sherpa-onnx` contributors.
