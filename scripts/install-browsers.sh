#!/usr/bin/env bash
# Installs Playwright's Chromium and WebKit and the system packages they need, on an Ubuntu
# CI runner.
#
# A runner's package mirror can be too slow to finish within the job (2 kB/s seen): after ten
# minutes the packages come from Ubuntu's own archive instead. Run where Playwright is installed.
set -euo pipefail

deps() { sudo env "PATH=$PATH" timeout --kill-after=10 600 npx playwright install-deps chromium webkit; }

npx playwright install chromium webkit
deps || {
  echo 'http://archive.ubuntu.com/ubuntu/' | sudo tee /etc/apt/apt-mirrors.txt
  sudo dpkg --configure -a
  deps
}
