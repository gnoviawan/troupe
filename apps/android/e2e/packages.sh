#!/usr/bin/env bash
# packages.sh <package>...: installs packages on a runner of the CI. The package server next to the runners is at
# times so slow that these 56 MB take 12 of a job's minutes. It gets two minutes for the lists and the packages
# together. Then Ubuntu's own server gets ten, and what is there already stays.
set -euo pipefail
fetch() { sudo timeout "$1" bash -c 'apt-get update && apt-get install -y --download-only "$@"' fetch "${@:2}"; }
fetch "${PACKAGES_LIMIT:-120}" "$@" || {
  echo "::warning::The package server of the runner was too slow. Asking Ubuntu's own."
  sudo sed -i '/azure/d' /etc/apt/apt-mirrors.txt
  fetch 600 "$@"
}
sudo apt-get install -y "$@"
