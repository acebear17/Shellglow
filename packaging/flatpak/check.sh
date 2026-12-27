#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-only
# Tries the installed Flatpak through the program a person starts, not through commands of the check's own
# (ADR 0017 item 13). Needs the Flatpak installed for this account, a session bus and a display:
#   sh packaging/flatpak/check.sh                                    on a desktop
#   dbus-run-session -- xvfb-run -a sh packaging/flatpak/check.sh    where there is none, as packages.yml does
# Each try starts Shellglow with a new, empty data folder and one thing to do, looks for what the computer's shell
# wrote, and ends that start by its own instance number before the next (one Shellglow for an account, ADR 0057):
#   (a) --exec: the tab's shell is the account's own, on the computer outside the sandbox, with a terminal
#   (b) a policy of root's that turns local shells off: the command given with --exec leaves no trace, neither
#       while the check waits nor once the app is ended, and the app ran until then. That nothing was written is
#       all this try has to go by
#   (c) the same file owned by this account: not used, so the shell opens as in (a). The control of (b)
#   (d) a script file: run by bash, on the computer
#   (e) a `sleep` a tab started ends within 10 seconds of the app, and so does one that ignores its terminal's
#       hang-up. Two processes, each followed by its number: not everything a tab can start
#
# It asks sudo for a lock (/run/shellglow-check.lock: one trial on a computer at a time) and for (b) and (c): it
# creates /etc/shellglow/policies/managed/check.json and the folders missing for it, never over a file that is
# there, and keeps each of them open until it ends, so that it can tell them from anything put in their place.
# On every way out it takes away what it created, and only while that is still as the check left it: what was
# changed meanwhile stays, and the check fails. When it can't take something away, it fails and names what is
# left. When it is killed outright (kill -9, the power), nothing is taken away: the lock stays, and so does the
# file, which turns local shells off for every account while it is still root's (until (c)). It refuses to run as
# root, where a managed policy is there already, beside another Shellglow, and in an account whose Flatpak has a
# vault: the vault is the account's, whatever the data folder. Only made-up data, on a computer or in an account
# that can be thrown away.
set -eu
app=io.github.acebear17.Shellglow
etc=/etc/shellglow
policies=$etc/policies
managed=$policies/managed
policy=$managed/check.json
wanted='{"sessions.disable_local_shell": true}'
lock=/run/shellglow-check.lock
me=$(id -u)

work=""          # this trial's folder
try=""           # the try that is on
launcher=""      # its `flatpak run`, until the check is done with it
launched=""      # when that process began; `gone` when it had ended at once; nothing when that couldn't be read
instance=""      # the number Flatpak gave that start
child_pid=""     # the process Flatpak ends for that number
locked=""        # set while the lock is this trial's
policy_pinned="" # device and inode of the policy file this trial created, which it keeps open on descriptor 9
folders_made=""  # the folders this trial created, deepest first, each as folder=device:inode (kept open on 6 to 8)
leftovers=""     # what this trial made and can't tell from another's any more, so it stays and is named
probes_left=""   # the sleeps of (e) the way out couldn't end
summary=""       # what to say at the end, if the way out finds nothing wrong
wrong=""         # what a result that was read isn't
pinned=""
held=""          # set between making something and noting that it was made: a signal waits that long
signalled=""

fail() {
    echo "::error::$*" >&2
    exit 1
}

on_signal() {
    if [ -n "$held" ]; then signalled=$1; else exit "$1"; fi
}

release() {
    held=""
    if [ -n "$signalled" ]; then exit "$signalled"; fi
}

# Keeps $1 open on descriptor $2 until the check ends, and leaves its device and inode in `pinned`. While a file
# or folder is open, the file system can't give its inode to another: the same two numbers under the name later
# mean the same one, not something put in its place.
pin() {
    pinned=""
    [ -r "$1" ] || return 1
    eval "exec $2< \"\$1\"" || return 1
    pinned=$(stat -L -c %d:%i "/dev/fd/$2") || pinned=""
    [ -n "$pinned" ]
}

