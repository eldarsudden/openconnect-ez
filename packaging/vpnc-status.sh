#!/bin/sh
# Keep the upstream network script unchanged and emit per-session state frames.
set -u
script=$1
token=$2
shift 2
# Assignments are generated and validated by the GUI, then individually quoted.
# Apply them on every hook, including cleanup, so server values never replace
# the profile snapshot during reconnect or disconnect.
for assignment in "$@"; do
    case "$assignment" in
        CISCO_SPLIT_INC=*|CISCO_SPLIT_INC_[0-9]*_ADDR=*|CISCO_SPLIT_INC_[0-9]*_MASK=*|CISCO_SPLIT_INC_[0-9]*_MASKLEN=*|CISCO_SPLIT_EXC=0|CISCO_IPV6_SPLIT_INC=*|CISCO_IPV6_SPLIT_INC_[0-9]*_ADDR=*|CISCO_IPV6_SPLIT_INC_[0-9]*_MASKLEN=*|CISCO_IPV6_SPLIT_EXC=0|INTERNAL_IP4_DNS=*|INTERNAL_IP6_DNS=*|CISCO_DEF_DOMAIN=*|CISCO_SPLIT_DNS=*) export "$assignment" ;;
        *) exit 2 ;;
    esac
done
emit() { printf '\036OC_EZ_%s:%s\037\n' "$token" "$1" >&2; }
case "${reason-}" in
    attempt-reconnect) emit reconnecting ;;
    disconnect) emit stopping ;;
esac
"$script"
result=$?
if [ "$result" -ne 0 ]; then
    emit failed
    exit "$result"
fi
case "${reason-}" in
    connect|reconnect) emit connected ;;
    disconnect) emit disconnected ;;
esac
exit 0
