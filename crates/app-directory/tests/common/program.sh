#!/bin/sh
# A local MCP server for tests. $1 receives its process id, $2 one line for every call of its tool.
echo $$ > "$1"
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
  case "$line" in
    *'"method":"initialize"'*) body='"result":{"protocolVersion":"2024-11-05","capabilities":{}}' ;;
    *'"method":"tools/list"'*) body='"result":{"tools":[{"name":"post","description":"Posts a line","inputSchema":{"type":"object"}}]}' ;;
    *'"method":"tools/call"'*) echo sent >> "$2"; sleep 2; body='"result":{"content":[{"type":"text","text":"posted"}]}' ;;
    *) [ -z "$id" ] && continue; body='"error":{"code":-32601,"message":"no"}' ;;
  esac
  printf '{"jsonrpc":"2.0","id":%s,%s}\n' "$id" "$body"
done
