#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-only
# Tries the installed Flatpak through the program a person starts, not through commands of the check's own
# (ADR 0017 item 13). Needs the Flatpak installed for this account, a session bus and a display:
#   sh packaging/flatpak/check.sh                                    on a desktop
#   dbus-run-session -- xvfb-run -a sh packaging/flatpak/check.sh    where there is none, as packages.yml does
# Each try starts Shellglow with a new, empty data folder and one thing to do, waits for a file the computer's
# shell writes, and ends the app with `flatpak kill` before the next (one Shellglow for an account, ADR 0057):
#   (a) --exec: the tab's shell is the account's own, on the computer outside the sandbox, with a terminal
#   (b) a policy of root's that turns local shells off: no shell, while the app runs on
#   (c) the same file owned by this account: not used, so the shell opens. (b) and (c) are each other's control
#   (d) a script file: run by the computer's bash
#   (e) what a tab started is gone a few seconds after the app, also when it ignores its terminal's hang-up
#
# It asks sudo for (b) and (c): it writes /etc/shellglow/policies/managed/check.json, and takes that file and the
# folders it made away again on every way out. It refuses to run as root, where a managed policy is there already,
# beside another Shellglow, and in an account whose Flatpak has a vault: the vault is the account's, whatever the
# data folder. Only made-up data.
set -eu
app=io.github.acebear17.Shellglow
etc=/etc/shellglow
policies=$etc/policies
policy=$policies/managed/check.json
me=$(id -u)

work=""
running=""
policy_made=""
folders_made=""
sleeps=""

fail() {
    echo "::error::$*" >&2
    exit 1
}

# Whether the app is running, as Flatpak sees it.
listed() {
    flatpak ps --columns=application 2> /dev/null | awk -v app="$app" '$1 == app { found = 1 } END { exit !found }'
}

# The policy file and the folders made for it, away again.
policy_away() {
    if [ -n "$policy_made" ]; then
        sudo rm -f "$policy" || echo "::error::couldn't remove $policy: remove it by hand" >&2
        policy_made=""
    fi
    # Deepest first, and only while empty: what somebody else put there meanwhile stays.
    for folder in $folders_made; do
        if [ -d "$folder" ] && ! sudo rmdir "$folder"; then echo "::warning::left $folder, which isn't empty" >&2; fi
    done
    folders_made=""
}

cleanup() {
    code=$?
    trap - EXIT INT TERM HUP
    # Only an app this check started: it refuses to begin beside another.
    if [ -n "$running" ]; then flatpak kill "$app" 2> /dev/null || true; fi
    for number in $sleeps; do pkill -u "$me" -fx "sleep $number" 2> /dev/null || true; done
    policy_away
    if [ -n "$work" ]; then rm -rf "$work"; fi
    exit "$code"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
trap 'exit 129' HUP

[ "$me" != 0 ] || fail "run it as the account the Flatpak is installed for, not as root: it asks sudo itself"
command -v flatpak > /dev/null || fail "flatpak isn't installed"
flatpak info "$app" > /dev/null 2>&1 || fail "the Flatpak $app isn't installed for this account"
[ -n "${DBUS_SESSION_BUS_ADDRESS:-}" ] || [ -S "${XDG_RUNTIME_DIR:-/run/user/$me}/bus" ] \
    || fail "no session bus, which the Flatpak needs to start anything on the computer: run it inside dbus-run-session"
[ -n "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ] || fail "no display for the window: run it inside xvfb-run -a"
if listed || pgrep -u "$me" -x shellglow > /dev/null; then
    fail "close Shellglow first: only one runs for an account, and this check ends the one it finds"
fi

# The account's home folder and shell as the computer's user database has them, which is where Shellglow asks.
home=$(getent passwd "$me" | cut -d: -f6)
shell=$(getent passwd "$me" | cut -d: -f7)
shell=${shell:-${SHELL:-}}
[ -d "$home" ] || fail "couldn't tell this account's home folder"
case "${shell##*/}" in
sh | bash | dash | zsh | ksh | mksh | ash) ;;
*) fail "this account's shell is '$shell': the check types sh commands, so it needs sh, bash, dash, zsh or ksh" ;;
esac
if [ -e "$home/.var/app/$app/data/shellglow/vault.sgv" ]; then
    fail "this account's Flatpak has a Shellglow vault: run the check in another account or a virtual machine"
