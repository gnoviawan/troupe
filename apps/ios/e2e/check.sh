#!/usr/bin/env bash
# What AppTests asks of the computer, without a phone. It runs on Linux, before a Mac spends an hour on the app.
# Env: TROUPE_SERVER_BIN, OUT (for the logs).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=computer.sh
source "$here/computer.sh"
# As on a Mac.
ln -s "$(mktemp -d)" "$OUT.tmp"
export TMPDIR="$OUT.tmp"
start_computer "$OUT"
cat "$OUT/fixture.log"

ask() { curl -fsS -m 40 -X POST "$COMPUTER$1"; }

ask "/tour/seed?stage=full" >/dev/null
for _ in $(seq 1 90); do
  state="$(ask /tour/state)"
  [[ "$state" == *'"busy":true'* ]] || break
  sleep 1
done
echo "$state"
[[ "$state" == *'"busy":false'* && "$state" != *'"error":"'* ]] || { echo "::error::The chats were not ready"; exit 1; }

link="$(ask /pair | bun -e 'console.log(JSON.parse(await Bun.stdin.text()).link)')"
[[ "$link" == http://127.0.0.1:8188/* ]] || { echo "::error::The pairing link leads elsewhere: ${link%%#*}"; exit 1; }
curl -fsS -m 10 -o /dev/null http://127.0.0.1:8188/ || { echo "::error::Nothing answers where the link leads"; exit 1; }

# The question of the walk, put to the agent itself.
answer="$({
  echo '{"jsonrpc":"2.0","id":1,"method":"session/prompt","params":{"sessionId":"s","prompt":[{"type":"text","text":"How does it follow the phone?"}]}}'
  sleep 12
} | bun "$here/../../android/e2e/tour-agent.ts")"
chunks="$(grep -c agent_message_chunk <<<"$answer")"
echo "The answer comes in $chunks parts"
[[ "$chunks" -gt 40 && "$answer" == *'"stopReason":"end_turn"'* ]] || { echo "::error::The agent did not answer word by word"; echo "$answer" | tail -3; exit 1; }
