#!/usr/bin/env bash
# The system packages Locus is built with, on Ubuntu 22.04 or newer. CI runs it as it is; the same
# list is in CONTRIBUTING.md.
set -euo pipefail
sudo apt-get update -qq
sudo apt-get install -y -qq --no-install-recommends clang cmake pkg-config \
  libfontconfig-dev libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libx11-xcb-dev libssl-dev
