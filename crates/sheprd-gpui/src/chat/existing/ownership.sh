# Optional Linux evidence for a picker-resumed Codex in an already verified PID.
# Find matching descriptors in one process; never scan arbitrary session files.
herdr_owner_inventory() {
  { find /proc/{pid}/fd -mindepth 1 -maxdepth 1 -type l \
      \( -lname '*/thread-writer-locks/*.lock' -o -lname '*/sessions/*/rollout-*.jsonl' \) \
      -printf '%f\n' 2>/dev/null || printf 'error\n'; } | head -n 65 | sort -n
}
herdr_owner_base64() { base64 | tr -d '\n'; }
herdr_owner_proof() {
  herdr_owner_before=$(herdr_owner_inventory)
  set -- $herdr_owner_before
  [ "$#" -gt 0 ] && [ "$#" -le 64 ] || return
  printf 'ownership-v1\n'
  for herdr_owner_fd in $herdr_owner_before; do
    case "$herdr_owner_fd" in ''|*[!0-9]*) return;; esac
    herdr_owner_path=$(readlink "/proc/{pid}/fd/$herdr_owner_fd") || return
    [ -f "/proc/{pid}/fd/$herdr_owner_fd" ] || return
    case "$herdr_owner_path" in
      */thread-writer-locks/*.lock) herdr_owner_kind=L;;
      */sessions/*/rollout-*.jsonl) herdr_owner_kind=T;;
      *) return;;
    esac
    printf '%s %s ' "$herdr_owner_kind" "$herdr_owner_fd"
    printf '%s' "$herdr_owner_path" | herdr_owner_base64
    printf ' '
    if [ "$herdr_owner_kind" = L ]; then
      head -c 4097 "/proc/{pid}/fdinfo/$herdr_owner_fd" | herdr_owner_base64
    else
      # A large or incomplete first record is rejected by the Rust reader.
      head -c 65537 "/proc/{pid}/fd/$herdr_owner_fd" | head -n 1 | herdr_owner_base64
    fi
    printf '\n'
    [ "$herdr_owner_path" = "$(readlink "/proc/{pid}/fd/$herdr_owner_fd")" ] || return
  done
  [ "$herdr_owner_before" = "$(herdr_owner_inventory)" ] || return
  # Recheck paths and held locks after all records have been read.
  for herdr_owner_fd in $herdr_owner_before; do
    herdr_owner_path=$(readlink "/proc/{pid}/fd/$herdr_owner_fd") || return
    printf 'V %s ' "$herdr_owner_fd"
    printf '%s' "$herdr_owner_path" | herdr_owner_base64
    case "$herdr_owner_path" in
      */thread-writer-locks/*.lock)
        printf ' '
        head -c 4097 "/proc/{pid}/fdinfo/$herdr_owner_fd" | herdr_owner_base64;;
    esac
    printf '\n'
  done
  IFS= read -r herdr_owner_stat < /proc/{pid}/stat || return
  herdr_owner_fields=${herdr_owner_stat##*) }
  set -- $herdr_owner_fields
  [ "$#" -ge 20 ] || return
  printf 'stat %s %s %s\n' "$2" "$3" "${20}"
}
# Do not let a large optional proof consume another pane's metadata budget.
{ herdr_owner_proof 2>/dev/null || :; } | head -c {limit}