# As root and in one go: looks whether the policy file is still what this trial created (the file it keeps open,
# with what it wrote into it, root's or this account's), and only then does $1 to it. `check`: nothing more, and
# it has to be root's. `own`: gives it to this account. `remove`. 0: done. 10: no file of that name. 11: it isn't
# what the check created, or not as the check left it. Anything else: couldn't look, or couldn't do it.
policy_do() {
    # shellcheck disable=SC2016 # expanded by root's shell
    sudo sh -c '
        if [ ! -e "$2" ] && [ ! -L "$2" ]; then exit 10; fi
        if [ -L "$2" ] || [ ! -f "$2" ]; then exit 11; fi
        now=$(stat -c %d:%i "$2") || exit 12
        [ "$now" = "$3" ] || exit 11
        owner=$(stat -c %u "$2") || exit 12
        inside=$(cat "$2") || exit 12
        [ "$inside" = "$5" ] || exit 11
        case "$1" in
        check) [ "$owner" = 0 ] || exit 11 ;;
        own)
            [ "$owner" = 0 ] || exit 11
            chown "$4" "$2"
            ;;
        remove)
            [ "$owner" = 0 ] || [ "$owner" = "$4" ] || exit 11
            rm -f "$2" && [ ! -e "$2" ] && [ ! -L "$2" ]
            ;;
        esac' sh "$1" "$policy" "$policy_pinned" "$me" "$wanted"
}

# The policy file and the folders this trial created, away again, and nothing else. What couldn't be taken away
# stays noted, for another go on the way out. Not 0 when something stays, or isn't as the check left it.
policy_away() {
    away=0
    if [ -n "$policy_pinned" ]; then
        result=0
        policy_do remove || result=$?
        case "$result" in
        0) policy_pinned="" ;;
        10)
            echo "::warning::$policy was gone before the check removed it" >&2
            policy_pinned=""
            ;;
        11)
            echo "::error::$policy isn't what the check created any more (another file, other contents or another owner): left as it is" >&2
            policy_pinned=""
            away=1
            ;;
        *)
            echo "::error::couldn't remove $policy" >&2
            away=1
            ;;
        esac
    fi
    # Deepest first. 11: another folder has the name. 12: it isn't empty, which is no failure when what it holds
    # is somebody else's.
    kept=""
    for entry in $folders_made; do
        folder=${entry%%=*}
        if [ -z "${entry#*=}" ]; then
            echo "::error::$folder couldn't be kept open, so it can't be told from another folder of that name: left as it is" >&2
            kept="$kept $entry"
            away=1
            continue
        fi
        result=0
        # shellcheck disable=SC2016 # expanded by root's shell
        sudo sh -c '
            if [ ! -e "$1" ] && [ ! -L "$1" ]; then exit 10; fi
            if [ -L "$1" ] || [ ! -d "$1" ]; then exit 11; fi
            now=$(stat -c %d:%i "$1") || exit 1
            [ "$now" = "$2" ] || exit 11
            if rmdir "$1" 2> /dev/null; then exit 0; fi
            inside=$(ls -A "$1") || exit 1
            [ -z "$inside" ] || exit 12
            exit 1' sh "$folder" "${entry#*=}" || result=$?
        case "$result" in
        0 | 10) ;;
        11)
            echo "::error::$folder isn't the folder the check created any more: left as it is" >&2
            away=1
            ;;
        12)
            if [ -n "$policy_pinned" ] || [ -n "$kept" ] || [ -n "$leftovers" ]; then
                kept="$kept $entry"
            else
                echo "::warning::$folder, which the check created, holds something that isn't the check's: left as it is" >&2
            fi
            ;;
        *)
            echo "::error::couldn't remove $folder" >&2
            kept="$kept $entry"
            away=1
            ;;
        esac
    done
    folders_made=$kept
    return "$away"
}

# What Flatpak lists as running, a line each: instance, application, child process. Not 0 when it couldn't say.
instances() { flatpak ps --columns=instance,application,child-pid; }