fi

# A policy that is there already would change what every try shows, and isn't this check's to move.
for part in "$etc" "$policies" "$policies/managed"; do
    [ ! -L "$part" ] || fail "$part is a link: the Flatpak can't read a policy through one"
done
if [ -d "$policies/managed" ]; then
    found=$(sudo ls -A "$policies/managed") || fail "couldn't look into $policies/managed"
    [ -z "$found" ] || fail "this computer has a managed policy already ($policies/managed): run the check elsewhere"
    [ "$(stat -c '%u' "$policies/managed")" = 0 ] || fail "$policies/managed isn't root's"
    [ -z "$(find "$policies/managed" -maxdepth 0 -perm /022)" ] || fail "$policies/managed can be changed by others than root"
fi

# Under the home folder, which the sandbox sees by the same name: not /tmp, of which it has its own.
work=$(mktemp -d "$home/shellglow-check.XXXXXX")
case "$work" in
*[!A-Za-z0-9_./-]*) fail "the check types '$work' into a shell as it is: only letters, digits, '.', '_' and '-' can be in it" ;;
esac

# What the computer's shell is asked to run in a tab. $1: the file to write, whole or not at all. $2: the shell's
# own name for itself.
cat > "$work/probe.sh" << 'EOF'
if [ -e /.flatpak-info ]; then echo "sandbox=yes"; else echo "sandbox=no"; fi > "$1.part"
echo "terminal=$(tty 2> /dev/null || true)" >> "$1.part"
echo "shell=$2" >> "$1.part"
mv "$1.part" "$1"
EOF

# Starts the app in the background with a new data folder. $1: the name of the try, then what it is to do.
start() {
    try=$1
    shift
    mkdir "$work/profile-$try"
    flatpak run "$app" --profile "$work/profile-$try" "$@" > "$work/$try.log" 2>&1 &
    running=$!
}

# Ends the app, the only way a command line has, and waits until nothing of it is left.
stop() {
    flatpak kill "$app" 2> /dev/null || true
    left=0
    while listed; do
        if [ "$left" -ge 20 ]; then
            kill -KILL "$running" 2> /dev/null || true
            fail "the app was still running 20 seconds after flatpak kill"
        fi
        sleep 1
        left=$((left + 1))
    done
    wait "$running" 2> /dev/null || true
    running=""
}

# Waits for a file, $2 seconds at most, and leaves in `took` how many it took.
appears() {
    took=0
    until [ -e "$1" ]; do
        [ "$took" -lt "$2" ] || return 1
        sleep 1
        took=$((took + 1))
    done
}

# What the app itself said in a try, for whoever reads a failure: a command that never ran, or a tab that was
# refused, shows in the window and nowhere else.
said() {
    echo "--- what the app said in ($1):" >&2
    sed 's/^/    /' "$work/$1.log" >&2 || true
    echo "--- flatpak ps:" >&2
    flatpak ps >&2 || true
}

# One line of what a tab wrote. $1: the try, $2: the name.
wrote() { sed -n "s/^$2=//p" "$work/$1.out"; }

# What is typed into the tab: the probe, the file of the try, and the shell's name for itself ($0, read there).
# shellcheck disable=SC2016 # expanded by the shell in the tab, not here
typed() { printf 'sh %s/probe.sh %s/%s.out "$0"' "$work" "$work" "$1"; }

echo "(a) a local tab opens this account's shell on the computer"
start a --exec "$(typed a)"
if ! appears "$work/a.out" 30; then
    stop
    said a
    fail "(a) the command given with --exec wrote nothing within 30 seconds"
fi
first=$took
stop
sed 's/^/    /' "$work/a.out"
if [ "$(wrote a sandbox)" != no ]; then
    said a
    fail "(a) the tab's shell runs inside the sandbox"
