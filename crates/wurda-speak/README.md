# wurda-speak

Offline speech synthesis from phonetic spelling (IPA) to mono 16 kHz audio samples and 16-bit PCM WAV output using Kokoro 82M 1.0 (`em_alex`) and kNN-VC (`thor5`).

Build offline with an existing ONNX Runtime static library by setting `ORT_LIB_PATH`, which overrides `download-binaries`. Distribute ONNX Runtime's MIT and third-party notices alongside prebuilt binaries that link it.