# When process $1 began, in the kernel's ticks since the computer started: with its number, that names one process
# and no other. 0: printed. 1: there is no such process, or only what is left of one that ended. 2: there may be
# one, and what the kernel has on it couldn't be read: not known, which is never taken for "ended".
began() {
    [ -r /proc/self/stat ] || return 2
    line=""
    if ! { read -r line < "/proc/$1/stat"; } 2> /dev/null; then
        if [ -e "/proc/$1" ]; then return 2; fi
        return 1
    fi
    case "$line" in
    *") "*) line=${line##*) } ;;
    *) return 2 ;;
    esac
    case "$line" in
    Z* | X*) return 1 ;;
    esac
    # shellcheck disable=SC2086 # one word for each field
    set -- $line
    [ "$#" -ge 20 ] || return 2
    shift 19
    case "$1" in
    "" | *[!0-9]*) return 2 ;;
    esac
    echo "$1"
}

# Whether process $1, begun at $2, is still running. 0: yes, the same process. 1: no: it ended, or its number is
# another process's by now. 2: not known.
same_process() {
    status=0
    now=$(began "$1") || status=$?
    [ "$status" = 0 ] || return "$status"
    [ "$now" = "$2" ] || return 1
}

# The `flatpak run` of the try that is on, named by its number and when it began: a shell reaps its children when
# it likes, after which the number alone could be another process's. 0: running. 1: ended. 2: not known.
launcher_state() {
    case "$launched" in
    "") return 2 ;;
    gone) return 1 ;;
    esac
    same_process "$launcher" "$launched"
}

# The instance of the try that is on, as Flatpak lists it. Leaves its number in `instance` and the process Flatpak
# would end in `child_pid`. 0: listed with such a process, so `flatpak kill` can be given the number. 1: no number
# yet, or not listed. 2: Flatpak couldn't say. 3: listed, with no process to end so far.
instance_child() {
    instance=""
    child_pid=""
    { read -r instance < "$work/$try.instance"; } 2> /dev/null || true
    case "$instance" in
    "" | *[!0-9]*)
        instance=""
        return 1
        ;;
    esac
    list=$(instances) || return 2
    child_pid=$(printf '%s\n' "$list" | awk -v id="$instance" -v app="$app" \
        '$1 == id && $2 == app { print ($3 == "" ? "none" : $3); found = 1 } END { exit !found }') || return 1
    # Flatpak writes that process down a moment after the instance. Until then there is none to end, and `kill`
    # given 0 would end this check and everything started with it.
    case "$child_pid" in
    "" | *[!0-9]* | 0 | 1) return 3 ;;
    esac
}

# Whether the app of the try that is on runs: Flatpak lists the instance of this start, with a process.
# 0: yes. 1: no. 2: couldn't tell.
app_runs() {
    state=0
    instance_child || state=$?
    case "$state" in
    0 | 1) return "$state" ;;
    *) return 2 ;;
    esac
}