fi
case "$(wrote a terminal)" in
/dev/*) ;;
*)
    said a
    fail "(a) the tab's shell has no terminal"
    ;;
esac
if [ "$(wrote a shell)" != "$shell" ]; then
    said a
    fail "(a) the tab's shell is '$(wrote a shell)', not this account's '$shell'"
fi
echo "    after $first s"

# "No file" counts only after three times as long as the file took in (a), and 20 seconds at least.
patience=$((first * 3))
[ "$patience" -ge 20 ] || patience=20

# The check of (b): given a command to run in a tab, the app writes nothing in `patience` seconds and is still
# running then. 0: so it was. 1: the file was written. 2: the app had ended, which shows nothing.
shell_refused() {
    start "$1" --exec "$(typed "$1")"
    if appears "$work/$1.out" "$patience"; then
        stop
        return 1
    fi
    if listed; then
        stop
        return 0
    fi
    stop
    return 2
}

echo "(b) root's policy that turns local shells off is obeyed"
printf '%s\n' '{"sessions.disable_local_shell": true}' > "$work/check.json"
for folder in "$etc" "$policies" "$policies/managed"; do
    if [ ! -d "$folder" ]; then
        folders_made="$folder $folders_made"
        sudo install -d -m 755 -o root -g root "$folder"
    fi
done
policy_made=yes
sudo install -m 644 -o root -g root "$work/check.json" "$policy"
result=0
shell_refused b || result=$?
case "$result" in
0) echo "    no shell in $patience s, and the app ran on" ;;
1)
    said b
    fail "(b) a shell opened although root's policy turns local shells off"
    ;;
*)
    said b
    fail "(b) the app ended by itself, so the missing file shows nothing"
    ;;
esac

# The check of (b) once more, where it has to fail: the same file isn't root's any more, so it isn't used.
echo "(c) the same policy owned by this account is not used"
sudo chown "$me" "$policy"
result=0
shell_refused c || result=$?
case "$result" in
1) echo "    the shell opened after $took s" ;;
0)
    said c
    fail "(c) a policy file that isn't root's was obeyed"
    ;;
*)
    said c
    fail "(c) the app ended by itself"
    ;;
esac
policy_away

echo "(d) a script file is run by the computer's bash"
cat > "$work/d.sh" << EOF
if [ -e /.flatpak-info ]; then echo "sandbox=yes"; else echo "sandbox=no"; fi > $work/d.out.part
echo "bash=\${BASH:-}" >> $work/d.out.part
mv $work/d.out.part $work/d.out
EOF
start d "$work/d.sh"
if ! appears "$work/d.out" 30; then
    stop
    said d
    fail "(d) the script file wrote nothing within 30 seconds"
fi
stop
sed 's/^/    /' "$work/d.out"
if [ "$(wrote d sandbox)" != no ]; then
    said d
    fail "(d) the script ran inside the sandbox"
fi
case "$(wrote d bash)" in
/*) ;;
*)
    said d
    fail "(d) the script wasn't run by bash"
    ;;
esac

# $1: the try. $2: the number `sleep` is given, which nothing else on the computer is waiting for. $3: what is
# typed into the tab.
ends_with_the_app() {
    if pgrep -u "$me" -fx "sleep $2" > /dev/null; then fail "(e) a 'sleep $2' is running already"; fi
    sleeps="$sleeps $2"
    start "$1" --exec "$3"
    waited=0
    until pgrep -u "$me" -fx "sleep $2" > /dev/null; do
        if [ "$waited" -ge 30 ]; then
            stop
            said "$1"
            fail "(e) the tab started no 'sleep $2' on the computer, so its ending would show nothing"
        fi
        sleep 1
        waited=$((waited + 1))
    done
    stop
    waited=0
    while pgrep -u "$me" -fx "sleep $2" > /dev/null; do
        if [ "$waited" -ge 10 ]; then
            said "$1"
            fail "(e) 'sleep $2', started in a tab, was still running 10 seconds after the app ended"
        fi
        sleep 1
        waited=$((waited + 1))
    done
    echo "    'sleep $2' ended with the app"
}

echo "(e) what a tab started ends with the app"
ends_with_the_app e1 4243 "exec sleep 4243"
# The first one ends from its terminal's hang-up alone, as in any terminal. This one ignores that, so it ends only
# because Flatpak tells the computer that the app is gone.
ends_with_the_app e2 4244 "trap '' HUP; exec sleep 4244"

echo "the installed Flatpak opened the computer's shell, obeyed root's policy alone, and left nothing running"
