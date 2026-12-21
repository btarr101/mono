"""Download and verify llama.cpp and the seat model into knights-pod/work/llm. Windows x64, Python 3.11+, standard
library only.

Every file is pinned by URL and SHA-256, so each machine gets the same llama.cpp and model. Downloads are kept in
work/downloads and reused, and rerunning skips finished steps.

    python knights-pod/setup.py                     # NVIDIA GPU, CUDA 13 build (recent driver)
    python knights-pod/setup.py --backend cuda12    # older NVIDIA driver
    python knights-pod/setup.py --backend vulkan    # AMD / Intel GPU
    python knights-pod/setup.py --backend cpu       # no GPU (slow)
"""

import argparse
import hashlib
import shutil
import sys
import time
import urllib.request
import zipfile
from pathlib import Path

WORK = Path(__file__).resolve().parent / "work"
LLM = WORK / "llm"
CACHE = WORK / "downloads"

LLAMA = "https://github.com/ggml-org/llama.cpp/releases/download/b13435/"
BACKENDS = {
    "cuda13": [
        ("llama-b13435-bin-win-cuda-13.5-x64.zip", "87fbc108d57e6aad439463efa6d1753702eae45fecbca133616247e5b6737dde"),
        ("cudart-llama-bin-win-cuda-13.5-x64.zip", "c2bf4cc202bfbaaa7a0b75f5082457c3811326947bb216059b72839d844e9cba"),
    ],
    "cuda12": [
        ("llama-b13435-bin-win-cuda-12.4-x64.zip", "e40bfae9707afcbc0fb2568e51aa475be055bee84f2c80c09da86b1fc11c59a5"),
        ("cudart-llama-bin-win-cuda-12.4-x64.zip", "8c79a9b226de4b3cacfd1f83d24f962d0773be79f1e7b75c6af4ded7e32ae1d6"),
    ],
    "vulkan": [("llama-b13435-bin-win-vulkan-x64.zip", "3944d9c22ea564b768eff65086dd701686912b9d4c4f88306dff6fe9c35fffc4")],
    "cpu": [("llama-b13435-bin-win-cpu-x64.zip", "370cb8d2d0c1735a5fb83eec6d4a6916f39566b9fbb864baee9f0d409b47189c")],
}
MODEL = (
    "Qwen3.5-9B-Q4_K_M.gguf",
    "https://huggingface.co/unsloth/Qwen3.5-9B-GGUF/resolve/3885219b6810b007914f3a7950a8d1b469d598a5/Qwen3.5-9B-Q4_K_M.gguf",
    "03b74727a860a56338e042c4420bb3f04b2fec5734175f4cb9fa853daf52b7e8",
)


def sha256(path):
    with open(path, "rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def fetch(name, url, digest, folder=CACHE):
    """Download with resume, then verify. Returns the verified path."""
    folder.mkdir(parents=True, exist_ok=True)
    target = folder / name
    if target.is_file() and sha256(target) == digest:
        print("  ok  ", name, flush=True)
        return target

    part = target.with_name(name + ".part")
    for attempt in range(5):
        offset = part.stat().st_size if part.exists() else 0
        req = urllib.request.Request(
            url, headers={"User-Agent": "knights-pod-setup", **({"Range": f"bytes={offset}-"} if offset else {})}
        )
        try:
            with urllib.request.urlopen(req, timeout=120) as r:
                resumed = offset and r.status == 206
                total = offset + int(r.headers.get("Content-Length", 0)) if resumed else int(r.headers.get("Content-Length", 0))
                with part.open("ab" if resumed else "wb") as out:
                    done = offset if resumed else 0
                    last = 0
                    while block := r.read(1 << 21):
                        out.write(block)
                        done += len(block)
                        if total and time.monotonic() - last > 5:
                            print(f"  ...  {name} {done / total:.0%}", flush=True)
                            last = time.monotonic()
            break
        except OSError as e:
            print(f"  retry {name}: {e}", flush=True)
            time.sleep(3)
    else:
        raise SystemExit(f"Could not download {name}")

    if sha256(part) != digest:
        part.unlink()
        raise SystemExit(f"Checksum mismatch for {name}. Deleted it; rerun setup.py.")
    part.replace(target)
    print("  got ", name, flush=True)
    return target


def llama(backend):
    print(f"llama.cpp b13435 ({backend})")
    out = LLM / "llama"
    stamp = out / ".backend"
    if stamp.is_file() and stamp.read_text() == backend and (out / "llama-server.exe").is_file():
        print("  ok   llama-server.exe")
        return

    shutil.rmtree(out, ignore_errors=True)
    out.mkdir(parents=True)
    for name, digest in BACKENDS[backend]:
        with zipfile.ZipFile(fetch(name, LLAMA + name, digest)) as z:
            z.extractall(out)
    stamp.write_text(backend)


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--backend", choices=BACKENDS, default="cuda13")
    p.add_argument("--skip-model", action="store_true", help="skip the 5.7 GB model download")
    args = p.parse_args()
    if sys.platform != "win32":
        raise SystemExit(
            "setup.py installs Windows builds of llama.cpp. Elsewhere, put llama-server in knights-pod/work/llm/llama."
        )
    if sys.version_info < (3, 11):
        raise SystemExit("Python 3.11 or newer is required.")

    llama(args.backend)
    if not args.skip_model:
        print("Model (5.7 GB)")
        fetch(*MODEL, folder=LLM)
    print("\nReady. Try:  python knights-pod/campaign.py --games 1 --workers 1 --shared-server")


if __name__ == "__main__":
    main()
