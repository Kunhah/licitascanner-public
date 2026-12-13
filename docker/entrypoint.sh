#!/bin/sh
# Sem argumentos: executa o licitascanner todo dia às RUN_AT (HH:MM, fuso TZ),
# com as opções de LICITASCANNER_ARGS. Com argumentos: execução única, ex.:
#   docker compose run --rm licitascanner --notify-dry-run
set -u

if [ "$#" -gt 0 ]; then
    exec licitascanner "$@"
fi

case "$RUN_AT" in
    [0-2][0-9]:[0-5][0-9]) ;;
    *) echo "RUN_AT inválido: '$RUN_AT' (use HH:MM)" >&2; exit 64 ;;
esac

run() {
    echo "[$(date '+%F %T')] iniciando: licitascanner $LICITASCANNER_ARGS"
    # shellcheck disable=SC2086 # as opções são separadas por espaço de propósito
    licitascanner $LICITASCANNER_ARGS
    rc=$?
    echo "[$(date '+%F %T')] fim (código $rc)"
}

# WEB=true sobe a interface junto do agendamento, no mesmo banco de /data.
web_pid=""
if [ "${WEB:-false}" = "true" ]; then
    licitascanner --serve --host 0.0.0.0 --port "${WEB_PORT:-8080}" &
    web_pid=$!
fi

trap '[ -n "$web_pid" ] && kill "$web_pid" 2>/dev/null; exit 0' TERM INT

[ "$RUN_ON_START" = "true" ] && run

target=$(( ${RUN_AT%%:*} * 3600 + ${RUN_AT##*:} * 60 ))
while :; do
    set -- $(date '+%H %M %S')
    now=$(( ${1#0} * 3600 + ${2#0} * 60 + ${3#0} ))
    wait_s=$(( (target - now + 86400) % 86400 ))
    [ "$wait_s" -eq 0 ] && wait_s=86400
    echo "próxima execução às $RUN_AT ($TZ), em ${wait_s}s"
    # sleep em segundo plano para o SIGTERM do docker stop ser atendido na hora
    sleep "$wait_s" & wait $!
    run
done
