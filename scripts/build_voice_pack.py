#!/usr/bin/env python3
"""Build the Wurda "Free man 2" offline voice pack from pinned upstream sources.

No models or recordings are committed to the repository. This script:
1. Downloads pinned upstream archives and verifies SHA-256 checksums.
2. Exports Kokoro (with durations output), single-voice em_alex embedding,
   6-layer WavLM encoder ONNX, HiFi-GAN vocoder ONNX, and Thorsten-Voice
   layer-6 reference features.
3. Verifies ONNX outputs against PyTorch on a Thorsten-Voice clip (never
   uses historical dictionary words).
4. Trials float16 and dynamic int8 reduced-precision variants and measures
   sizes and numerical diffs against fp32.
5. Writes manifest.json (sizes, SHA-256 checksums, per-file licence) and
   copies ATTRIBUTION.md into the output directory.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import random
import shutil
import subprocess
import sys
import tarfile
import urllib.request
import zipfile

import numpy as np
import onnx
import onnxruntime as ort
import soundfile as sf
import soxr
import torch

VOICE_ID = "free-man-2"
PACK_VERSION = "2026.12.1"

KOKORO_URL = "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/kokoro-multi-lang-v1_0.tar.bz2"
KOKORO_SHA256 = "554078e536e7f426be00f3bda601307dbc26b3baa3607af962abe61fe167c25c"
KOKORO_VOICES = [
    "af_alloy", "af_aoede", "af_bella", "af_heart", "af_jessica", "af_kore",
    "af_nicole", "af_nova", "af_river", "af_sarah", "af_sky", "am_adam",
    "am_echo", "am_eric", "am_fenrir", "am_liam", "am_michael", "am_onyx",
    "am_puck", "am_santa", "bf_alice", "bf_emma", "bf_isabella", "bf_lily",
    "bm_daniel", "bm_fable", "bm_george", "bm_lewis", "ef_dora", "em_alex",
    "ff_siwis", "hf_alpha", "hf_beta", "hm_omega", "hm_psi", "if_sara",
    "im_nicola",
]

KNNVC_COMMIT = "c616845c4e309e24d5927f15adbdf277a3d65358"
KNNVC_SRC_URL = f"https://github.com/bshall/knn-vc/archive/{KNNVC_COMMIT}.tar.gz"
KNNVC_SRC_SHA256 = "0b71d050020e373c16a56d6f25425d8865777477bfc4aa17ff4f6a443e0a0f99"

WAVLM_URL = "https://github.com/bshall/knn-vc/releases/download/v0.1/WavLM-Large.pt"
WAVLM_SHA256 = "6fb4b3c3e6aa567f0a997b30855859cb81528ee8078802af439f7b2da0bf100f"

VOCODER_URL = "https://github.com/bshall/knn-vc/releases/download/v0.1/prematch_g_02500000.pt"
VOCODER_SHA256 = "f924c7632c6eaf99004386d62293e124419e33582573552a6ae976eb88ed2dd5"

THORSTEN_URL = "https://zenodo.org/records/7265581/files/ThorstenVoice-Dataset_2022.10.zip?download=1"
THORSTEN_SHA256 = "8c044f8a487b67699e37e7a2d3838533e2e2b675ba34d40d372c23b4f5f2c93f"


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        while chunk := f.read(1024 * 1024):
            h.update(chunk)
    return h.hexdigest()


def download_verified(url: str, dest: Path, expected_sha256: str | None) -> str:
    dest.parent.mkdir(parents=True, exist_ok=True)
    if not dest.is_file():
        print(f"Downloading {url} -> {dest}", flush=True)
        tmp = dest.with_suffix(dest.suffix + ".part")
        with urllib.request.urlopen(url) as resp, tmp.open("wb") as out:
            shutil.copyfileobj(resp, out, length=1024 * 1024)
        tmp.rename(dest)
    actual = sha256_file(dest)
    if expected_sha256 is not None and actual != expected_sha256:
        raise RuntimeError(f"SHA-256 mismatch for {dest}: got {actual}, expected {expected_sha256}")
    print(f"Verified {dest.name}: {dest.stat().st_size} bytes, sha256={actual}", flush=True)
    return actual


def trim_silence(x: np.ndarray) -> np.ndarray:
    energy = np.sqrt(np.convolve(x ** 2, np.ones(800) / 800.0, mode="same"))
    keep = np.where(energy > 0.03 * float(energy.max()))[0]
    if keep.size == 0:
        return x
    return x[max(0, int(keep[0]) - 1600): int(keep[-1]) + 1600]


def cosine_sim(a: np.ndarray, b: np.ndarray) -> float:
    af = a.astype(np.float64).ravel()
    bf = b.astype(np.float64).ravel()
    denom = float(np.linalg.norm(af) * np.linalg.norm(bf))
    return float(np.dot(af, bf) / denom) if denom > 0 else 0.0


def measure_diff(ref: np.ndarray, cand: np.ndarray) -> dict[str, float]:
    diff = np.abs(ref.astype(np.float64) - cand.astype(np.float64))
    rmse = float(np.sqrt(np.mean(diff ** 2)))
    return {
        "max_abs_diff": float(diff.max()),
        "ref_max_abs": float(np.abs(ref).max()),
        "rmse": rmse,
        "cosine_sim": cosine_sim(ref, cand),
    }


def export_kokoro(tar_path: Path, work_dir: Path, fp32_dir: Path) -> tuple[Path, Path, Path]:
    kok_dir = work_dir / "kokoro"
    if not kok_dir.is_dir():
        kok_dir.mkdir(parents=True, exist_ok=True)
        print("Extracting Kokoro archive...", flush=True)
        with tarfile.open(tar_path, "r:bz2") as tf:
            tf.extractall(kok_dir, filter="data")
    roots = list(kok_dir.glob("*/model.onnx"))
    if not roots:
        raise RuntimeError(f"model.onnx not found under {kok_dir}")
    src_dir = roots[0].parent

    # Expose duration output as described in build-kit/k3.py.
    kok_onnx_out = fp32_dir / "kokoro_d.onnx"
    if not kok_onnx_out.is_file():
        m = onnx.load(str(src_dir / "model.onnx"))
        rounds = [n for n in m.graph.node if n.op_type == "Round"]
        clips = [n for n in m.graph.node if n.op_type == "Clip"]
        if not rounds:
            raise RuntimeError("Round node not found in Kokoro graph")
        r = rounds[0]
        cl = [n for n in clips if r.output[0] in n.input]
        dur_out = (cl[0] if cl else r).output[0]
        m.graph.output.append(onnx.helper.make_empty_tensor_value_info(dur_out))
        onnx.save(m, str(kok_onnx_out))
        print(f"Saved {kok_onnx_out.name} (duration output: {dur_out})", flush=True)

    tokens_out = fp32_dir / "kokoro_tokens.txt"
    shutil.copy2(src_dir / "tokens.txt", tokens_out)

    # Extract only the em_alex voice embedding (shape [510, 256], float32).
    voices = np.fromfile(src_dir / "voices.bin", dtype=np.float32).reshape(-1, 510, 256)
    alex_idx = KOKORO_VOICES.index("em_alex")
    alex_out = fp32_dir / "em_alex.bin"
    voices[alex_idx].tofile(alex_out)
    print(f"Saved {alex_out.name} (index {alex_idx}, {alex_out.stat().st_size} bytes)", flush=True)
    return kok_onnx_out, tokens_out, alex_out


def extract_thorsten_wavs(zip_path: Path, work_dir: Path) -> list[Path]:
    thor_dir = work_dir / "thorsten_200"
    if thor_dir.is_dir() and len(list(thor_dir.glob("*.wav"))) == 200:
        return sorted(thor_dir.glob("*.wav"))
    thor_dir.mkdir(parents=True, exist_ok=True)
    print("Selecting 200 Thorsten-Voice 2022.10 WAVs (seed=2)...", flush=True)
    with zipfile.ZipFile(zip_path) as zf:
        wav_names = sorted(n for n in zf.namelist() if n.lower().endswith(".wav") and "__MACOSX" not in n)
        print(f"Thorsten zip contains {len(wav_names)} WAV entries", flush=True)
        rng = random.Random(2)
        rng.shuffle(wav_names)
        picked = wav_names[:200]
        for idx, member in enumerate(picked):
            out = thor_dir / f"{idx:03d}.wav"
            with zf.open(member) as src, out.open("wb") as dst:
                shutil.copyfileobj(src, dst)
    return sorted(thor_dir.glob("*.wav"))


def main() -> int:
    parser = argparse.ArgumentParser(description="Build the Wurda Free man 2 voice pack.")
    parser.add_argument("--cache-dir", type=Path, default=Path("/Users/an/Code/wurda/.cache/voices/dl"))
    parser.add_argument("--out-dir", type=Path, default=Path("/Users/an/Code/wurda/.cache/voices/pack-out"))
    parser.add_argument("--skip-quant", action="store_true")
    args = parser.parse_args()

    cache_dir: Path = args.cache_dir
    out_dir: Path = args.out_dir
    fp32_dir = out_dir / "fp32"
    quant_dir = out_dir / "quant"
    work_dir = cache_dir / "work"
    fp32_dir.mkdir(parents=True, exist_ok=True)
    quant_dir.mkdir(parents=True, exist_ok=True)
    work_dir.mkdir(parents=True, exist_ok=True)

    torch.set_num_threads(4)
    torch.set_grad_enabled(False)

    # 1. Download and verify pinned sources.
    kok_tar = cache_dir / "kokoro-multi-lang-v1_0.tar.bz2"
    kok_sha = download_verified(KOKORO_URL, kok_tar, KOKORO_SHA256)

    knnvc_tar = cache_dir / f"knn-vc-{KNNVC_COMMIT[:12]}.tar.gz"
    knnvc_sha = download_verified(KNNVC_SRC_URL, knnvc_tar, KNNVC_SRC_SHA256)

    wavlm_pt = cache_dir / "WavLM-Large.pt"
    download_verified(WAVLM_URL, wavlm_pt, WAVLM_SHA256)

    voc_pt = cache_dir / "prematch_g_02500000.pt"
    download_verified(VOCODER_URL, voc_pt, VOCODER_SHA256)

    thor_zip = cache_dir / "ThorstenVoice-Dataset_2022.10.zip"
    download_verified(THORSTEN_URL, thor_zip, THORSTEN_SHA256)

    # 2. Extract Kokoro assets and Thorsten 200-clip subset.
    kok_onnx, tokens_txt, alex_bin = export_kokoro(kok_tar, work_dir, fp32_dir)
    thor_wavs = extract_thorsten_wavs(thor_zip, work_dir)

    # 3. Extract kNN-VC source and import WavLM / HiFi-GAN.
    knnvc_src_root = work_dir / f"knn-vc-{KNNVC_COMMIT}"
    if not knnvc_src_root.is_dir():
        with tarfile.open(knnvc_tar, "r:gz") as tf:
            tf.extractall(work_dir, filter="data")
    sys.path.insert(0, str(knnvc_src_root))
    from wavlm.WavLM import WavLM, WavLMConfig  # noqa: E402
    from hifigan.models import Generator  # noqa: E402
    from hifigan.utils import AttrDict  # noqa: E402

    ckpt = torch.load(wavlm_pt, map_location="cpu", weights_only=True)
    wavlm = WavLM(WavLMConfig(ckpt["cfg"]))
    wavlm.load_state_dict(ckpt["model"])
    wavlm.eval()
    del ckpt
    wavlm.encoder.layers = wavlm.encoder.layers[:6]

    class WavLMEnc6(torch.nn.Module):
        def __init__(self, model: torch.nn.Module) -> None:
            super().__init__()
            self.w = model

        def forward(self, x: torch.Tensor) -> torch.Tensor:
            return self.w.extract_features(x, output_layer=6, ret_layer_results=False)[0]

    enc = WavLMEnc6(wavlm).eval()

    hcfg = AttrDict(json.loads((knnvc_src_root / "hifigan" / "config_v1_wavlm.json").read_text(encoding="utf-8")))
    voc = Generator(hcfg)
    voc.load_state_dict(torch.load(voc_pt, map_location="cpu", weights_only=True)["generator"])
    voc.eval()
    voc.remove_weight_norm()

    # Load one Thorsten clip for ONNX export verification (no historical words).
    test_x, test_sr = sf.read(thor_wavs[0])
    test_x = trim_silence(soxr.resample(test_x, test_sr, 16000)).astype(np.float32)
    test_x = (test_x / max(float(np.abs(test_x).max()), 1e-6) * 0.8).astype(np.float32)
    test_tensor = torch.tensor(test_x, dtype=torch.float32)[None]
    ref_feat = enc(test_tensor)
    ref_wav = voc(ref_feat)

    # 4. Export WavLM 6-layer encoder and HiFi-GAN vocoder to ONNX (opset 17).
    enc_onnx = fp32_dir / "wavlm_enc6.onnx"
    if not enc_onnx.is_file():
        print("Exporting wavlm_enc6.onnx...", flush=True)
        torch.onnx.export(
            enc,
            (test_tensor,),
            str(enc_onnx),
            input_names=["x"],
            output_names=["y"],
            dynamic_axes={"x": {1: "n"}},
            opset_version=17,
            dynamo=False,
        )

    voc_onnx = fp32_dir / "hifigan_vocoder.onnx"
    if not voc_onnx.is_file():
        print("Exporting hifigan_vocoder.onnx...", flush=True)
        torch.onnx.export(
            voc,
            (ref_feat,),
            str(voc_onnx),
            input_names=["x"],
            output_names=["y"],
            dynamic_axes={"x": {0: "b", 1: "t"}},
            opset_version=17,
            dynamo=False,
        )

    enc_sess = ort.InferenceSession(str(enc_onnx))
    voc_sess = ort.InferenceSession(str(voc_onnx))
    enc_ort_y = enc_sess.run(None, {"x": test_tensor.numpy()})[0]
    voc_ort_y = voc_sess.run(None, {"x": ref_feat.numpy()})[0]
    enc_diff = measure_diff(ref_feat.numpy(), enc_ort_y)
    voc_diff = measure_diff(ref_wav.numpy(), voc_ort_y)
    print(f"ONNX vs PyTorch encoder: {enc_diff}", flush=True)
    print(f"ONNX vs PyTorch vocoder: {voc_diff}", flush=True)

    # 5. Extract Thorsten-Voice reference feature pool (>420 s of trimmed 16 kHz speech).
    pool_bin = fp32_dir / "thorsten_pool.bin"
    pool_meta_path = work_dir / "thorsten_pool_meta.json"
    if not pool_bin.is_file() or not pool_meta_path.is_file():
        print("Building thorsten_pool.bin (>420s trimmed speech)...", flush=True)
        feats: list[np.ndarray] = []
        total_secs = 0.0
        used_clips = 0
        for wp in thor_wavs:
            x, sr = sf.read(wp)
            x = trim_silence(soxr.resample(x, sr, 16000)).astype(np.float32)
            peak = float(np.abs(x).max())
            if peak > 0:
                x = (x / peak * 0.8).astype(np.float32)
            y = enc_sess.run(None, {"x": x[None]})[0][0].astype(np.float32)
            feats.append(y)
            total_secs += len(x) / 16000.0
            used_clips += 1
            if total_secs > 420.0:
                break
        pool = np.concatenate(feats, axis=0).astype(np.float32)
        pool.tofile(pool_bin)
        pool_meta = {
            "rows": int(pool.shape[0]),
            "cols": int(pool.shape[1]),
            "dtype": "float32",
            "total_seconds": round(total_secs, 3),
            "clips_used": used_clips,
        }
        pool_meta_path.write_text(json.dumps(pool_meta, indent=2) + "\n", encoding="utf-8")
        print(f"Saved {pool_bin.name}: shape={pool.shape}, secs={total_secs:.2f}, clips={used_clips}", flush=True)
    else:
        pool_meta = json.loads(pool_meta_path.read_text(encoding="utf-8"))
        pool = np.fromfile(pool_bin, dtype=np.float32).reshape(pool_meta["rows"], pool_meta["cols"])

    # 6. Quantization / half-precision trial.
    quant_report: dict = {"fp32_vs_pytorch": {"encoder": enc_diff, "vocoder": voc_diff}, "variants": {}}
    if not args.skip_quant:
        pool_f16 = quant_dir / "thorsten_pool_f16.bin"
        pool.astype(np.float16).tofile(pool_f16)
        quant_report["variants"]["thorsten_pool_f16.bin"] = {
            "fp32_bytes": pool_bin.stat().st_size,
            "quant_bytes": pool_f16.stat().st_size,
            "diff": measure_diff(pool, np.fromfile(pool_f16, dtype=np.float16).astype(np.float32).reshape(pool.shape)),
        }

        try:
            from onnxruntime.quantization import QuantType, quantize_dynamic

            for src_path, q_name, out_ref, sess_in, is_enc in (
                (enc_onnx, "wavlm_enc6_int8.onnx", enc_ort_y, {"x": test_tensor.numpy()}, True),
                (voc_onnx, "hifigan_vocoder_int8.onnx", voc_ort_y, {"x": ref_feat.numpy()}, False),
            ):
                dst = quant_dir / q_name
                if not dst.is_file():
                    print(f"Quantizing {q_name} (dynamic INT8)...", flush=True)
                    quantize_dynamic(str(src_path), str(dst), weight_type=QuantType.QInt8)
                try:
                    qs = ort.InferenceSession(str(dst))
                    qy = qs.run(None, sess_in)[0]
                    quant_report["variants"][q_name] = {
                        "fp32_bytes": src_path.stat().st_size,
                        "quant_bytes": dst.stat().st_size,
                        "diff": measure_diff(out_ref, qy),
                    }
                except Exception as exc:
                    quant_report["variants"][q_name] = {
                        "fp32_bytes": src_path.stat().st_size,
                        "quant_bytes": dst.stat().st_size,
                        "eval_error": str(exc),
                    }
        except Exception as exc:
            quant_report["int8_error"] = str(exc)

        # Also test float16 weights conversion if onnxconverter-common is installed.
        try:
            from onnxconverter_common import float16  # type: ignore

            for src_path, f16_name, out_ref, sess_in in (
                (enc_onnx, "wavlm_enc6_f16.onnx", enc_ort_y, {"x": test_tensor.numpy()}),
                (voc_onnx, "hifigan_vocoder_f16.onnx", voc_ort_y, {"x": ref_feat.numpy()}),
            ):
                dst = quant_dir / f16_name
                if not dst.is_file():
                    print(f"Converting {f16_name} (FP16)...", flush=True)
                    m = onnx.load(str(src_path))
                    m16 = float16.convert_float_to_float16(m, keep_io_types=True)
                    onnx.save(m16, str(dst))
                try:
                    fs = ort.InferenceSession(str(dst))
                    fy = fs.run(None, sess_in)[0]
                    quant_report["variants"][f16_name] = {
                        "fp32_bytes": src_path.stat().st_size,
                        "quant_bytes": dst.stat().st_size,
                        "diff": measure_diff(out_ref, fy),
                    }
                except Exception as exc:
                    quant_report["variants"][f16_name] = {
                        "fp32_bytes": src_path.stat().st_size,
                        "quant_bytes": dst.stat().st_size,
                        "eval_error": str(exc),
                    }
        except ImportError:
            quant_report["fp16_note"] = "onnxconverter_common not installed; skipped ONNX FP16 graph conversion"

        (out_dir / "quant_report.json").write_text(json.dumps(quant_report, indent=2) + "\n", encoding="utf-8")
        print(json.dumps(quant_report, indent=2), flush=True)

    # 7. Write manifest.json and copy ATTRIBUTION.md.
    file_specs = [
        ("kokoro_d.onnx", kok_onnx, "Apache-2.0"),
        ("kokoro_tokens.txt", tokens_txt, "Apache-2.0"),
        ("em_alex.bin", alex_bin, "Apache-2.0"),
        ("wavlm_enc6.onnx", enc_onnx, "CC BY-SA 3.0 Unported"),
        ("hifigan_vocoder.onnx", voc_onnx, "MIT"),
        ("thorsten_pool.bin", pool_bin, "CC0-1.0"),
    ]
    files_manifest = []
    total_bytes = 0
    for name, path, licence in file_specs:
        sz = path.stat().st_size
        total_bytes += sz
        files_manifest.append({
            "name": name,
            "path": f"fp32/{name}",
            "size": sz,
            "sha256": sha256_file(path),
            "licence": licence,
        })

    manifest = {
        "format_version": 1,
        "pack_version": PACK_VERSION,
        "voice_id": VOICE_ID,
        "kokoro_sample_rate": 24000,
        "output_sample_rate": 16000,
        "pool": pool_meta,
        "total_bytes": total_bytes,
        "sources": {
            "kokoro_tar_sha256": kok_sha,
            "knnvc_commit": KNNVC_COMMIT,
            "knnvc_tar_sha256": knnvc_sha,
            "wavlm_pt_sha256": WAVLM_SHA256,
            "vocoder_pt_sha256": VOCODER_SHA256,
            "thorsten_zip_sha256": THORSTEN_SHA256,
        },
        "files": files_manifest,
    }
    (out_dir / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")

    attr_src = Path(__file__).resolve().parent.parent / "ATTRIBUTION.md"
    if attr_src.is_file():
        shutil.copy2(attr_src, out_dir / "ATTRIBUTION.md")

    print(f"DONE voice pack fp32 total: {total_bytes / 1e6:.1f} MB -> {out_dir}", flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
