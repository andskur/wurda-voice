#!/usr/bin/env python3
"""Build the Wurda "Free man 2" offline voice pack from pinned upstream sources.

No models or recordings are committed to the repository. This script:
1. Downloads pinned upstream archives over HTTPS with timeouts and verifies SHA-256 checksums.
2. Exports deterministic Kokoro (with durations output and fixed-seed noise tables),
   verified single-voice em_alex embedding, 6-layer WavLM encoder ONNX, HiFi-GAN
   vocoder ONNX, and Thorsten-Voice layer-6 reference features.
3. Asserts ONNX outputs match PyTorch on two Thorsten-Voice clips of different
   lengths (verifying WavLM's dynamic time axis) and asserts Kokoro call-order
   determinism (A -> B -> A bit-identical).
4. Trials float16 reduced-precision variants for the speaker pool and vocoder
   (requires onnxconverter-common unless --skip-quant is passed) and measures
   sizes and numerical diffs against fp32.
5. Writes manifest.json (sizes, SHA-256 checksums, SPDX licences, speaker and
   synthetic-voice notice) using flat file paths suitable for GitHub Releases,
   and copies ATTRIBUTION.md and the four licence texts into the pack root.
"""

from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import random
import shutil
import sys
import tarfile
import urllib.request
import zipfile

import numpy as np
import onnx
from onnx import helper, numpy_helper
import onnxruntime as ort
import soundfile as sf
import soxr
import torch

VOICE_ID = "free-man-2"
PACK_VERSION = "2026.12.3"
REPO_ROOT = Path(__file__).resolve().parent.parent

KOKORO_URL = "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/kokoro-multi-lang-v1_0.tar.bz2"
KOKORO_SHA256 = "554078e536e7f426be00f3bda601307dbc26b3baa3607af962abe61fe167c25c"
EXPECTED_KOKORO_SPEAKERS = 54
EXPECTED_EM_ALEX_INDEX = 29

KNNVC_COMMIT = "c616845c4e309e24d5927f15adbdf277a3d65358"
KNNVC_SRC_URL = f"https://github.com/bshall/knn-vc/archive/{KNNVC_COMMIT}.tar.gz"
KNNVC_SRC_SHA256 = "0b71d050020e373c16a56d6f25425d8865777477bfc4aa17ff4f6a443e0a0f99"

WAVLM_URL = "https://github.com/bshall/knn-vc/releases/download/v0.1/WavLM-Large.pt"
WAVLM_SHA256 = "6fb4b3c3e6aa567f0a997b30855859cb81528ee8078802af439f7b2da0bf100f"

VOCODER_URL = "https://github.com/bshall/knn-vc/releases/download/v0.1/prematch_g_02500000.pt"
VOCODER_SHA256 = "f924c7632c6eaf99004386d62293e124419e33582573552a6ae976eb88ed2dd5"

THORSTEN_URL = "https://zenodo.org/records/7265581/files/ThorstenVoice-Dataset_2022.10.zip?download=1"
THORSTEN_SHA256 = "8c044f8a487b67699e37e7a2d3838533e2e2b675ba34d40d372c23b4f5f2c93f"

SPEAKER_INFO = {
    "name": "Thorsten Müller",
    "source_dataset": "Thorsten-Voice Dataset 2022.10 (DOI:10.5281/zenodo.7265581)",
    "source_licence": "CC0-1.0",
    "endorsed": False,
}

SYNTHETIC_NOTICE = (
    "This voice is made by a computer. It is not a recording of a real person speaking "
    "historical languages. It converts speech features from Thorsten-Voice Dataset 2022.10 "
    "(Thorsten Müller). Thorsten Müller has not endorsed this project or this voice, and "
    "this voice must not be used to impersonate him (CC0 4a)."
)


