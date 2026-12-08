#!/usr/bin/env bash
set -euo pipefail

cd mobile

dart format .

fvm flutter pub get --enforce-lockfile
fvm flutter analyze
fvm flutter test
