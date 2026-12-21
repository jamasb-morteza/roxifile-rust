#!/usr/bin/env python3
"""Exercise the actual Linux agent CLI against a disposable metadata-only control plane."""
import argparse
import hashlib
import io
import math
import os
import struct
import wave
import json
import signal
import socket
import re
from contextlib import ExitStack
import subprocess
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--agent", type=Path, default=Path("target/debug/roxifile-mesh-agent"))
    parser.add_argument("--relay-mode", choices=["disabled", "forced", "adaptive"], default="disabled")
    parser.add_argument("--relay", type=Path, default=Path("target/debug/roxifile-mesh-relay"))
    parser.add_argument("--interrupt", action="store_true", help="Kill only the two disposable test agents after a durable checkpoint")
    parser.add_argument("--root-reconnect", action="store_true", help="Replace and restore the disposable destination root after SIGKILL")
    parser.add_argument("--cancel", action="store_true", help="Withdraw the active fixture ticket after its first durable checkpoint")
    parser.add_argument("--deny-publication", action="store_true", help="Reject the destination publication fence after complete verification")
    parser.add_argument("--qos", action="store_true", help="Validate central bandwidth limits and actual payload telemetry")
    parser.add_argument("--qos-reload", action="store_true", help="Change the rate policy during a real transfer")
    parser.add_argument("--playback-qos", action="store_true", help="Exercise fleet share and owner playback pressure during live QUIC")
    parser.add_argument("--browser-playback-qos", action="store_true", help="Drive the playback QoS scenario with real Chromium audio and production feedback reporter")
    parser.add_argument("--receipt-recovery", action="store_true", help="Reject final receipt, retire ticket and restart destination before independent reconciliation")
    parser.add_argument("--lan-scoped", action="store_true", help="Exercise scoped Linux LAN TCP without QUIC")
    parser.add_argument("--payload-mib", type=int, default=0, help="Override payload size in MiB (1..512) for throughput benchmarks")
    parser.add_argument("--rate-mib", type=int, default=0, help="Override QoS upload/download ceiling in MiB/s (1..1024)")
    args = parser.parse_args()
    if args.payload_mib and not (1 <= args.payload_mib <= 512):
        parser.error("--payload-mib must be between 1 and 512")
    if args.rate_mib and not (1 <= args.rate_mib <= 1024):
        parser.error("--rate-mib must be between 1 and 1024")
    if args.lan_scoped and (args.relay_mode != "disabled" or args.qos or args.qos_reload or args.playback_qos or args.browser_playback_qos or args.interrupt or args.root_reconnect or args.cancel):
        parser.error("--lan-scoped supports direct, denial and receipt-recovery fixtures")
    mode = "lan_direct" if args.lan_scoped else "iroh_p2p"
    if args.receipt_recovery and (args.interrupt or args.cancel or args.deny_publication or args.root_reconnect or args.qos or args.qos_reload or args.playback_qos or args.browser_playback_qos or args.relay_mode != "disabled"):
        parser.error("--receipt-recovery is a standalone direct QUIC case")
    args.playback_qos = args.playback_qos or args.browser_playback_qos
    if args.playback_qos and (args.qos or args.qos_reload or args.cancel or args.interrupt or args.deny_publication):
        parser.error("--playback-qos is a standalone case")
    args.qos = args.qos or args.qos_reload
    if args.qos_reload and (args.cancel or args.interrupt or args.deny_publication):
        parser.error("--qos-reload is a standalone transfer case")
    if args.deny_publication and (args.cancel or args.interrupt or args.root_reconnect):
        parser.error("--deny-publication is a standalone fault case")
    if args.cancel and (args.interrupt or args.root_reconnect or args.relay_mode != "forced"):
        parser.error("--cancel requires forced relay without crash/reconnect")
    if args.root_reconnect and not args.interrupt:
        parser.error("--root-reconnect requires --interrupt")
    if args.interrupt and args.relay_mode != "forced":
        parser.error("--interrupt requires --relay-mode forced for deterministic pacing")
    agent = args.agent.resolve()
    assert agent.is_file(), f"Agent binary not found: {agent}"

    if args.payload_mib:
        block = (bytes(range(256)) * 4096)  # 1 MiB
        payload = block * args.payload_mib
    else:
        payload = bytes(range(256)) * ((128 if args.browser_playback_qos else 64 if args.playback_qos else 48 if args.qos_reload else 16) * 1024) + b"roxifile-quic-fixture"
    digest = hashlib.sha256(payload).hexdigest()
    devices = {
        "101": {"token": "fixture-source-token", "root": "11", "name": "Source"},
        "102": {"token": "fixture-destination-token", "root": "22", "name": "Destination"},
    }
    snapshots = {}
    qos_samples = []
    default_mib = args.rate_mib if args.rate_mib else (2 if args.qos_reload else 1 if args.qos else 8)
    qos_policy = {"revision": 1, "upload_mib": default_mib, "download_mib": default_mib, "free_reserve_mib": 64}
    runtime = {"lease_ttl_ms": 10000, "revision": 1, "upload_bps": 2*1048576, "download_bps": 2*1048576, "playback": "idle"}
    playback_phase = 0
    risk_seen = set()
    browser_start = threading.Event()
    browser_feedback = []
    browser_progress = []
    browser_risk_until = 0.0
    browser_active_until = 0.0
    browser_js = b""
    browser_audio = b""
    if args.browser_playback_qos:
        # Transpile the production reporter, not a second implementation.
        browser_js = subprocess.check_output(["node", "--input-type=module", "-e",
            "import {stripTypeScriptTypes} from 'node:module'; import {readFileSync} from 'node:fs'; process.stdout.write(stripTypeScriptTypes(readFileSync('resources/js/lib/playback-feedback.ts','utf8'),{mode:'strip'}));"])
        audio = io.BytesIO()
        with wave.open(audio, "wb") as w:
            w.setparams((1,2,8000,0,"NONE","not compressed"))
            w.writeframes(b"".join(struct.pack("<h",int(3000*math.sin(2*math.pi*440*i/8000))) for i in range(8000*60)))
        browser_audio = audio.getvalue()

    if args.playback_qos:
        qos_policy.update(adaptive_enabled=True, fleet_mib=32)
    progress = []
    errors = []
    lock = threading.Lock()
    destination_polled = threading.Event()
    complete = threading.Event()
    active = False
    control_bytes = 0
    control_started = time.monotonic()
    relay_url = None
    relay_args = []
    expected_offline = False
    offline_seen = False
    path_stats = []
    checkpoint_at_crash = 0
    stale_hint = None
    unavailable_root = None
    root_offline_seen = False
    cleanup_verified = False
    cancelled = False
    publication_granted = False
    admitted = False
    renewed_expiry = None
    destination_receipt = False
    publication_denied = threading.Event()
    receipt_rejected = threading.Event()
    receipt_reconciled = threading.Event()
    receipt_restart_allowed = threading.Event()
    cancelled_poll = threading.Event()
    cancelled_observers = set()
    cancelled_progress_rejected = threading.Event()

    def device_summary(device_id):
        info = devices[device_id]
        return {
            "id": device_id,
            "name": info["name"],
            "platform": "linux",
            "connection_type": "lan",
            "online": True,
            "qos_policy": dict(qos_policy),
            **({"qos_runtime": dict(runtime)} if args.playback_qos else {}),
            "lan_addrs": snapshots[device_id]["lan_addrs"],
            "roots": [{
                "id": info["root"],
                "device_id": device_id,
                "label": "Fixture",
                "root_kind": "directory",
                "relative_label_path": "fixture",
                "allow_read": device_id == "101",
                "allow_write": device_id == "102",
                "allow_delete": False,
                "available": snapshots[device_id]["roots"][0]["available"],
            }],
        }

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def reply(self, body, status=200):
            nonlocal control_bytes
            encoded = json.dumps(body).encode()
            assert len(encoded) <= 4096, "Control responses must contain metadata only"
            control_bytes += len(encoded)
            self.send_response(status)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(encoded)))
            self.end_headers()
            self.wfile.write(encoded)

        def dispatch(self):
            nonlocal control_bytes, offline_seen, root_offline_seen, publication_granted, destination_receipt, active, cancelled, admitted, playback_phase
            token = self.headers.get("Authorization", "")
            device_id = next((key for key, value in devices.items()
                              if token == f"Bearer {value['token']}"), None)
            if device_id is None:
                self.reply({"error": "unauthorized"}, 401)
                return
            length = int(self.headers.get("Content-Length", "0"))
            assert 0 <= length <= 4096, "Control plane must receive metadata only"
            raw = self.rfile.read(length)
            body = json.loads(raw) if raw else {}
            control_bytes += length
            peer = "102" if device_id == "101" else "101"
            if self.path == "/api/v1/mesh/heartbeat" and self.command == "POST":
                if expected_offline:
                    assert body["iroh_node_id"] is None and body["relay_url"] is None, "Unauthorized/untrusted relay advertised"
                    offline_seen = True
                    self.reply({"device": device_summary(device_id)})
                    return
                assert body["lan_protocol_version"] == 2
                assert len(body["lan_public_key"]) == 64 and len(body["lan_key_proof"]) == 128
                if device_id in snapshots: assert body["lan_public_key"] == snapshots[device_id]["lan_public_key"]
                if args.lan_scoped:
                    assert body["iroh_node_id"] is None
                else:
                    assert len(body["iroh_node_id"]) == 64
                if relay_url:
                    assert body["relay_url"] == relay_url, body
                else:
                    assert body["relay_url"] is None
                assert len(body["lan_addrs"]) == 1
                assert body["lan_addrs"][0].startswith("127.0.0.1:")
                report = body["roots"][0]
                if device_id == unavailable_root:
                    assert not report["available"] and report["mount_identity"] is None
                    assert report["total_bytes"] is None and report["free_bytes"] is None
                    root_offline_seen = True
                else:
                    assert report["available"] and report["mount_identity"].startswith("linux-dev-")
                    assert report["total_bytes"] > 0 and 0 <= report["free_bytes"] <= report["total_bytes"]
                if device_id in snapshots:
                    assert body["iroh_node_id"] == snapshots[device_id]["iroh_node_id"]
                assert body["quic_protocol_version"] == (None if args.lan_scoped else 3)
                if body.get("qos_sample"):
                    qos_samples.append((device_id, body["qos_sample"]))
                    if args.playback_qos:
                        lane = body["qos_sample"]["upload" if device_id == "101" else "download"]
                        if args.browser_playback_qos:
                            now = time.monotonic()
                            runtime["playback"] = "at_risk" if now < browser_risk_until else "active" if now < browser_active_until else "idle"
                            if playback_phase == 0 and device_id == "101" and lane["bytes_per_second"] > 0 and lane["reason"] == "fleet_share":
                                browser_start.set()
                            if lane["bytes_per_second"] > 0 and lane["reason"] == "music_buffer_risk":
                                assert lane["effective_bytes_per_second"] == 524288
                                risk_seen.add(device_id)
                                playback_phase = 1
                            if playback_phase == 1 and len(risk_seen) == 2 and browser_progress and runtime["playback"] == "idle":
                                playback_phase = 2
                        elif playback_phase == 0 and device_id == "101" and lane["bytes_per_second"] > 0 and lane["reason"] == "fleet_share":
                            runtime["playback"] = "at_risk"
                            playback_phase = 1
                        elif playback_phase == 1 and lane["bytes_per_second"] > 0 and lane["reason"] == "music_buffer_risk":
                            assert lane["effective_bytes_per_second"] == 524288
                            risk_seen.add(device_id)
                            if len(risk_seen) == 2:
                                runtime["playback"] = "idle"
                                playback_phase = 2
                    if args.qos_reload and qos_policy["revision"] == 1 and device_id == "101" and body["qos_sample"]["upload"]["bytes_per_second"] > 0:
                        assert not complete.is_set()
                        qos_policy.update(revision=2, upload_mib=1, download_mib=1)
                snapshots[device_id] = body
                self.reply({"device": device_summary(device_id)})
            elif self.path == "/api/v1/mesh/telegram-transfers" and self.command == "GET":
                assert length == 0
                self.reply({"data": []})
            elif self.path == "/api/v1/mesh/transfers/pending":
                jobs = []
                if cancelled:
                    cancelled_observers.add(device_id)
                    cancelled_poll.set()
                if active and not complete.is_set() and (device_id == "101" or admitted):
                    jobs = [{
                        "id": "9001",
                        "role": "source" if device_id == "101" else "dest",
                        "source_device_id": "101",
                        "source_root_id": "11",
                        "source_path": "fixture.bin",
                        "dest_device_id": "102",
                        "dest_root_id": "22",
                        "dest_path": "received.bin",
                        "peer_device_id": peer,
                        "peer_lan_addrs": [stale_hint] if stale_hint else snapshots[peer]["lan_addrs"],
                        "peer_iroh_node_id": snapshots[peer]["iroh_node_id"],
                        "peer_relay_url": snapshots[peer].get("relay_url"),
                        "size_bytes": str(len(payload)),
                        "expires_at_unix": str(expiry),
                        "expected_sha256": digest,
                        "transport_mode": mode,
                        "lan_scoped": args.lan_scoped,
                        "lan_authenticated": args.lan_scoped,
                        "local_lan_public_key": snapshots[device_id]["lan_public_key"] if args.lan_scoped else None,
                        "peer_lan_public_key": snapshots[peer]["lan_public_key"] if args.lan_scoped else None,
                        "status": "pending",
                        "transfer_ticket": "rxt_disposable_fixture_ticket",
                    }]
                self.reply({"data": jobs})
            elif self.path == "/api/v1/mesh/manifest":
                self.reply({"device": device_summary(device_id)})
                if active and device_id == "102":
                    destination_polled.set()
            elif self.path == "/api/v1/mesh/signals":
                self.reply({"data": []})
            elif self.path == "/api/v1/mesh/transfers/9001/receipt":
                assert args.receipt_recovery and device_id == "102" and publication_granted
                assert not active and not complete.is_set()
                if not receipt_restart_allowed.is_set():
                    self.reply({"error":"fixture receipt service unavailable"},503)
                    return
                assert body["root_id"] == 22
                assert body["root_identity"] == snapshots["102"]["roots"][0]["mount_identity"]
                assert body["ticket_fingerprint"] == hashlib.sha256(b"rxt_disposable_fixture_ticket").hexdigest()
                assert body["size_bytes"] == len(payload) and body["sha256"] == digest
                destination_receipt = True
                receipt_reconciled.set()
                complete.set()
                self.reply({"acknowledged": True})
            elif self.path == "/api/v1/mesh/transfers/9001/progress":
                assert body["transport_mode"] == mode
                if device_id == "102":
                    if cancelled:
                        self.reply({"error":"fixture ticket cancelled"}, 409)
                        return
                    assert admitted
                    assert body["status"] in ("publishing", "completed")
                    assert body["transferred_bytes"] == len(payload)
                    assert body["verified_sha256"] == digest
                    if body["status"] == "publishing":
                        if args.deny_publication:
                            cancelled = True
                            active = False
                            publication_denied.set()
                            self.reply({"error":"fixture cancellation won before publication"}, 409)
                            return
                        publication_granted = True
                    else:
                        assert publication_granted
                        if args.receipt_recovery:
                            active = False
                            receipt_rejected.set()
                            self.reply({"error":"fixture completion unavailable; ticket retired"},503)
                            return
                        destination_receipt = True
                    self.reply({"data": {"id":"9001","status":body["status"]}})
                    return
                assert device_id == "101"
                if cancelled:
                    assert body["status"] != "completed", "Cancelled transfer reported completion"
                    cancelled_progress_rejected.set()
                    self.reply({"error":"fixture ticket cancelled"}, 404)
                    return
                if body["status"] == "in_progress":
                    assert body["size_bytes"] == len(payload)
                    admitted = True
                progress.append(body["status"])
                if body["status"] == "completed":
                    assert publication_granted and destination_receipt
                    assert body["transferred_bytes"] == len(payload)
                    assert body["verified_sha256"] == digest
                    complete.set()
                else:
                    assert body["status"] in ("pending", "in_progress"), body
                self.reply({"data": {"id": "9001", "status": body["status"]}})
            else:
                raise AssertionError(f"Unexpected control-plane route: {self.command} {self.path}")

        def browser_request(self):
            nonlocal browser_risk_until, browser_active_until
            if self.path == "/fixture/player":
                data = b"""<!doctype html><meta name="csrf-token" content="fixture-browser"><audio id="audio" preload="none"></audio>
<script type="module">
import {watchStoragePlayback} from '/fixture/reporter.js';
const audio=document.querySelector('audio');
const source='/files/1/preview';
audio.muted=true; audio.src=source;
watchStoragePlayback(audio,source);
await audio.play();
let paused=false;
const timer=setInterval(async ()=>{
 if(paused) return;
 const state=await (await fetch('/fixture/state')).json();
 if(state.risk_seen===2 && audio.currentTime>0.25){
  paused=true; audio.pause(); clearInterval(timer);
  await fetch('/fixture/progress',{method:'POST',body:JSON.stringify({currentTime:audio.currentTime,paused:audio.paused})});
 }
},200);
</script>"""
                self.send_response(200);self.send_header("Content-Type","text/html");self.send_header("Content-Length",str(len(data)));self.end_headers();self.wfile.write(data)
            elif self.path == "/fixture/reporter.js":
                self.send_response(200);self.send_header("Content-Type","text/javascript");self.send_header("Content-Length",str(len(browser_js)));self.end_headers();self.wfile.write(browser_js)
            elif self.path == "/files/1/preview":
                self.send_response(200);self.send_header("Content-Type","audio/wav");self.send_header("X-Roxi-Music-Aware","1");self.send_header("Content-Length",str(len(browser_audio)));self.end_headers()
                if self.command == "GET":
                    # Slow startup, so the real media element runs out of playable data.
                    time.sleep(3)
                    try: self.wfile.write(browser_audio)
                    except (BrokenPipeError, ConnectionResetError): pass
            elif self.path == "/fixture/state":
                with lock: self.reply({"risk_seen":len(risk_seen)})
            elif self.path in ("/files/1/playback-feedback","/fixture/progress"):
                size=int(self.headers.get("Content-Length","0"));assert 0<size<=512
                sample=json.loads(self.rfile.read(size))
                with lock:
                    if self.path.endswith("playback-feedback"):
                        assert self.headers.get("X-CSRF-TOKEN")=="fixture-browser"
                        assert set(sample)=={"buffer_ms","wait_ms"} and all(isinstance(v,int) and 0<=v<=60000 for v in sample.values())
                        browser_feedback.append(sample)
                        if sample["buffer_ms"]<1500 or sample["wait_ms"]>=250: browser_risk_until=time.monotonic()+15
                        else: browser_active_until=time.monotonic()+15
                    else:
                        assert sample["paused"] and sample["currentTime"]>0.25
                        browser_progress.append(sample)
                self.send_response(204);self.end_headers()
            else:
                self.send_response(404);self.end_headers()

        def handle_request(self):
            if args.browser_playback_qos and (self.path.startswith("/fixture/") or self.path.startswith("/files/1/") or self.path == "/favicon.ico"):
                try: self.browser_request()
                except Exception as exc:
                    errors.append(str(exc))
                return
            with lock:
                try:
                    self.dispatch()
                except Exception as exc:
                    errors.append(str(exc))
                    self.reply({"error": "fixture assertion failed"}, 500)

        do_GET = handle_request
        do_HEAD = handle_request
        do_POST = handle_request

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        with tempfile.TemporaryDirectory(prefix="roxifile-quic-e2e-") as directory, ExitStack() as stack:
            tmp = Path(directory)
            if args.browser_playback_qos:
                # A fixture-only browser, with no personal profile or external endpoints.
                browser_log=stack.enter_context((tmp/"browser.log").open("w+"))
                browser_process=[]
                def launch_browser():
                    if browser_start.wait(40):
                        browser_process.append(subprocess.Popen([os.environ.get("CHROMIUM","chromium"),"--headless","--disable-gpu","--disable-dev-shm-usage","--disable-background-networking","--no-first-run","--autoplay-policy=no-user-gesture-required",f"--user-data-dir={tmp/'browser-profile'}",f"http://127.0.0.1:{server.server_port}/fixture/player"],stdout=browser_log,stderr=browser_log))
                launch=threading.Thread(target=launch_browser,daemon=True);launch.start()
                def stop_browser():
                    browser_start.set()
                    launch.join(timeout=3)
                    if browser_process:
                        proc=browser_process[0]
                        if proc.poll() is None:
                            proc.terminate()
                            try: proc.wait(timeout=5)
                            except subprocess.TimeoutExpired: proc.kill();proc.wait(timeout=5)
                stack.callback(stop_browser)
            roots = {}
            configs = {}
            for device_id, info in devices.items():
                roots[device_id] = tmp / f"root-{device_id}"
                roots[device_id].mkdir()
                config = tmp / f"agent-{device_id}.json"
                config.write_text(json.dumps({
                    "server_url": f"http://127.0.0.1:{server.server_port}",
                    "device_id": device_id,
                    "device_name": info["name"],
                    "auth_token": info["token"],
                }))
                config.chmod(0o600)
                configs[device_id] = config
            (roots["101"] / "fixture.bin").write_bytes(payload)

            def command(device_id, once=False, config_override=None, extra=None):
                cmd = [
                    str(agent), "serve", "--config", str(config_override or configs[device_id]),
                    "--root", f"{devices[device_id]['root']}={roots[device_id]}",
                    "--listen", "127.0.0.1:0",
                ]
                if not args.lan_scoped: cmd += ["--enable-quic"]
                if args.cancel:
                    cmd += ["--mesh-rate-mib", "1"]
                return cmd + (relay_args if extra is None else extra) + (["--once"] if once else [])

            def once(device_id, **kwargs):
                run_timeout = 180 if args.payload_mib else (90 if args.browser_playback_qos else 45)
                result = subprocess.run(command(device_id, True, **kwargs), capture_output=True, text=True, timeout=run_timeout)
                match = re.search(r"QUIC path snapshot: direct_tx_bytes=(\d+) relay_tx_bytes=(\d+)", result.stdout)
                if match:
                    resumed = re.search(r"QUIC recovery: resumed_from=(\d+) verified_bytes=(\d+)", result.stdout)
                    assert resumed and int(resumed[2]) == len(payload), result.stdout
                    path_stats.append({"direct_tx_bytes": int(match[1]), "relay_tx_bytes": int(match[2]), "resumed_from": int(resumed[1])})
                assert result.returncode == 0, (result.stdout, result.stderr)
                assert not errors, errors

            once("101")
            once("102")
            assert snapshots["101"]["lan_public_key"] != snapshots["102"]["lan_public_key"]
            assert len(list(tmp.glob("*.lan-*.key"))) == 2
            assert all(p.stat().st_mode & 0o777 == 0o600 for p in tmp.glob("*.lan-*.key"))
            if not args.lan_scoped:
                assert snapshots["101"]["iroh_node_id"] != snapshots["102"]["iroh_node_id"]
                assert len(list(tmp.glob("*.iroh-*.key"))) == 2
                assert all(p.stat().st_mode & 0o777 == 0o600 for p in tmp.glob("*.key"))
            if args.relay_mode != "disabled":
                relay = args.relay.resolve()
                assert relay.is_file(), f"Relay binary not found: {relay}"
                # Only disposable fixture certificates and keys, never use installed service secrets.
                ca, ca_key = tmp / "ca.pem", tmp / "ca.key"
                cert, key, csr = tmp / "relay.pem", tmp / "relay.key", tmp / "relay.csr"
                ext = tmp / "leaf.ext"
                ext.write_text("subjectAltName=IP:127.0.0.1\nbasicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature,keyEncipherment\nextendedKeyUsage=serverAuth\n")
                def openssl(*cmd):
                    subprocess.run(["openssl", *map(str, cmd)], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                openssl("req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
                        "-subj", "/CN=RoxiFile QA Root", "-addext", "basicConstraints=critical,CA:TRUE",
                        "-keyout", ca_key, "-out", ca)
                openssl("req", "-new", "-newkey", "rsa:2048", "-nodes", "-subj", "/CN=127.0.0.1", "-keyout", key, "-out", csr)
                openssl("x509", "-req", "-in", csr, "-CA", ca, "-CAkey", ca_key, "-CAcreateserial", "-days", "1", "-extfile", ext, "-out", cert)
                allowlist = tmp / "allowlist.txt"
                allowlist.write_text("\n".join(snapshots[id]["iroh_node_id"] for id in devices) + "\n")
                with socket.socket() as sock:
                    sock.bind(("127.0.0.1", 0))
                    tls_port = sock.getsockname()[1]
                relay_url = f"https://127.0.0.1:{tls_port}/"
                relay_cmd = [str(relay), "--public-url", relay_url, "--allowlist", str(allowlist),
                             "--http-bind", "127.0.0.1:0", "--https-bind", f"127.0.0.1:{tls_port}",
                             "--cert", str(cert), "--key", str(key)]
                if args.interrupt:
                    relay_cmd += ["--bytes-per-second", "1048576"]
                relay_args = ["--quic-relay-url", relay_url, "--quic-relay-ca", str(ca)]
                if args.relay_mode == "forced":
                    relay_args.append("--quic-relay-only")
                else:
                    # Reserve an unused UDP socket to ensure the advertised hint cannot
                    # accidentally reach the actual peer. Iroh must discover its real path.
                    stale_socket = stack.enter_context(socket.socket(socket.AF_INET, socket.SOCK_DGRAM))
                    stale_socket.bind(("127.0.0.1", 0))
                    stale_hint = f"127.0.0.1:{stale_socket.getsockname()[1]}"
                    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as sock:
                        sock.bind(("127.0.0.1", 0))
                        qad_port = sock.getsockname()[1]
                    relay_cmd += ["--qad-bind", f"127.0.0.1:{qad_port}"]
                    relay_args += ["--quic-qad-port", str(qad_port)]
                relay_log = stack.enter_context((tmp / "relay.log").open("w+"))
                relay_process = subprocess.Popen(relay_cmd, stdout=relay_log, stderr=relay_log)
                def stop_relay():
                    if relay_process.poll() is None:
                        relay_process.terminate()
                        try:
                            relay_process.wait(timeout=10)
                        except subprocess.TimeoutExpired:
                            relay_process.kill()
                            relay_process.wait(timeout=5)
                    relay_log.seek(0)
                    print(relay_log.read(), flush=True)
                stack.callback(stop_relay)
                for _ in range(100):
                    relay_log.seek(0)
                    if "RoxiFile relay ready:" in relay_log.read():
                        break
                    assert relay_process.poll() is None, "Relay exited before readiness"
                    time.sleep(0.1)
                else:
                    raise AssertionError("Relay not ready")
                # Both the TLS trust boundary and the authenticated endpoint allowlist must fail closed.
                expected_offline = True
                offline_seen = False
                once("101", extra=["--quic-relay-url", relay_url, "--quic-relay-only"])
                assert offline_seen, "Untrusted TLS relay was not tested"
                rogue_config = tmp / "rogue.json"
                rogue_config.write_bytes(configs["101"].read_bytes())
                rogue_config.chmod(0o600)
                offline_seen = False
                once("101", config_override=rogue_config, extra=["--quic-relay-url", relay_url, "--quic-relay-ca", str(ca), "--quic-relay-only"])
                assert offline_seen, "Unlisted endpoint was not tested"
                expected_offline = False
                once("101")
                once("102")
            expiry = int(time.time()) + 240
            with lock:
                active = True

            # Destination is not listening yet. This must not consume the ticket or fail terminally.
            once("101")
            assert progress == ["in_progress", "pending"], progress
            assert not (roots["102"] / "received.bin").exists()

            with (tmp / "receiver.log").open("w+") as log:
                receiver = subprocess.Popen(command("102"), stdout=log, stderr=log)
                try:
                    assert destination_polled.wait(15), "Destination did not refresh its manifest"
                    if args.receipt_recovery:
                        once("101")
                        assert receipt_rejected.is_set() and publication_granted
                        assert not destination_receipt and not complete.is_set()
                        target = roots["102"] / "received.bin"
                        assert target.read_bytes() == payload
                        inode = target.stat().st_ino
                        journals = list(roots["102"].glob(".roxifile-transfer-*/journal.json"))
                        assert len(journals) == 1
                        journal = journals[0]
                        assert not (journal.parent / "receipt.ack").exists()
                        # Restart only our disposable fixture receiver. Source stays stopped;
                        # the pending queue is empty, so no peer can send payload again.
                        receiver.kill()
                        receiver.wait(timeout=10)
                        record = json.loads(journal.read_text())
                        record["binding"]["expires_at"] = int(time.time()) - 86401
                        journal.write_text(json.dumps(record))
                        receipt_restart_allowed.set()
                        once("102")
                        assert receipt_reconciled.is_set() and destination_receipt
                        assert (journal.parent / "receipt.ack").exists()
                        once("102")
                        assert not journal.parent.exists()
                        assert target.stat().st_ino == inode and target.read_bytes() == payload
                        assert not errors, errors
                        print(json.dumps({"verified_file_bytes":len(payload),"sha256":digest,
                            "receipt_reconciled_after_restart_and_expiry":True,
                            "no_source_restart":True,"original_inode_preserved":True,
                            "receipt_cleanup_after_ack":True,"control_plane_file_payload_bytes":0,
                            "control_plane_json_bytes":control_bytes,"hosts":1},indent=2))
                        return
                    if args.deny_publication:
                        once("101")
                        assert publication_denied.is_set()
                        assert not publication_granted and not destination_receipt
                        assert not complete.is_set()
                        assert not (roots["102"] / "received.bin").exists()
                        assert not path_stats and not errors
                        assert cancelled_progress_rejected.is_set()
                        print(json.dumps({"verified_file_bytes_before_denial":len(payload),
                            "publication_denied":True,"no_final_file":True,
                            "post_cancel_progress_rejected":True,"hosts":1}, indent=2))
                        return
                    if args.cancel:
                        # Withdraw the actual fixture ticket while both real agents are transferring.
                        source = subprocess.Popen(command("101", True), stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
                        try:
                            deadline = time.monotonic() + 25
                            checkpoint = 0
                            while time.monotonic() < deadline:
                                for journal in roots["102"].glob(".roxifile-transfer-*/journal.json"):
                                    record = json.loads(journal.read_text())
                                    checkpoint = record["offset"]
                                    if 0 < checkpoint < len(payload):
                                        break
                                if 0 < checkpoint < len(payload):
                                    break
                                assert source.poll() is None, "Sender exited before cancellation"
                                time.sleep(0.01)
                            assert 0 < checkpoint < len(payload)
                            start = time.monotonic()
                            with lock:
                                cancelled = True
                                active = False
                            stdout, stderr = source.communicate(timeout=15)
                            assert source.returncode == 0, (stdout, stderr)
                            assert cancelled_poll.is_set(), "Neither agent observed ticket withdrawal"
                            assert cancelled_progress_rejected.is_set(), "Terminal ticket accepted progress"
                            assert not complete.is_set()
                            assert not (roots["102"] / "received.bin").exists()
                            assert "QUIC recovery:" not in stdout
                            assert not errors, errors
                            print(json.dumps({"cancelled_after_checkpoint_bytes": checkpoint,
                                "source_stopped_seconds": round(time.monotonic()-start,3),
                                "no_publication": True, "post_cancel_progress_rejected": True,
                                "ticket_withdrawal_observed_by": sorted(cancelled_observers),
                                "rate_limit_mib_per_second": 1, "hosts": 1}, indent=2))
                        finally:
                            if source.poll() is None:
                                source.kill()
                                source.wait(timeout=10)
                        return
                    if args.interrupt:
                        # Both PIDs belong exclusively to this temporary QA fixture.
                        with (tmp / "interrupted-source.log").open("w+") as source_log:
                            source = subprocess.Popen(command("101", True), stdout=source_log, stderr=source_log)
                            try:
                                deadline = time.monotonic() + 35
                                while time.monotonic() < deadline:
                                    for journal in roots["102"].glob(".roxifile-transfer-*/journal.json"):
                                        record = json.loads(journal.read_text())
                                        if 0 < record["offset"] < len(payload) and not record["verified"]:
                                            checkpoint_at_crash = record["offset"]
                                            break
                                    if checkpoint_at_crash:
                                        break
                                    assert source.poll() is None, "Sender exited before checkpoint"
                                    time.sleep(0.01)
                                assert checkpoint_at_crash, "No durable checkpoint before deadline"
                                receiver.kill()
                                receiver.wait(timeout=10)
                            finally:
                                if source.poll() is None:
                                    source.kill()
                                    source.wait(timeout=10)
                            assert receiver.returncode == -signal.SIGKILL
                            assert source.returncode == -signal.SIGKILL
                        assert not (roots["102"] / "received.bin").exists()
                        assert not complete.is_set()
                        with lock:
                            expiry += 600
                            renewed_expiry = expiry
                        if args.root_reconnect:
                            saved = tmp / "parked-destination"
                            original_mount_identity = snapshots["102"]["roots"][0]["mount_identity"]
                            roots["102"].rename(saved)
                            roots["102"].mkdir()
                            marker = roots["102"] / "replacement.txt"
                            marker.write_text("not the enrolled storage")
                            unavailable_root = "102"
                            root_offline_seen = False
                            once("102")
                            assert root_offline_seen, "replaced root advertised as available"
                            assert not snapshots["102"]["roots"][0]["available"]
                            assert list(roots["102"].iterdir()) == [marker]
                            marker.unlink()
                            roots["102"].rmdir()
                            saved.rename(roots["102"])
                            unavailable_root = None
                            once("102")
                            assert snapshots["102"]["roots"][0]["mount_identity"] == original_mount_identity
                            assert snapshots["102"]["roots"][0]["available"]
                        destination_polled.clear()
                        receiver = subprocess.Popen(command("102"), stdout=log, stderr=log)
                        assert destination_polled.wait(15), "Restarted destination did not refresh its manifest"
                    for _ in range(2):
                        once("101")
                        if complete.is_set():
                            break
                    assert complete.is_set(), progress
                    assert (roots["102"] / "received.bin").read_bytes() == payload
                    assert not (roots["102"] / "received.bin.roxifile.part").exists()
                    journals = list(roots["102"].glob(".roxifile-transfer-*/journal.json"))
                    assert len(journals) == 1
                    published = json.loads(journals[0].read_text())
                    assert published["published"] is not None
                    assert published["offset"] == len(payload)
                    if renewed_expiry is not None:
                        assert published["binding"]["expires_at"] == renewed_expiry
                    assert not (journals[0].parent / "payload").exists()
                    # Long benchmarks include repeated heartbeats, manifests and ticket polls.
                    # Keep the per-message caps and bound aggregate traffic by time, never file size.
                    budget = 262144 if args.browser_playback_qos else 131072
                    if args.payload_mib:
                        budget = max(budget, int((time.monotonic() - control_started) * 4096))
                    assert control_bytes < budget, (control_bytes, budget)
                    assert not errors, errors
                except BaseException:
                    log.flush()
                    log.seek(0)
                    print(log.read())
                    raise
                finally:
                    if receiver.poll() is None:
                        receiver.send_signal(signal.SIGINT)
                        try:
                            receiver.wait(timeout=10)
                        except subprocess.TimeoutExpired:
                            receiver.terminate()
                            receiver.wait(timeout=5)
            if args.root_reconnect:
                # The destination has stopped. Advance ONLY its disposable receipt's
                # expiry for deterministic maintenance without changing the host clock.
                target = roots["102"] / "received.bin"
                published_inode = target.stat().st_ino
                journal_path = journals[0]
                record = json.loads(journal_path.read_text())
                record["binding"]["expires_at"] = int(time.time()) - 86401
                journal_path.write_text(json.dumps(record))
                once("102")
                assert not journal_path.parent.exists(), "expired journal was not cleaned"
                assert target.stat().st_ino == published_inode and target.read_bytes() == payload
                cleanup_verified = True
            if args.lan_scoped:
                assert not path_stats and publication_granted and destination_receipt
                print(json.dumps({"transport":"lan_direct","scoped":True,"verified_file_bytes":len(payload),
                    "sha256":digest,"destination_publication_fenced":True,
                    "control_plane_file_payload_bytes":0,"control_plane_json_bytes":control_bytes,
                    "progress":progress,"hosts":1,"agent_processes":2},indent=2))
                return
            assert len(path_stats) == 1, path_stats
            if args.relay_mode == "forced":
                assert path_stats[0]["direct_tx_bytes"] == 0, path_stats
                assert path_stats[0]["relay_tx_bytes"] >= len(payload) - path_stats[0]["resumed_from"], path_stats
            if args.relay_mode == "disabled":
                assert path_stats[0]["relay_tx_bytes"] == 0, path_stats
                assert path_stats[0]["direct_tx_bytes"] >= len(payload), path_stats
            if args.relay_mode == "adaptive":
                assert path_stats[0]["direct_tx_bytes"] > 0, path_stats
                assert path_stats[0]["relay_tx_bytes"] > 0, path_stats
            if args.interrupt:
                assert checkpoint_at_crash > 0
                assert checkpoint_at_crash <= path_stats[0]["resumed_from"] < len(payload), path_stats
            else:
                assert path_stats[0]["resumed_from"] == 0, path_stats
            if args.qos:
                for device, direction in [("101", "upload"), ("102", "download")]:
                    if args.qos_reload:
                        old = [sample[direction] for owner, sample in qos_samples if owner == device and sample["revision"] == 1 and sample[direction]["bytes_per_second"] > 0]
                        # Source report triggers the revision; destination may see it before its first positive report.
                        if device == "101":
                            assert old and old[0]["effective_bytes_per_second"] == 2097152, old
                    measured = [sample[direction] for owner, sample in qos_samples if owner == device and sample["revision"] == qos_policy["revision"] and sample[direction]["bytes_per_second"] > 0]
                    assert measured, (device, qos_samples)
                    assert all(sample["effective_bytes_per_second"] == 1048576 and sample["reason"] == "central_limit" and sample["paced"] for sample in measured), measured
                    assert all(sample["bytes_per_second"] <= 1100000 for sample in measured), measured
            if args.browser_playback_qos:
                assert browser_progress and browser_feedback, (browser_progress,browser_feedback)
                assert any(s["buffer_ms"]<1500 or s["wait_ms"]>=250 for s in browser_feedback)
            if args.playback_qos:
                assert playback_phase == 2 and risk_seen == {"101","102"}, (playback_phase, qos_samples)
                for device, direction in [("101","upload"),("102","download")]:
                    lanes = [sample[direction] for owner,sample in qos_samples if owner == device and sample[direction]["bytes_per_second"] > 0]
                    reasons = [lane["reason"] for lane in lanes]
                    assert "music_buffer_risk" in reasons and "fleet_share" in reasons[reasons.index("music_buffer_risk")+1:], (device, lanes)
            print(json.dumps({
                "playback_qos": args.playback_qos,
                "browser_playback_qos": args.browser_playback_qos,
                "browser_feedback": browser_feedback,
                "browser_progress": browser_progress,
                "qos_samples": qos_samples if args.qos or args.playback_qos else [],
                "qos_policy_reload": args.qos_reload and qos_policy["revision"] == 2,
                "verified_file_bytes": len(payload),
                "sha256": digest,
                "control_plane_json_bytes": control_bytes,
                "progress": progress,
                "stable_distinct_identities": True,
                "relay": args.relay_mode,
                "control_plane_file_payload_bytes": 0,
                "destination_publication_fenced": publication_granted and destination_receipt,
                "renewed_lease_preserved_checkpoint": renewed_expiry is not None,
                "quic_path_snapshot": path_stats[0],
                "tls_and_allowlist_denials": args.relay_mode != "disabled",
                "stale_direct_hint": stale_hint is not None,
                "checkpoint_before_sigkill": checkpoint_at_crash,
                "agent_process_crash_recovery": args.interrupt,
                "root_reconnect_verified": root_offline_seen and args.root_reconnect,
                "expired_receipt_cleanup_preserved_file": cleanup_verified,
                "hosts": 1,
                "agent_processes": 2,
            }, indent=2))
    finally:
        server.shutdown()
        server.server_close()
        thread.join(timeout=5)


if __name__ == "__main__":
    main()
