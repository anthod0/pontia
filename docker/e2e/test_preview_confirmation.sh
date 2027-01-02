#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/../.."

edge_state() {
  scripts/docker-e2e compose exec -T cloud ../node_modules/.bin/wrangler d1 execute DB \
    --local --persist-to /state --json --command "$1" | jq -e '.[0].results'
}

confirm_preview() {
  local scope=$1 host=$2
  edge_state "UPDATE edges SET access_scope='$scope', tunnel_url='wss://$host/tunnel', preview_enabled=0
              WHERE name='docker-e2e' RETURNING preview_enabled" |
    jq -e '. == [{"preview_enabled": 0}]'

  scripts/docker-e2e compose exec -T edge sh -ec '
    read -r credential < /etc/pontia/edge/credential
    printf "Authorization: Bearer %s\n" "$credential" |
      curl --fail-with-body --silent --show-error --header @- \
        --json "{\"preview_base_hostname\":\"docker-e2e.pontia.run\"}" \
        https://pontia.dev/api/edge/preview/confirm
  ' | jq -e '.preview_base_hostname == "docker-e2e.pontia.run"'

  edge_state "SELECT preview_enabled FROM edges
              WHERE tunnel_url='wss://$host/tunnel'" |
    jq -e '. == [{"preview_enabled": 1}]'
}

confirm_preview public docker-e2e.edge.pontia.dev
confirm_preview private docker-e2e.edge.pontia.dev
confirm_preview public cn-north-2.pontia.cn