class _HttpsOnlyRedirectHandler(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        if not newurl.lower().startswith("https://"):
            raise RuntimeError(f"refusing non-HTTPS redirect to {newurl}")
        return super().redirect_request(req, fp, code, msg, headers, newurl)


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        while chunk := f.read(1024 * 1024):
            h.update(chunk)
    return h.hexdigest()


def download_verified(url: str, dest: Path, expected_sha256: str) -> str:
    if not url.lower().startswith("https://"):
        raise RuntimeError(f"refusing non-HTTPS URL: {url}")
    dest.parent.mkdir(parents=True, exist_ok=True)
    if not dest.is_file():
        print(f"Downloading {url} -> {dest}", flush=True)
        tmp = dest.with_suffix(dest.suffix + ".part")
        opener = urllib.request.build_opener(_HttpsOnlyRedirectHandler())
        with opener.open(url, timeout=60) as resp, tmp.open("wb") as out:
            shutil.copyfileobj(resp, out, length=1024 * 1024)
        tmp.rename(dest)
    actual = sha256_file(dest)
    if actual != expected_sha256:
        raise RuntimeError(
            f"SHA-256 mismatch for {dest}: got {actual}, expected {expected_sha256}. "
            f"Delete {dest} and re-run to download a fresh copy."
        )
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


def _assert_close(label: str, metrics: dict[str, float], min_cos: float, max_abs: float) -> None:
    if metrics["cosine_sim"] < min_cos or metrics["max_abs_diff"] > max_abs:
        raise RuntimeError(
            f"{label} exceeded parity threshold: {metrics} "
            f"(required cos >= {min_cos}, max_abs <= {max_abs})"
        )


def _replace_kokoro_random_nodes(m: onnx.ModelProto) -> None:
    """Replace RandomUniformLike and RandomNormalLike with fixed-seed deterministic subgraphs."""
    new_nodes = []
    replaced_u = 0
    replaced_n = 0

    rng_u = np.random.default_rng(0)
    rng_n = np.random.default_rng(1)
    u_const = rng_u.uniform(0.0, 1.0, (1, 9)).astype(np.float32)
    n_table = rng_n.standard_normal((16384, 9)).astype(np.float32)

    init_names = {i.name for i in m.graph.initializer}
    extra_inits = [
        ("wurda_det_u_const", u_const),
        ("wurda_det_n_table", n_table),
        ("wurda_det_16383", np.array([16383], dtype=np.int64)),
        ("wurda_det_16384", np.array([16384], dtype=np.int64)),
        ("wurda_det_zero", np.array([0], dtype=np.int64)),
        ("wurda_det_one", np.array([1], dtype=np.int64)),
        ("wurda_det_axis0", np.array([0], dtype=np.int64)),
        ("wurda_det_axis1", np.array(1, dtype=np.int64)),
    ]
    for name, arr in extra_inits:
        if name not in init_names:
            m.graph.initializer.append(numpy_helper.from_array(arr, name=name))

    for node in m.graph.node:
        if node.op_type == "RandomUniformLike":
            out_name = node.output[0]
            new_nodes.append(
                helper.make_node("Identity", ["wurda_det_u_const"], [out_name], name="wurda_det_uniform")
            )
            replaced_u += 1
        elif node.op_type == "RandomNormalLike":
            inp = node.input[0]
            out_name = node.output[0]
            # Shape of inp is (1, L, 9). Build deterministic (1, L, 9) by tiling n_table and slicing [0:L].
            new_nodes.extend([
                helper.make_node("Shape", [inp], ["wurda_det_shape"], name="wurda_det_shape"),
                helper.make_node("Gather", ["wurda_det_shape", "wurda_det_axis1"], ["wurda_det_L"], axis=0, name="wurda_det_gather_L"),
                helper.make_node("Unsqueeze", ["wurda_det_L", "wurda_det_axis0"], ["wurda_det_L1"], name="wurda_det_unsq_L"),
                helper.make_node("Add", ["wurda_det_L1", "wurda_det_16383"], ["wurda_det_Lpad"], name="wurda_det_add"),
                helper.make_node("Div", ["wurda_det_Lpad", "wurda_det_16384"], ["wurda_det_reps"], name="wurda_det_div"),
                helper.make_node("Concat", ["wurda_det_reps", "wurda_det_one"], ["wurda_det_tile_rep"], axis=0, name="wurda_det_cat_rep"),
                helper.make_node("Tile", ["wurda_det_n_table", "wurda_det_tile_rep"], ["wurda_det_tiled"], name="wurda_det_tile"),
                helper.make_node("Slice", ["wurda_det_tiled", "wurda_det_zero", "wurda_det_L1", "wurda_det_axis0"], ["wurda_det_sliced"], name="wurda_det_slice"),
                helper.make_node("Unsqueeze", ["wurda_det_sliced", "wurda_det_axis0"], [out_name], name="wurda_det_unsq_out"),
            ])
            replaced_n += 1
        else:
            new_nodes.append(node)

    if replaced_u != 1 or replaced_n != 1:
        raise RuntimeError(
            f"expected 1 RandomUniformLike and 1 RandomNormalLike in Kokoro graph, "
            f"found uniform={replaced_u}, normal={replaced_n}"
        )
    del m.graph.node[:]
    m.graph.node.extend(new_nodes)


def _verify_kokoro_determinism(kok_onnx: Path, tokens_txt: Path, alex_bin: Path) -> None:
    tok_map = {}
    for line in tokens_txt.read_text(encoding="utf-8").splitlines():
        if line:
            k, v = line.rsplit(" ", 1)
            tok_map[k if k else " "] = int(v)
    alex = np.fromfile(alex_bin, dtype=np.float32).reshape(510, 256)
    sess = ort.InferenceSession(str(kok_onnx), providers=["CPUExecutionProvider"])

    def run_ipa(s: str) -> np.ndarray:
        t = [tok_map[c] for c in s]
        return sess.run(None, {
            "tokens": np.array([[0] + t + [0]], dtype=np.int64),
            "style": alex[min(509, len(t))][None],
            "speed": np.array([0.85], dtype=np.float32),
        })[0].squeeze()

    a1 = run_ipa("wˈulɸɑz")
    _b = run_ipa("ˈɛk xlˈɛwaɣˌastiz xˈɔltijˌaz, xˈɔrna tˈawiðˌoː.")
    a2 = run_ipa("wˈulɸɑz")
    if not np.array_equal(a1, a2):
        diff = float(np.max(np.abs(a1 - a2))) if a1.shape == a2.shape else float("inf")
        raise RuntimeError(f"Kokoro A->B->A determinism check failed (max_abs={diff})")
    print(f"Verified Kokoro A->B->A determinism: bit-identical ({a1.size} samples)", flush=True)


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

    src_model = onnx.load(str(src_dir / "model.onnx"))
    meta = {p.key: p.value for p in src_model.metadata_props}
    n_speakers = int(meta.get("n_speakers", "0"))
    if n_speakers != EXPECTED_KOKORO_SPEAKERS:
        raise RuntimeError(
            f"unexpected Kokoro n_speakers={n_speakers} (expected {EXPECTED_KOKORO_SPEAKERS})"
        )
    sp2id = {}
    for pair in meta.get("speaker2id", "").split(","):
        if "->" in pair:
            k, v = pair.split("->", 1)
            sp2id[k.strip()] = int(v.strip())
    alex_idx = sp2id.get("em_alex")
    if alex_idx != EXPECTED_EM_ALEX_INDEX:
        raise RuntimeError(
            f"em_alex index {alex_idx} != expected {EXPECTED_EM_ALEX_INDEX} in model metadata"
        )

    # Always rebuild kokoro_d.onnx if missing or if Random nodes remain.
    kok_onnx_out = fp32_dir / "kokoro_d.onnx"
    needs_build = not kok_onnx_out.is_file()
    if not needs_build:
        existing = onnx.load(str(kok_onnx_out))
        if any("Random" in n.op_type for n in existing.graph.node):
            needs_build = True
            print("Rebuilding kokoro_d.onnx to remove Random nodes...", flush=True)

    if needs_build:
        m = onnx.load(str(src_dir / "model.onnx"))
        rounds = [n for n in m.graph.node if n.op_type == "Round"]
        clips = [n for n in m.graph.node if n.op_type == "Clip"]
        if not rounds:
            raise RuntimeError("Round node not found in Kokoro graph")
        r = rounds[0]
        cl = [n for n in clips if r.output[0] in n.input]
        dur_out = (cl[0] if cl else r).output[0]
        m.graph.output.append(onnx.helper.make_empty_tensor_value_info(dur_out))
        _replace_kokoro_random_nodes(m)
        onnx.save(m, str(kok_onnx_out))
        print(f"Saved deterministic {kok_onnx_out.name} (duration output: {dur_out})", flush=True)

    tokens_out = fp32_dir / "kokoro_tokens.txt"
    shutil.copy2(src_dir / "tokens.txt", tokens_out)

    raw_voices = np.fromfile(src_dir / "voices.bin", dtype=np.float32)
    expected_floats = EXPECTED_KOKORO_SPEAKERS * 510 * 256
    if raw_voices.size != expected_floats:
        raise RuntimeError(f"voices.bin float count {raw_voices.size} != expected {expected_floats}")
    voices = raw_voices.reshape(EXPECTED_KOKORO_SPEAKERS, 510, 256)
    alex_out = fp32_dir / "em_alex.bin"
    voices[alex_idx].tofile(alex_out)
    print(f"Saved {alex_out.name} (verified index {alex_idx}/{n_speakers}, {alex_out.stat().st_size} bytes)", flush=True)

    _verify_kokoro_determinism(kok_onnx_out, tokens_out, alex_out)
    return kok_onnx_out, tokens_out, alex_out


def extract_thorsten_wavs(zip_path: Path, work_dir: Path) -> tuple[list[Path], int]:
    thor_dir = work_dir / "thorsten_200"
    with zipfile.ZipFile(zip_path) as zf:
        wav_names = sorted(n for n in zf.namelist() if n.lower().endswith(".wav") and "__MACOSX" not in n)
        zip_wav_count = len(wav_names)
        if not (thor_dir.is_dir() and len(list(thor_dir.glob("*.wav"))) == 200):
            thor_dir.mkdir(parents=True, exist_ok=True)
            print(f"Selecting 200 of {zip_wav_count} Thorsten-Voice 2022.10 WAVs (seed=2)...", flush=True)
            rng = random.Random(2)
            rng.shuffle(wav_names)
            for idx, member in enumerate(wav_names[:200]):
                out = thor_dir / f"{idx:03d}.wav"
                with zf.open(member) as src, out.open("wb") as dst:
                    shutil.copyfileobj(src, dst)
    return sorted(thor_dir.glob("*.wav")), zip_wav_count


def main() -> int:
    parser = argparse.ArgumentParser(description="Build the Wurda Free man 2 voice pack.")
    parser.add_argument("--cache-dir", type=Path, default=Path(".cache/voices/dl"))
    parser.add_argument("--out-dir", type=Path, default=Path(".cache/voices/pack-out"))
    parser.add_argument("--skip-quant", action="store_true")
    args = parser.parse_args()

    cache_dir: Path = args.cache_dir
    out_dir: Path = args.out_dir
    fp32_dir = out_dir
    quant_dir = out_dir / "quant"
    work_dir = cache_dir / "work"
    out_dir.mkdir(parents=True, exist_ok=True)
    if not args.skip_quant:
        quant_dir.mkdir(parents=True, exist_ok=True)
    work_dir.mkdir(parents=True, exist_ok=True)

    attr_src = REPO_ROOT / "ATTRIBUTION.md"
    lic_src = REPO_ROOT / "LICENSES"
    if not attr_src.is_file():
        raise RuntimeError(f"missing required attribution file: {attr_src}")
    if not lic_src.is_dir() or not list(lic_src.glob("*.txt")):
        raise RuntimeError(f"missing required licence texts directory: {lic_src}")

    if not args.skip_quant:
        from onnxconverter_common import float16  # type: ignore  # required when not --skip-quant
    else:
        float16 = None

    torch.set_num_threads(4)
    torch.set_grad_enabled(False)

    # 1. Download and verify pinned sources over HTTPS.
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

    # 2. Extract deterministic Kokoro assets and Thorsten 200-clip subset.
    kok_onnx, tokens_txt, alex_bin = export_kokoro(kok_tar, work_dir, fp32_dir)
    thor_wavs, zip_wav_count = extract_thorsten_wavs(thor_zip, work_dir)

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

    def load_clip(path: Path) -> torch.Tensor:
        x, sr = sf.read(path)
        x = trim_silence(soxr.resample(x, sr, 16000)).astype(np.float32)
        x = (x / max(float(np.abs(x).max()), 1e-6) * 0.8).astype(np.float32)
        return torch.tensor(x, dtype=torch.float32)[None]

    test_t0 = load_clip(thor_wavs[0])
    test_t1 = load_clip(thor_wavs[1])
    if test_t0.shape[1] == test_t1.shape[1]:
        test_t1 = load_clip(thor_wavs[2])
    ref_feat0 = enc(test_t0)
    ref_wav0 = voc(ref_feat0)
    ref_feat1 = enc(test_t1)
    ref_wav1 = voc(ref_feat1)

    # 4. Export WavLM 6-layer encoder and HiFi-GAN vocoder to ONNX (opset 17).
    enc_onnx = fp32_dir / "wavlm_enc6.onnx"
    if not enc_onnx.is_file():
        print("Exporting wavlm_enc6.onnx...", flush=True)
        torch.onnx.export(
            enc,
            (test_t0,),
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
            (ref_feat0,),
            str(voc_onnx),
            input_names=["x"],
            output_names=["y"],
            dynamic_axes={"x": {0: "b", 1: "t"}},
            opset_version=17,
            dynamo=False,
        )

    enc_sess = ort.InferenceSession(str(enc_onnx), providers=["CPUExecutionProvider"])
    voc_sess = ort.InferenceSession(str(voc_onnx), providers=["CPUExecutionProvider"])

    enc_diff0 = measure_diff(ref_feat0.numpy(), enc_sess.run(None, {"x": test_t0.numpy()})[0])
    voc_ort_y0 = voc_sess.run(None, {"x": ref_feat0.numpy()})[0]
    voc_diff0 = measure_diff(ref_wav0.numpy(), voc_ort_y0)

    enc_diff1 = measure_diff(ref_feat1.numpy(), enc_sess.run(None, {"x": test_t1.numpy()})[0])
    voc_diff1 = measure_diff(ref_wav1.numpy(), voc_sess.run(None, {"x": ref_feat1.numpy()})[0])

    _assert_close("wavlm_enc6 clip0", enc_diff0, min_cos=0.999999, max_abs=1e-2)
    _assert_close("hifigan_vocoder clip0", voc_diff0, min_cos=0.999999, max_abs=1e-3)
    _assert_close("wavlm_enc6 clip1 (dynamic length)", enc_diff1, min_cos=0.999999, max_abs=1e-2)
    _assert_close("hifigan_vocoder clip1 (dynamic length)", voc_diff1, min_cos=0.999999, max_abs=1e-3)
    print(f"Verified ONNX vs PyTorch clip0 (len={test_t0.shape[1]}): enc={enc_diff0}, voc={voc_diff0}", flush=True)
    print(f"Verified ONNX vs PyTorch clip1 (len={test_t1.shape[1]}): enc={enc_diff1}, voc={voc_diff1}", flush=True)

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
            "zip_wav_count": zip_wav_count,
        }
        pool_meta_path.write_text(json.dumps(pool_meta, indent=2) + "\n", encoding="utf-8")
        print(f"Saved {pool_bin.name}: shape={pool.shape}, secs={total_secs:.2f}, clips={used_clips}", flush=True)
    else:
        pool_meta = json.loads(pool_meta_path.read_text(encoding="utf-8"))
        pool_meta["zip_wav_count"] = zip_wav_count
        pool = np.fromfile(pool_bin, dtype=np.float32).reshape(pool_meta["rows"], pool_meta["cols"])

    # 6. Half-precision trial (pool + vocoder only; encoder stays FP32).
    quant_report: dict = {
        "fp32_vs_pytorch": {
            "clip0": {"encoder": enc_diff0, "vocoder": voc_diff0},
            "clip1_dynamic": {"encoder": enc_diff1, "vocoder": voc_diff1},
        },
        "variants": {},
    }
    if not args.skip_quant and float16 is not None:
        pool_f16 = quant_dir / "thorsten_pool_f16.bin"
        pool.astype(np.float16).tofile(pool_f16)
        quant_report["variants"]["thorsten_pool_f16.bin"] = {
            "fp32_bytes": pool_bin.stat().st_size,
            "quant_bytes": pool_f16.stat().st_size,
            "diff": measure_diff(pool, np.fromfile(pool_f16, dtype=np.float16).astype(np.float32).reshape(pool.shape)),
        }

        voc_f16 = quant_dir / "hifigan_vocoder_f16.onnx"
        if not voc_f16.is_file():
            print("Converting hifigan_vocoder_f16.onnx (FP16)...", flush=True)
            m = onnx.load(str(voc_onnx))
            m16 = float16.convert_float_to_float16(m, keep_io_types=True)
            onnx.save(m16, str(voc_f16))
        fs = ort.InferenceSession(str(voc_f16), providers=["CPUExecutionProvider"])
        fy = fs.run(None, {"x": ref_feat0.numpy()})[0]
        quant_report["variants"]["hifigan_vocoder_f16.onnx"] = {
            "fp32_bytes": voc_onnx.stat().st_size,
            "quant_bytes": voc_f16.stat().st_size,
            "diff": measure_diff(voc_ort_y0, fy),
        }

        (out_dir / "quant_report.json").write_text(json.dumps(quant_report, indent=2) + "\n", encoding="utf-8")
        print(json.dumps(quant_report, indent=2), flush=True)

    # 7. Copy required ATTRIBUTION.md + licence texts flat into out_dir and write manifest.json.
    attr_dst = out_dir / "ATTRIBUTION.md"
    shutil.copy2(attr_src, attr_dst)
    licence_file_specs = [
        ("Apache-2.0.txt", "Apache-2.0", "Apache License 2.0 text (Kokoro 82M 1.0)"),
        ("CC-BY-SA-3.0.txt", "CC-BY-SA-3.0", "Creative Commons Attribution-ShareAlike 3.0 text (WavLM-Large 6-layer encoder)"),
        ("CC0-1.0.txt", "CC0-1.0", "Creative Commons Zero 1.0 text (Thorsten-Voice Dataset 2022.10)"),
        ("MIT-knn-vc.txt", "MIT", "MIT License text (kNN-VC HiFi-GAN vocoder)"),
    ]
    copied_licences: list[tuple[str, Path, str, str | None, str | None]] = [
        ("ATTRIBUTION.md", attr_dst, "MPL-2.0", "Voice pack attribution, synthetic-voice disclaimer, and non-endorsement notice", None),
    ]
    for lic_name, lic_spdx, lic_note in licence_file_specs:
        src_txt = lic_src / lic_name
        if not src_txt.is_file():
            raise RuntimeError(f"missing required licence text: {src_txt}")
        dst_txt = out_dir / lic_name
        shutil.copy2(src_txt, dst_txt)
        copied_licences.append((lic_name, dst_txt, lic_spdx, lic_note, None))

    file_specs = [
        ("kokoro_d.onnx", kok_onnx, "Apache-2.0", "modified kokoro-multi-lang-v1_0/model.onnx (duration output exposed; random nodes replaced with fixed-seed tables)", None),
        ("kokoro_tokens.txt", tokens_txt, "Apache-2.0", None, None),
        ("em_alex.bin", alex_bin, "Apache-2.0", None, None),
        ("wavlm_enc6.onnx", enc_onnx, "CC-BY-SA-3.0", "first 6 encoder layers of Microsoft WavLM-Large.pt; project chooses CC-BY-SA-3.0 conservatively", "WavLM-Large.pt"),
        ("hifigan_vocoder.onnx", voc_onnx, "MIT", "kNN-VC HiFi-GAN vocoder trained on WavLM features", "prematch_g_02500000.pt"),
        ("thorsten_pool.bin", pool_bin, "CC0-1.0 AND CC-BY-SA-3.0", "WavLM layer-6 feature frames computed from CC0-1.0 Thorsten-Voice 2022.10 recordings by wavlm_enc6.onnx", "ThorstenVoice-Dataset_2022.10.zip + wavlm_enc6.onnx"),
    ] + copied_licences
    files_manifest = []
    total_bytes = 0
    for name, path, licence, note, derived_from in file_specs:
        sz = path.stat().st_size
        total_bytes += sz
        entry = {
            "name": name,
            "path": name,
            "size": sz,
            "sha256": sha256_file(path),
            "licence": licence,
        }
        if note:
            entry["licence_note"] = note
        if derived_from:
            entry["derived_from"] = derived_from
        files_manifest.append(entry)

    manifest = {
        "format_version": 1,
        "pack_version": PACK_VERSION,
        "voice_id": VOICE_ID,
        "kokoro_sample_rate": 24000,
        "output_sample_rate": 16000,
        "speaker": SPEAKER_INFO,
        "notice": SYNTHETIC_NOTICE,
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

    print(f"DONE voice pack ({len(files_manifest)} flat files) total: {total_bytes / 1e6:.1f} MB -> {out_dir}", flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
