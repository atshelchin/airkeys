#!/bin/bash
# "Nothing stored", on iOS: after the UI tests have typed the test phrase and opened the wallet,
# no file in the app's data container holds a word of it.
#
#   scripts/check-storage.sh [simulator id]      (default: the booted one)
set -euo pipefail
device=${1:-booted}
data=$(xcrun simctl get_app_container "$device" app.airkeys data)
echo "the app's data: $data"
find "$data" -type f | sed "s|$data/||"
# the test phrase's words; a file holding any of them fails the check
if grep -rIal --binary-files=text -e abandon "$data"; then
	echo "FAIL: a file above holds the phrase" >&2
	exit 1
fi
echo "ok: no file holds the phrase"
