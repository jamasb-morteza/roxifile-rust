#!/usr/bin/env bash
# Optimized release-binary 200 MiB end-to-end encrypted two-agent LAN transfer benchmark (`ROXI-25`).
# Local loopback measurement only (2 processes on 1 host, 0 server file payload bytes); NOT cross-host WAN.
set -euo pipefail

cd "$(dirname "$0")/.."

agent_bin="${ROXIFILE_MESH_AGENT_BIN:-target/release/roxifile-mesh-agent}"
if [[ ! -x "$agent_bin" ]]; then
    echo "Release agent binary not found at $agent_bin" >&2
    exit 1
fi

payload_mib="${1:-200}"
rate_mib="${2:-512}"

python3 - "$agent_bin" "$payload_mib" "$rate_mib" <<'PY'
import json
import resource
import subprocess
import sys
import time

agent_bin, mib, rate = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
t0 = time.monotonic()
out = subprocess.check_output(
    [
        "python3",
        "scripts/qa-mesh-quic-local.py",
        "--agent",
        agent_bin,
        "--lan-scoped",
        "--payload-mib",
        str(mib),
        "--rate-mib",
        str(rate),
    ],
    text=True,
)
elapsed = time.monotonic() - t0
summary = json.loads(out)
verified_bytes = summary["verified_file_bytes"]
assert verified_bytes == mib * 1024 * 1024, summary
mib_s = (verified_bytes / (1024 * 1024)) / elapsed
usage = resource.getrusage(resource.RUSAGE_CHILDREN)
result = {
    "payload_mib": mib,
    "verified_file_bytes": verified_bytes,
    "sha256": summary["sha256"],
    "elapsed_seconds": round(elapsed, 3),
    "aggregate_mib_per_s": round(mib_s, 2),
    "control_plane_file_payload_bytes": summary["control_plane_file_payload_bytes"],
    "control_plane_json_bytes": summary["control_plane_json_bytes"],
    "max_child_rss_kib": usage.ru_maxrss,
    "transport": summary["transport"],
    "scope": "local_loopback_two_release_agent_processes",
}
print(json.dumps(result, indent=2))
print(f"PASS: 200 MiB release benchmark verified ({verified_bytes} B in {elapsed:.2f}s = {mib_s:.2f} MiB/s).")
PY