# Ends the app this check started: by its instance number once Flatpak has a process for it, and as the process
# this check started when there is no instance after 10 seconds and that process is seen to be the same. Never by
# the application's name, which a Shellglow started by somebody else would share. Every wait has an end, and the
# start is waited for only once it is seen ended. Not 0 when something may be left, which it says.
end_app() {
    [ -n "$launcher" ] || return 0
    trouble=0
    told=""
    waited=0
    while :; do
        runs=0
        launcher_state || runs=$?
        [ "$runs" != 1 ] || break
        state=0
        instance_child || state=$?
        if [ "$state" = 0 ]; then
            flatpak kill "$instance" > /dev/null 2>&1 || true
            told=instance
            break
        fi
        [ "$waited" -lt 10 ] || break
        sleep 1
        waited=$((waited + 1))
    done
    if [ -z "$told" ] && [ "$runs" = 0 ]; then
        echo "::warning::($try) Flatpak listed no instance to end for the start, so the start itself was ended" >&2
        kill -TERM "$launcher" 2> /dev/null || true
        told=start
    fi
    # Ended is: the start is seen ended. When the start can't be looked for, its instance leaving Flatpak's list.
    waited=0
    while :; do
        runs=0
        launcher_state || runs=$?
        [ "$runs" != 1 ] || break
        if [ "$runs" = 2 ] && [ "$told" = instance ]; then
            state=0
            instance_child || state=$?
            [ "$state" != 1 ] || break
        fi
        if [ "$waited" -ge 20 ]; then
            trouble=1
            if [ "$runs" != 0 ]; then
                echo "::error::($try) couldn't look for the start (process $launcher), and nothing shows that it ended: it may still be running" >&2
                break
            fi
            echo "::error::($try) the start (process $launcher) hadn't ended 20 seconds after it was told to: killed" >&2
            kill -KILL "$launcher" 2> /dev/null || true
            waited=0
            while [ "$runs" = 0 ] && [ "$waited" -lt 5 ]; do
                sleep 1
                waited=$((waited + 1))
                runs=0
                launcher_state || runs=$?
            done
            break
        fi
        sleep 1
        waited=$((waited + 1))
    done
    # Seen ended: this wait comes back at once. Anything else isn't waited for, which could last for ever.
    if [ "$runs" = 1 ]; then wait "$launcher" 2> /dev/null || true; fi
    launcher=""
    # Its instance has to be off Flatpak's list as well, and a failed look isn't "gone".
    waited=0
    while :; do
        state=0
        instance_child || state=$?
        case "$state" in
        1) break ;;
        2)
            echo "::error::($try) flatpak ps failed, so whether instance $instance is gone isn't known" >&2
            trouble=1
            break
            ;;
        0) flatpak kill "$instance" > /dev/null 2>&1 || true ;;
        esac
        if [ "$waited" -ge 20 ]; then
            echo "::error::($try) instance $instance was still listed 20 seconds after its start had ended" >&2
            trouble=1
            break
        fi
        sleep 1
        waited=$((waited + 1))
    done
    return "$trouble"
}

# Looks for the sleep of try $1, `sleep $2`: the process whose number the tab's shell wrote down, running as that
# sleep. Leaves its number in `pid` and when it began in `at`, and writes the latter down for the way out.
# 0: there. 1: not, or not yet. 2: there is such a process, and it couldn't be looked at.
probe_seen() {
    pid=""
    at=""
    { read -r pid < "$work/$1.pid"; } 2> /dev/null || true
    case "$pid" in
    "" | *[!0-9]*)
        pid=""
        return 1
        ;;
    esac
    [ -e "/proc/$pid" ] || return 1
    if ! line=$( { tr '\0' ' ' < "/proc/$pid/cmdline"; } 2> /dev/null); then
        if [ -e "/proc/$pid" ]; then return 2; fi
        return 1
    fi
    # Another command under that number: the tab's shell before it becomes the sleep, or not this check's at all.
    [ "$line" = "sleep $2 " ] || return 1
    status=0
    at=$(began "$pid") || status=$?
    [ "$status" = 0 ] || return "$status"
    echo "$at" > "$work/$1.at"
}

# Ends the sleeps of (e) that weren't seen ending: found by what the tabs wrote down, not by what this check
# remembers, so one that was started a moment before the way out is found too. A tab whose app was started gets
# three seconds to write its number down, the app being ended by now. Each sleep is signalled only while it is
# the process that was looked at, and then looked for again. Not 0 when one may be left.
probes_away() {
    away=0
    probes_left=""
    [ -n "$work" ] || return 0
    for probe in e1:4243 e2:4244; do
        name=${probe%%:*}
        if [ ! -e "$work/$name.log" ] || [ -e "$work/$name.done" ]; then continue; fi
        waited=0
        while :; do
            seen=0
            probe_seen "$name" "${probe#*:}" || seen=$?
            if [ "$seen" != 1 ] || [ "$waited" -ge 3 ]; then break; fi
            sleep 1
            waited=$((waited + 1))
        done
        # Not there as that sleep after three seconds: nothing of this check's to end.
        [ "$seen" != 1 ] || continue
        state=$seen
        if [ "$seen" = 0 ]; then
            for signal in TERM KILL; do
                waited=0
                while :; do
                    state=0
                    same_process "$pid" "$at" || state=$?
                    [ "$state" = 0 ] || break
                    if [ "$waited" = 0 ]; then kill "-$signal" "$pid" 2> /dev/null || true; fi
                    [ "$waited" -lt 5 ] || break
                    sleep 1
                    waited=$((waited + 1))
                done
                [ "$state" = 0 ] || break
            done
        fi
        if [ "$state" != 1 ]; then
            echo "::error::process $pid, a sleep that (e) started, may still be running: it couldn't be ended, or couldn't be looked at" >&2
            probes_left="$probes_left process:$pid"
            away=1
        fi
    done
    return "$away"
}

