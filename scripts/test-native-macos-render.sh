#!/usr/bin/env bash
set -euo pipefail

if [[ "$(uname -s)" != Darwin ]]; then
  echo "The native Metal renderer smoke test requires macOS." >&2
  exit 1
fi
target="${1:-aarch64-apple-darwin}"
case "$target" in
  aarch64-apple-darwin|x86_64-apple-darwin) ;;
  *) echo "Usage: $0 [aarch64-apple-darwin|x86_64-apple-darwin]" >&2; exit 2 ;;
esac

root="$(cd "$(dirname "$0")/.." && pwd)"
out="$root/native/target/$target/render-smoke"
binary="$root/native/target/$target/release/bundle/7paws.app/Contents/MacOS/7paws"
mkdir -p "$out"
test -x "$binary"

# Exercise the packaged binary with isolated settings and bounded subprocesses.
# Hosted Intel VMs can lack a Metal device; retain a clear skip record in that case.
python3 - "$root" "$target" "$binary" "$out" <<'PY'
import json
import os
from pathlib import Path
import re
import subprocess
import sys

root, target, binary, output = sys.argv[1:]
out = Path(output)
settings = out / "settings.json"
base_settings = {
    "scale": 0.6,
    "purrPet": False,
    "purrSleep": False,
    "showTrayIcon": False,
    "mcpEnabled": False,
    "autostart": False,
    "runAsAdmin": False,
    "reminderEnabled": False,
    "privacyMode": True,
}


def summary(message):
    summary_file = os.environ.get("GITHUB_STEP_SUMMARY")
    if summary_file:
        with open(summary_file, "a", encoding="utf-8") as stream:
            stream.write(f"### Metal renderer smoke test ({target})\n\n{message}\n\n")


def write_settings(value):
    temporary = settings.with_suffix(".new")
    temporary.write_text(json.dumps(value), encoding="utf-8")
    os.replace(temporary, settings)


def run_logged(name, command, timeout, env=None, update=None):
    log = out / f"{name}.log"
    with log.open("w", encoding="utf-8") as stream:
        process = subprocess.Popen(
            command, cwd=Path(root) / "native", env=env,
            stdout=stream, stderr=subprocess.STDOUT,
        )
        try:
            if update is not None:
                try:
                    process.wait(timeout=4)
                except subprocess.TimeoutExpired:
                    write_settings(update)
            status = process.wait(timeout=timeout)
        except BaseException:
            process.terminate()
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
            raise
    text = log.read_text(encoding="utf-8", errors="replace")
    print(f"--- {name} (exit {status}) ---\n{text}", flush=True)
    return status, text


def require_clean(status, text, name):
    if status != 0:
        raise RuntimeError(f"{name} exited with {status}")
    if re.search(
        r"panicked at|renderer init failed|cannot present frame|"
        r"scene reconfiguration failed|wgpu error:|Validation Error|"
        r"readback (?:map failed|range unavailable)", text, re.IGNORECASE,
    ):
        raise RuntimeError(f"{name} reported a rendering error")


try:
    write_settings(base_settings)
    shot = out / "probe.bmp"
    status, text = run_logged(
        "metal-probe",
        [binary, "--shot", str(shot), "--size", "396x288", "--settings", str(settings)],
        timeout=45,
    )
    if status != 0 and "no wgpu adapter:" in text:
        message = "SKIPPED: the macOS runner exposes no Metal adapter."
        (out / "status.txt").write_text(message + "\n", encoding="utf-8")
        print(f"::notice::{message}")
        summary(message + " Runtime presentation remains unverified on this runner.")
        sys.exit(0)
    require_clean(status, text, "Metal probe")
    if not shot.is_file() or shot.stat().st_size <= 54:
        raise RuntimeError("Metal probe did not produce a screenshot")

    status, text = run_logged(
        "metal-offscreen-test",
        ["cargo", "test", "-p", "sevenpaws-render", "--locked", "--target", target,
         "metal_offscreen_draws_motion_opacity_capture_and_overlays", "--",
         "--ignored", "--nocapture"],
        timeout=180,
    )
    require_clean(status, text, "Metal offscreen test")
    if "1 passed" not in text:
        raise RuntimeError("Metal offscreen test did not run")

    for name, simulate in [("idle", False), ("typing-resize", True)]:
        write_settings(base_settings)
        environment = os.environ.copy()
        environment.pop("SEVENPAWS_NO_RENDER", None)
        environment.pop("SEVENPAWS_TYPING_SIM", None)
        if simulate:
            environment["SEVENPAWS_TYPING_SIM"] = "1"
        changed = None
        if simulate:
            changed = {
                **base_settings,
                "scale": 0.8,
                "keyboardLayout": "104",
                "whiteOutline": True,
                "opacity": 0.65,
                "streamGreenScreen": True,
            }
        status, text = run_logged(
            name,
            [binary, "--preview", "--seconds", "12", "--settings", str(settings)],
            timeout=35, env=environment, update=changed,
        )
        require_clean(status, text, name)
        if "Metal direct presentation" not in text:
            raise RuntimeError(f"{name} did not use direct Metal presentation")
        if simulate and "Metal surface resized (" not in text:
            raise RuntimeError("typing-resize did not apply the size/layout change")
        match = re.search(r"render loop stopped after (\d+) frames", text)
        if not match or int(match.group(1)) < 2:
            raise RuntimeError(f"{name} did not present frames")
        if "[7paws] pet closed" not in text:
            raise RuntimeError(f"{name} did not shut down cleanly")
        if not re.search(r"metrics frames=\d+ rss=.+footprint=", text):
            raise RuntimeError(f"{name} did not report RSS and physical footprint")

    (out / "status.txt").write_text(
        "PASSED: Metal screenshot, offscreen opacity/capture/overlay pixel assertions, "
        "live idle/typing direct presentation, settings-driven surface resize and shutdown.\n",
        encoding="utf-8",
    )
    summary((out / "status.txt").read_text(encoding="utf-8"))
except BaseException as error:
    if isinstance(error, SystemExit):
        raise
    (out / "status.txt").write_text(f"FAILED: {error}\n", encoding="utf-8")
    summary(f"FAILED: {error}")
    raise
PY
