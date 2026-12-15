# Perch : alerte « commande terminée » dans l'encoche, pour bash et zsh (machine distante ou WSL).
# Installation : copier ce fichier sur la machine puis ajouter à ~/.bashrc ou ~/.zshrc :
#     source ~/perch-notify.sh
# Côté Windows, le port doit être transféré par SSH (voir README, « Commande terminée »).
# Réglages : PERCH_NOTIFY_MIN (secondes, 30 par défaut), PERCH_NOTIFY_PORT (47822).
PERCH_NOTIFY_MIN=${PERCH_NOTIFY_MIN:-30}
PERCH_NOTIFY_PORT=${PERCH_NOTIFY_PORT:-47822}

__perch_json() { printf '%s' "$1" | tr -d '\000-\037' | sed -e 's/\\/\\\\/g' -e 's/"/\\"/g'; }
__perch_send() { # commande, code, secondes
  command -v curl >/dev/null 2>&1 || return 0
  local body
  body="{\"cmd\":\"$(__perch_json "$1")\",\"code\":$2,\"secs\":$3,\"host\":\"$(__perch_json "$(hostname -s 2>/dev/null || hostname)")\"}"
  ( curl -s -m 2 -X POST "http://127.0.0.1:${PERCH_NOTIFY_PORT}/notify" -H 'X-WLP: 1' -H 'Content-Type: application/json' --data "$body" >/dev/null 2>&1 & ) 2>/dev/null
}

if [ -n "$ZSH_VERSION" ]; then
  __perch_pre() { __perch_cmd=$1; __perch_t0=$SECONDS; }
  __perch_post() {
    local c=$?
    [ -n "$__perch_t0" ] || return 0
    local d=$((SECONDS - __perch_t0)); __perch_t0=
    [ "$d" -ge "$PERCH_NOTIFY_MIN" ] && __perch_send "$__perch_cmd" "$c" "$d"
    return 0
  }
  autoload -Uz add-zsh-hook
  add-zsh-hook preexec __perch_pre
  add-zsh-hook precmd __perch_post
elif [ -n "$BASH_VERSION" ]; then
  # le piège DEBUG ne note que la première commande tapée après l'invite (__perch_arm)
  __perch_pre() { [ "$__perch_ready" = 1 ] || return 0; __perch_ready=0; __perch_cmd=$BASH_COMMAND; __perch_t0=$SECONDS; }
  __perch_post() {
    local c=$?
    if [ -n "$__perch_t0" ]; then
      local d=$((SECONDS - __perch_t0)) h
      # la ligne entière si l'historique est actif (sinon la première commande)
      h=$(HISTTIMEFORMAT= history 1 2>/dev/null | sed 's/^ *[0-9]* *//')
      [ -n "$h" ] && __perch_cmd=$h
      [ "$d" -ge "$PERCH_NOTIFY_MIN" ] && __perch_send "$__perch_cmd" "$c" "$d"
    fi
    __perch_t0=
    return $c
  }
  __perch_arm() { __perch_ready=1; }
  trap '__perch_pre' DEBUG
  PROMPT_COMMAND="__perch_post${PROMPT_COMMAND:+; $PROMPT_COMMAND}; __perch_arm"
fi