cleanup() {
    code=$?
    set +e
    trap - EXIT
    # Nothing interrupts the way out, and every wait in it has an end.
    trap '' INT TERM HUP
    held=""
    policy_away || [ "$code" != 0 ] || code=1
    end_app || [ "$code" != 0 ] || code=1
    probes_away || [ "$code" != 0 ] || code=1
    if [ -n "$locked" ] && sudo rmdir "$lock"; then locked=""; fi
    remains=""
    if [ -n "$policy_pinned" ]; then remains="$remains $policy"; fi
    for entry in $folders_made; do remains="$remains ${entry%%=*}"; done
    remains="$remains $leftovers $probes_left"
    if [ -n "$locked" ]; then remains="$remains $lock"; fi
    if [ -n "$work" ] && ! rm -rf "$work"; then remains="$remains $work"; fi
    # shellcheck disable=SC2086 # one word for each thing
    set -- $remains
    if [ "$#" != 0 ]; then
        echo "::error::the check couldn't take away what it made. Still there, to take away by hand: $*" >&2
        [ "$code" != 0 ] || code=1
    fi
    if [ "$code" = 0 ] && [ -n "$summary" ]; then echo "$summary"; fi
    exit "$code"
}
trap cleanup EXIT
trap 'on_signal 130' INT
trap 'on_signal 143' TERM
trap 'on_signal 129' HUP

[ "$me" != 0 ] || fail "run it as the account the Flatpak is installed for, not as root: it asks sudo itself"
command -v flatpak > /dev/null || fail "flatpak isn't installed"
flatpak info "$app" > /dev/null 2>&1 || fail "the Flatpak $app isn't installed for this account"
[ -n "${DBUS_SESSION_BUS_ADDRESS:-}" ] || [ -S "${XDG_RUNTIME_DIR:-/run/user/$me}/bus" ] \
    || fail "no session bus, which the Flatpak needs to start anything on the computer: run it inside dbus-run-session"
[ -n "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ] || fail "no display for the window: run it inside xvfb-run -a"
[ -r /proc/self/stat ] || fail "no /proc, by which the check follows the processes it started"
list=$(instances) || fail "flatpak ps failed, so whether a Shellglow is running isn't known"
if printf '%s\n' "$list" | awk -v app="$app" '$2 == app { found = 1 } END { exit !found }'; then
    fail "close Shellglow first: only one runs for an account"
fi
found=0
pgrep -u "$me" -x shellglow > /dev/null || found=$?
case "$found" in
0) fail "close Shellglow first: only one runs for an account" ;;
1) ;;
*) fail "pgrep failed, so whether a Shellglow is running isn't known" ;;
esac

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

# One trial on a computer at a time: the policy is the whole computer's. /run is emptied when the computer starts.
held=yes
if sudo mkdir -m 755 "$lock"; then
    locked=yes
    release
else
    release
    fail "couldn't take $lock: another trial runs on this computer, a killed one left the folder (then: sudo rmdir $lock), or sudo said no"
fi

