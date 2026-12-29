#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."

command -v jq >/dev/null || { echo "jq is required (brew install jq)"; exit 1; }

SOURCE="https://raw.githubusercontent.com/BerriAI/litellm/main/model_prices_and_context_window.json"
TARGET="crates/core/data/litellm_prices.json"
KEEP_ONLY_PRICES_THE_APP_READS='
  def is_price_key: test("^(input_cost_per_token|output_cost_per_token|cache_read_input_token_cost|cache_creation_input_token_cost|cache_creation_input_token_cost_above_1hr)(_above_[0-9]+k?_tokens)?$");
  del(.sample_spec)
  | map_values(if type == "object" then with_entries(select((.key | is_price_key) and (.value | type == "number"))) else {} end)
'
COUNT_PRICED_MODELS='[.[] | select(.input_cost_per_token and .output_cost_per_token)] | length'

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

curl -fsSL -o "$WORK/full.json" "$SOURCE"
jq -S "$KEEP_ONLY_PRICES_THE_APP_READS" "$WORK/full.json" > "$WORK/prices.json"

BEFORE="$(jq "$COUNT_PRICED_MODELS" "$TARGET")"
AFTER="$(jq "$COUNT_PRICED_MODELS" "$WORK/prices.json")"
if [ "${AFTER:-0}" -lt $((BEFORE * 9 / 10)) ]; then
  echo "The new list has prices for ${AFTER:-0} models, the current one for $BEFORE. Nothing changed."
  exit 1
fi

cp "$WORK/prices.json" "$TARGET"
echo "$TARGET: prices for $AFTER models, before $BEFORE"
echo "Check changed prices against the provider's own page before you commit."
