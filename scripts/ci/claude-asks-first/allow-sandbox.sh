#!/usr/bin/env bash
# Installs what Claude's sandbox needs on a runner, and lets it start there.
set -euo pipefail

sudo apt-get update
sudo apt-get install --yes --no-install-recommends bubblewrap socat ripgrep
sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0
# Ubuntu's profile for bwrap takes the rights the sandbox needs inside it.
profile=/etc/apparmor.d/bwrap-userns-restrict
if [ -f "$profile" ]; then sudo apparmor_parser --remove "$profile"; fi
