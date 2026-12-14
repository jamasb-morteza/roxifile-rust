#!/usr/bin/env bash
# Reproducible local release builder and packager for Linux server + Mesh agent.
set -euo pipefail

cd "$(dirname "$0")/.."
umask 022

echo "[1/4] Building production Vite+ frontend bundle..."
npm run build

echo "[2/4] Building locked optimized Linux binaries..."
cargo build --release --locked --offline --bin roxifile-rust --features grammers-client
cargo build --release --locked --offline -p roxifile-mesh-agent

mkdir -p dist
rm -rf dist/roxifile-server-linux-x86_64 dist/roxifile-mesh-agent-linux-x86_64

echo "[3/4] Packaging dist/roxifile-server-linux-x86_64.tar.gz..."
mkdir -p dist/roxifile-server-linux-x86_64/public \
    dist/roxifile-server-linux-x86_64/deploy/env \
    dist/roxifile-server-linux-x86_64/deploy/systemd \
    dist/roxifile-server-linux-x86_64/scripts
cp target/release/roxifile-rust dist/roxifile-server-linux-x86_64/
cp public/favicon.ico public/manifest.webmanifest public/sw.js dist/roxifile-server-linux-x86_64/public/
cp -R public/build dist/roxifile-server-linux-x86_64/public/
cp deploy/Caddyfile dist/roxifile-server-linux-x86_64/deploy/
cp deploy/env/roxifile.prod.env.example dist/roxifile-server-linux-x86_64/deploy/env/
cp deploy/systemd/*.service deploy/systemd/*.timer dist/roxifile-server-linux-x86_64/deploy/systemd/
cp scripts/backup-postgres.sh dist/roxifile-server-linux-x86_64/scripts/
cp .env.example dist/roxifile-server-linux-x86_64/
tar -C dist -czf dist/roxifile-server-linux-x86_64.tar.gz roxifile-server-linux-x86_64

echo "[4/4] Packaging dist/roxifile-mesh-agent-linux-x86_64.tar.gz..."
mkdir -p dist/roxifile-mesh-agent-linux-x86_64
cp target/release/roxifile-mesh-agent dist/roxifile-mesh-agent-linux-x86_64/
cp deploy/systemd/roxifile-mesh-agent.service dist/roxifile-mesh-agent-linux-x86_64/
tar -C dist -czf dist/roxifile-mesh-agent-linux-x86_64.tar.gz roxifile-mesh-agent-linux-x86_64

(
    cd dist
    sha256sum roxifile-server-linux-x86_64.tar.gz >roxifile-server-linux-x86_64.tar.gz.sha256
    sha256sum roxifile-mesh-agent-linux-x86_64.tar.gz >roxifile-mesh-agent-linux-x86_64.tar.gz.sha256
    sha256sum -c roxifile-server-linux-x86_64.tar.gz.sha256 roxifile-mesh-agent-linux-x86_64.tar.gz.sha256
)

ls -lh dist/*.tar.gz dist/*.sha256
echo "PASS: Release server and agent archives built and checksummed under dist/."