# A policy that is there would change what every try shows, and isn't this check's to move. Looked at now, and
# once more just before the check creates its own.
policy_tree_clear() {
    for part in "$etc" "$policies" "$managed"; do
        [ ! -L "$part" ] || fail "$part is a link: the Flatpak can't read a policy through one"
        [ -d "$part" ] || [ ! -e "$part" ] || fail "$part isn't a folder"
    done
    if [ -d "$managed" ]; then
        found=$(sudo ls -A "$managed") || fail "couldn't look into $managed"
        [ -z "$found" ] || fail "this computer has a managed policy ($managed): it stays as it is. Run the check elsewhere"
        [ "$(stat -c '%u' "$managed")" = 0 ] || fail "$managed isn't root's"
        [ -z "$(find "$managed" -maxdepth 0 -perm /022)" ] || fail "$managed can be changed by others than root"
    fi
}
policy_tree_clear

# Under the home folder, which the sandbox sees by the same name: not /tmp, of which it has its own.
work=$(mktemp -d "$home/shellglow-check.XXXXXX")
case "$work" in
*[!A-Za-z0-9_./-]*) fail "the check types '$work' into a shell as it is: only letters, digits, '.', '_' and '-' can be in it" ;;
esac

# What the computer's shell is asked to run in a tab. $1: the file to write, which gets its name only when every
# line was written. $2: the shell's own name for itself.
cat > "$work/probe.sh" << 'EOF'
{
    if [ -e /.flatpak-info ]; then echo "sandbox=yes"; else echo "sandbox=no"; fi &&
        echo "terminal=$(tty 2> /dev/null || true)" &&
        echo "shell=$2" &&
        echo "whole=yes"
} > "$1.part" && mv "$1.part" "$1"
EOF

# Starts the app in the background with a new data folder. $1: the name of the try, then what it is to do.
# Flatpak writes the number of the instance it starts to descriptor 3, which is how the check knows its own.
# What the check keeps open for itself (6 to 9) isn't handed on.
start() {
    try=$1
    shift
    mkdir "$work/profile-$try"
    held=yes
    flatpak run --instance-id-fd=3 "$app" --profile "$work/profile-$try" "$@" \
        > "$work/$try.log" 2>&1 3> "$work/$try.instance" 6<&- 7<&- 8<&- 9<&- &
    launcher=$!
    status=0
    launched=$(began "$launcher") || status=$?
    case "$status" in
    1) launched=gone ;;
    2) launched="" ;;
    esac
    release
}

# What the app itself said in a try, for whoever reads a failure: a command that never ran, or a tab that was
# refused, shows in the window and nowhere else.
said() {
    echo "--- what the app said in ($1):" >&2
    sed 's/^/    /' "$work/$1.log" >&2 || true
    echo "--- flatpak ps:" >&2
    flatpak ps >&2 || true
}

