#!/usr/bin/env bash
set -euo pipefail

usage() {
  echo "Usage: bash scripts/benchmark-native-macos.sh /path/to/7paws [seconds-per-run]"
  echo "Runs idle, simulated typing and sleep at default quality, 1x MSAA, 75% render resolution and both."
  echo "Uses isolated settings; writes logs and CSV under native/target/macos-performance/."
}
if [[ "${1:-}" == --help || "${1:-}" == -h ]]; then
  usage
  exit 0
fi
if [[ $# -lt 1 || $# -gt 2 ]]; then
  usage >&2
  exit 2
fi
if [[ "$(uname -s)" != Darwin ]]; then
  echo "This benchmark requires macOS and a native 7paws binary." >&2
  exit 1
fi
root="$(cd "$(dirname "$0")/.." && pwd)"
output="$root/native/target/macos-performance/$(date +%Y%m%d-%H%M%S)"
python3 - "$1" "$output" "${2:-20}" <<'PY'
import csv
import json
import os
from pathlib import Path
import re
import statistics
import subprocess
import sys

binary = Path(sys.argv[1]).expanduser().resolve()
output = Path(sys.argv[2])
try:
    seconds = int(sys.argv[3])
except ValueError:
    raise SystemExit("seconds-per-run must be an integer between 12 and 300")
if not 12 <= seconds <= 300:
    raise SystemExit("seconds-per-run must be between 12 and 300")
if not binary.is_file() or not os.access(binary, os.X_OK):
    raise SystemExit(f"Not an executable: {binary}")
output.mkdir(parents=True, exist_ok=False)

profiles = [
    ("default", {}),
    ("msaa-1", {"SEVENPAWS_MSAA": "1"}),
    ("render-075", {"SEVENPAWS_RENDER_SCALE": "0.75"}),
    ("msaa-1-render-075", {"SEVENPAWS_MSAA": "1", "SEVENPAWS_RENDER_SCALE": "0.75"}),
]
scenes = [
    ("idle", {}),
    ("typing", {"SEVENPAWS_TYPING_SIM": "1"}),
    ("sleep", {"SEVENPAWS_SLEEP_SECS": "1"}),
]
base_settings = {
    "scale": 0.6,
    "keyboardLayout": "65",
    "sleepMinutes": 5,
    "idleActions": False,
    "showKeyLabels": False,
    "whiteOutline": False,
    "opacity": 1.0,
    "streamGreenScreen": False,
    "purrPet": False,
    "purrSleep": False,
    "showTrayIcon": False,
    "mcpEnabled": False,
    "autostart": False,
    "runAsAdmin": False,
    "reminderEnabled": False,
    "privacyMode": True,
}
metric = re.compile(
    r"metrics frames=(\d+) rss=([\d.]+)MB footprint=([\d.]+)MB cpu=([\d.]+)%"
    r"\s+frame p50=([\d.]+)ms p95=([\d.]+)ms max=([\d.]+)ms busy=([\d.]+)%"
    r"(?: interval=([\d.]+)s)?"
)
errors = re.compile(
    r"panicked at|renderer init failed|cannot present frame|scene reconfiguration failed|"
    r"wgpu error:|Validation Error|readback (?:map failed|range unavailable)", re.I
)
failures = []
rows = []
summaries = []
print(f"Running {len(profiles) * len(scenes)} isolated previews, {seconds}s each.", flush=True)
print(f"Results: {output}", flush=True)
for profile, options in profiles:
    for scene, activity in scenes:
        name = f"{profile}-{scene}"
        settings = output / f"{name}.json"
        settings.write_text(json.dumps(base_settings), encoding="utf-8")
        environment = os.environ.copy()
        for variable in [
            "SEVENPAWS_MSAA", "SEVENPAWS_RENDER_SCALE", "SEVENPAWS_TYPING_SIM",
            "SEVENPAWS_SLEEP_SECS", "SEVENPAWS_NO_RENDER", "SEVENPAWS_WARP",
        ]:
            environment.pop(variable, None)
        environment.update(options)
        environment.update(activity)
        log = output / f"{name}.log"
        print(f"Running {name}...", flush=True)
        try:
            with log.open("w", encoding="utf-8") as stream:
                completed = subprocess.run(
                    [str(binary), "--preview", "--seconds", str(seconds), "--settings", str(settings)],
                    env=environment, stdout=stream, stderr=subprocess.STDOUT,
                    timeout=seconds + 30, check=False,
                )
            text = log.read_text(encoding="utf-8", errors="replace")
            samples = list(metric.finditer(text))
            if completed.returncode or errors.search(text) or not samples:
                raise RuntimeError(f"exit={completed.returncode}, metric samples={len(samples)}")
            if "Metal direct presentation" not in text:
                raise RuntimeError("the preview did not use direct Metal presentation")
            frames = re.search(r"render loop stopped after (\d+) frames", text)
            if not frames or int(frames.group(1)) < 2:
                raise RuntimeError("the preview did not present frames and stop cleanly")
            for index, sample in enumerate(samples, 1):
                values = sample.groups()
                rows.append([profile, scene, index, *values])
            intervals = [float(sample.group(9) or 0) for sample in samples]
            duration = sum(intervals)
            cpu = (
                sum(float(sample.group(4)) * interval for sample, interval in zip(samples, intervals)) / duration
                if duration > 0 else statistics.mean(float(sample.group(4)) for sample in samples)
            )
            footprint = max(float(sample.group(3)) for sample in samples)
            summaries.append((profile, scene, cpu, footprint))
            print(f"  CPU {cpu:.2f}% (one-core basis), sampled peak footprint {footprint:.1f} MiB", flush=True)
        except (subprocess.TimeoutExpired, RuntimeError) as error:
            failures.append(f"{name}: {error}; see {log}")
            print(f"  FAILED: {error}", flush=True)

with (output / "samples.csv").open("w", encoding="utf-8", newline="") as stream:
    writer = csv.writer(stream)
    writer.writerow([
        "profile", "scene", "sample", "rendered_frames", "rss_mib", "footprint_mib", "cpu_percent_one_core",
        "frame_p50_ms", "frame_p95_ms", "frame_max_ms", "busy_percent", "interval_seconds",
    ])
    writer.writerows(rows)
with (output / "summary.csv").open("w", encoding="utf-8", newline="") as stream:
    writer = csv.writer(stream)
    writer.writerow(["profile", "scene", "cpu_percent_one_core", "sampled_peak_footprint_mib"])
    writer.writerows(summaries)
print(f"Finished: {output / 'summary.csv'}", flush=True)
if failures:
    raise SystemExit("\n".join(failures))
PY