# Ends the start of the try that is on, and fails when that didn't go as it should.
stop() {
    if ! end_app; then
        said "$try"
        fail "($try) the app the check started didn't end as it should"
    fi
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

# One line of what a tab wrote. $1: the try, $2: the name.
wrote() { sed -n "s/^$2=//p" "$work/$1.out"; }

# What the tab's shell wrote in try $1: every line of it, from this account's shell, on the computer, with a
# terminal. Leaves in `wrong` what it isn't.
shell_is_the_accounts() {
    wrong=""
    if [ "$(wrote "$1" whole)" != yes ]; then
        wrong="wrote only a part of what it was asked for"
    elif [ "$(wrote "$1" sandbox)" != no ]; then
        wrong="runs inside the sandbox"
    elif [ "$(wrote "$1" shell)" != "$shell" ]; then
        wrong="is '$(wrote "$1" shell)', not this account's '$shell'"
    else
        case "$(wrote "$1" terminal)" in
        /dev/*) ;;
        *) wrong="has no terminal" ;;
        esac
    fi
    [ -z "$wrong" ]
}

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
if ! shell_is_the_accounts a; then
    said a
    fail "(a) the tab's shell $wrong"
fi
echo "    after $first s"

# "No file" counts only after three times as long as the file took in (a), and 20 seconds at least.
patience=$((first * 3))
[ "$patience" -ge 20 ] || patience=20

# The check of (b): given a command to run in a tab, the app leaves nothing of what the command writes, neither
# in `patience` seconds nor once it is ended and reaped, and it ran until the check ended it. 0: so it was.
# 1: the command ran, and `trace` says what shows it. 2: Flatpak listed no running app for it, which shows nothing.
# 3: couldn't tell whether it ran.
shell_refused() {
    trace=""
    start "$1" --exec "$(typed "$1")"
    if appears "$work/$1.out" "$patience"; then
        stop
        trace="$1.out, after $took s"
        return 1
    fi
    alive=0
    app_runs || alive=$?
    stop
    # A command typed in the app's last moment has had its time now.
    sleep 2
    if [ -e "$work/$1.out" ]; then
        trace="$1.out, found once the app was ended"
        return 1
    fi
    if [ -e "$work/$1.out.part" ]; then
        trace="$1.out.part, the beginning of its result"
        return 1
    fi
    case "$alive" in
    0) return 0 ;;
    1) return 2 ;;
    *) return 3 ;;
    esac
}

echo "(b) under root's policy that turns local shells off, the command leaves no trace"
printf '%s\n' "$wanted" > "$work/check.json"
policy_tree_clear
number=6
for folder in "$etc" "$policies" "$managed"; do
    if [ ! -d "$folder" ]; then
        held=yes
        if sudo mkdir -m 755 "$folder"; then
            folders_made="$folder= $folders_made"
            if pin "$folder" "$number"; then folders_made="$folder=$pinned ${folders_made#* }"; fi
            release
            [ -n "$pinned" ] || fail "(b) couldn't keep $folder open"
        else
            release
            fail "(b) couldn't create $folder"
        fi
    fi
    number=$((number + 1))
done
# Created, never written over: a file of that name that appeared meanwhile is somebody else's and stays. When it
# can't be filled, root's shell takes it away again while it still holds it (4), or says that it couldn't (5).
held=yes
result=0
# shellcheck disable=SC2016,SC2024 # expanded by root's shell; what is read here is this account's
sudo sh -c '
    umask 022
    set -C
    exec 3> "$1" || exit 3
    if cat >&3; then exit 0; fi
    if [ "$(stat -c %d:%i "$1")" = "$(stat -L -c %d:%i /dev/fd/3)" ] && rm -f "$1"; then exit 4; fi
    exit 5' sh "$policy" < "$work/check.json" || result=$?
case "$result" in
0)
    # Noted as left until it is kept open: should the shell stop at that, the way out still names the file.
    leftovers=$policy
    if pin "$policy" 9; then
        policy_pinned=$pinned
        leftovers=""
    fi
    ;;
5) leftovers=$policy ;;
esac
release
case "$result" in
0) ;;
4) fail "(b) couldn't fill $policy (the reason is above), and took it away again" ;;
5) fail "(b) couldn't fill $policy (the reason is above), nor take it away again" ;;
*) fail "(b) couldn't create $policy (the reason is above). A file of that name is somebody else's, and stays" ;;
esac
[ -n "$policy_pinned" ] || fail "(b) couldn't keep $policy open, so it can't be told from another file of that name later"
result=0
policy_do check || result=$?
[ "$result" = 0 ] || fail "(b) $policy isn't the file the check has just created: left as it is"
result=0
shell_refused b || result=$?
case "$result" in
0) echo "    no trace of the command in $patience s or once the app was ended, and the app ran until then" ;;
1)
    said b
    fail "(b) a shell opened although root's policy turns local shells off: it wrote $trace"
    ;;
2)
    said b
    fail "(b) Flatpak listed no running app for this start at the end of the wait, so the missing file shows nothing"
    ;;
*)
    said b
    fail "(b) couldn't tell whether the app was running, so the missing file shows nothing"
    ;;
esac

# The check of (b) once more, where it has to fail: the same file isn't root's any more, so it isn't used.
echo "(c) the same policy owned by this account is not used"
result=0
policy_do own || result=$?
case "$result" in
0) ;;
10 | 11) fail "(c) $policy isn't the file the check created any more: left as it is" ;;
*) fail "(c) couldn't give $policy to this account" ;;
esac
result=0
shell_refused c || result=$?
case "$result" in
1)
    if [ ! -e "$work/c.out" ]; then
        said c
        fail "(c) the tab's shell began its result and didn't finish it"
    fi
    sed 's/^/    /' "$work/c.out"
    if ! shell_is_the_accounts c; then
        said c
        fail "(c) the tab's shell $wrong"
    fi
    echo "    the shell opened: $trace"
    ;;
0)
    said c
    fail "(c) a policy file that isn't root's was obeyed"
    ;;
2)
    said c
    fail "(c) Flatpak listed no running app for this start at the end of the wait"
    ;;
*)
    said c
    fail "(c) couldn't tell whether the app was running"
    ;;
esac
policy_away || fail "(c) what the check created for the policy couldn't be taken away"

# BASH_VERSINFO is bash's own and can't come from the environment: another shell stops at that line.
echo "(d) a script file is run by bash, on the computer"
cat > "$work/d.sh" << EOF
{
    if [ -e /.flatpak-info ]; then echo "sandbox=yes"; else echo "sandbox=no"; fi &&
        echo "bash=\${BASH_VERSINFO[0]:-}" &&
        echo "whole=yes"
} > $work/d.out.part && mv $work/d.out.part $work/d.out
EOF
start d "$work/d.sh"
if ! appears "$work/d.out" 30; then
    stop
    said d
    if [ -e "$work/d.out.part" ]; then fail "(d) the script file began its result and didn't finish it: not bash, or it couldn't write"; fi
    fail "(d) the script file wrote nothing within 30 seconds"
fi
stop
sed 's/^/    /' "$work/d.out"
if [ "$(wrote d whole)" != yes ]; then
    said d
    fail "(d) the script wrote only a part of what it was asked for"
fi
if [ "$(wrote d sandbox)" != no ]; then
    said d
    fail "(d) the script ran inside the sandbox"
fi
case "$(wrote d bash)" in
[0-9]*) ;;
*)
    said d
    fail "(d) the script wasn't run by bash"
    ;;
esac

# $1: the try. $2: the number `sleep` is given. $3: what is typed before it. The tab's shell writes down its own
# process number and, when that is written, becomes the sleep, which keeps the number: the check follows that
# process and no other.
ends_with_the_app() {
    # shellcheck disable=SC2016 # expanded by the shell in the tab, not here
    start "$1" --exec "$(printf '%secho $$ > %s/%s.pid && exec sleep %s' "$3" "$work" "$1" "$2")"
    waited=0
    while :; do
        seen=0
        probe_seen "$1" "$2" || seen=$?
        [ "$seen" != 0 ] || break
        if [ "$seen" = 2 ]; then
            stop
            said "$1"
            fail "(e) couldn't look at process $pid, which the tab started, so its ending would show nothing"
        fi
        if [ "$waited" -ge 30 ]; then
            stop
            said "$1"
            fail "(e) the tab started no 'sleep $2' on the computer, so its ending would show nothing"
        fi
        sleep 1
        waited=$((waited + 1))
    done
    echo "    'sleep $2' runs on the computer as process $pid"
    stop
    waited=0
    while :; do
        state=0
        same_process "$pid" "$at" || state=$?
        case "$state" in
        1) break ;;
        2)
            said "$1"
            fail "(e) couldn't look for process $pid, so whether 'sleep $2' ended isn't known"
            ;;
        esac
        if [ "$waited" -ge 10 ]; then
            said "$1"
            fail "(e) 'sleep $2' (process $pid), started in a tab, was still running 10 seconds after the app was ended"
        fi
        sleep 1
        waited=$((waited + 1))
    done
    : > "$work/$1.done"
    echo "    it ended within $waited s of the app"
}

echo "(e) a sleep that a tab started ends with the app"
ends_with_the_app e1 4243 ""
# The first one ends from its terminal's hang-up alone, as in any terminal. This one ignores that, so something
# else ended it: Flatpak tells the computer's side when the app is gone. Which signal it was isn't looked at.
ends_with_the_app e2 4244 "trap '' HUP; "

summary="the installed Flatpak: a tab opened this account's shell on the computer; under root's policy the command left no trace, and under the account's the shell opened; bash ran the script file on the computer; both sleeps ended with the app"
