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
#   (c) the same file owned by this account: not used, so the shell opens as in (a). The control of (b). Either
#       try counts only when the file is still there at its end, the check's own and as the check left it, in a
#       folder that is as it was: owner, permissions and every byte, since the app passes over a file for any
#       of these
#   (d) a script file: run by bash, on the computer
#   (e) a `sleep` a tab started is gone within 10 seconds of the app, and so is one that ignores its terminal's
#       hang-up. The seconds are the kernel's, counted from the last look that found the app's start running to
#       the look that found the sleep gone. Two processes, each followed by its number: not everything a tab
#       can start
# The waits with a limit that a try's result rests on go by the kernel's clock (/proc/uptime). Two count their
# looks, a second apart: the looks at a start that couldn't be read, and the way out's waits for a sleep it has
# to end. Every question to Flatpak has an end. One that gets no answer doesn't fail the check by itself: the
# check fails where it then can't see what it has to see.
#
# It asks sudo for a lock (/run/shellglow-check.lock: one trial on a computer at a time) and for (b) and (c), which
# need /etc/shellglow/policies/managed/check.json and the folders missing for it. The file is made by this account
# and kept open from then on; root gives it its name, which fails where anything has that name, and its owner. A
# folder is root's, and kept open from the moment after it was made. On every way out, a signal's (HUP, INT, QUIT,
# PIPE, TERM) among them, the check takes away what it made, and only while that is still as the check left it:
# what was changed meanwhile, or holds something else, stays, and the check fails. When it can't take something
# away, it fails and names what is left. Three ways out leave something:
#   - killed outright (kill -9, another signal, the power), it takes nothing away;
#   - where sudo asks for a password and the terminal is closed, sudo has nowhere to ask any more: the lock, the file
#     and the folders stay, and nobody reads the lines that name them;
#   - when sudo is cut off (Ctrl+C) just as it has made the lock or a folder, the check can't tell whether that is its
#     own. It stays, with the folders it is in, and the check names them.
# The file turns local shells off for every account while it is still root's (until (c)). docs/testing.md says how
# to take these away by hand.
# It refuses to run as root, where a managed policy is there already, beside another Shellglow, and in an account
# whose Flatpak has a vault: the vault is the account's, whatever the data folder. Only made-up data, on a computer
# or in an account that can be thrown away.
set -eu
app=io.github.acebear17.Shellglow
etc=/etc/shellglow
policies=$etc/policies
managed=$policies/managed
policy=$managed/check.json
wanted='{"sessions.disable_local_shell": true}'
lock=/run/shellglow-check.lock
me=$(id -u)
mine=$me:$(id -g)

work=""          # this trial's folder
stage=""         # the folder the policy file is made in, before root gives it its name
try=""           # the try that is on
launcher=""      # its `flatpak run`, a child of this shell, until the check is done with it
instance=""      # the number Flatpak gave that start, once it was read
child_pid=""     # the process Flatpak ends for that number
locked=""        # what `pin` noted of the lock (kept open on 5), while it is this trial's. "unknown" if it couldn't
unsure=""        # folders that may be the check's or somebody else's: made since it last looked, and not noted
absent=""        # the folders for the policy that weren't there when the check last looked
policy_pinned="" # device and inode of the policy file, kept open on descriptor 9, while the check answers for it
policy_owner=""  # the user and group of that file as the check left it: this account's, root's, this account's again
managed_was=""   # the folder that file is in when the file gets its name: device:inode, owner, permissions
folders_made=""  # the folders this trial made, deepest first, each as folder=device:inode:user:group:permissions
                 # (kept open on 6 to 8)
left_running=""  # processes the check started and couldn't see ending
summary=""       # what to say at the end, if the way out finds nothing wrong
wrong=""         # what a result that was read isn't
pinned=""
held=""          # set between doing something and noting that it was done: a signal waits that long
signalled=""
clock=0          # hundredths of a second since the computer started, as `tick` last read them
clock_lost=""    # set when they couldn't be read
leaving=""       # set on the way out
last_ran_at=""   # the clock before the last look that found the start running, while it was being ended
ended_at=""      # the clock after the look that found it ended
remaining=1      # the seconds a call has

fail() {
    echo "::error::$*" >&2
    exit 1
}

# From here on no signal counts: the check is leaving.
deaf() { trap '' HUP INT QUIT PIPE TERM; }

# The way out is called, not left to `exit`: a signal that comes when the shell is leaving already, before the way
# out ignores them, would end it there, and the shell doesn't start it a second time.
on_signal() {
    if [ -n "$held" ]; then
        signalled=$1
    else
        deaf
        cleanup "$1"
    fi
}

release() {
    held=""
    if [ -n "$signalled" ]; then
        deaf
        cleanup "$signalled"
    fi
}

# Keeps $1 open on descriptor $2 until the check ends, and leaves its device and inode in `pinned`. While a file
# or folder is open, the file system can't give its inode to another: the same two numbers under the name later
# mean the same one, not something put in its place. A folder's user, group and permissions are noted with them:
# the check never changes those.
pin() {
    pinned=""
    [ -r "$1" ] || return 1
    eval "exec $2< \"\$1\"" || return 1
    what=%d:%i
    if [ -d "$1" ]; then what=%d:%i:%u:%g:%a; fi
    pinned=$(stat -L -c "$what" "/dev/fd/$2") || pinned=""
    [ -n "$pinned" ]
}

# Whether nothing has the name $1, seen from a folder this account may look into: elsewhere it isn't known.
gone() { [ -x "${1%/*}" ] && [ ! -e "$1" ] && [ ! -L "$1" ]; }

# As root and in one go: looks whether the name still leads to the file this trial made and keeps open, as the
# check left it, and only then does $1 to it. As the check left it is: the user and group it gave the file, permissions
# 644, and the very bytes it wrote, compared as they are and not through a shell's variable, which loses some.
# Except for `remove`, the folder the file is in has to be as it was when the file got its name, too: the same
# folder, owner and permissions, with nothing else in it. The app passes over a file for its permissions, its
# contents or its folder as well as for its owner, and reads every file there, so a try shows something about the
# owner only when the rest is as it should be. The group is compared because it is the check's to leave as it was;
# the app doesn't look at it.
# `root` and `account` give the file to root or to this account; `remove`; `look` does nothing more.
# 0: done. 10: no file of that name. 11: it isn't the check's file, or isn't as the check left it. 14: the folder
# isn't as it was. 15: it holds something else. Anything else: couldn't look, or couldn't do it. After 10 and 11
# the check no longer answers for what has the name, and nothing later touches it.
# A sudo that was cut off (Ctrl+C) may have done it all the same: then what is there now counts. The owner is that of
# the file kept open, whatever has its name.
policy_do() {
    did=0
    held=yes
    # shellcheck disable=SC2016 # expanded by root's shell
    sudo sh -c '
        if [ ! -e "$2" ] && [ ! -L "$2" ]; then exit 10; fi
        if [ -L "$2" ] || [ ! -f "$2" ]; then exit 11; fi
        now=$(stat -c %d:%i "$2") || exit 12
        [ "$now" = "$3" ] || exit 11
        owner=$(stat -c %u:%g "$2") || exit 12
        [ "$owner" = "$4" ] || exit 11
        mode=$(stat -c %a "$2") || exit 12
        [ "$mode" = 644 ] || exit 11
        same=0
        printf "%s\n" "$5" | cmp -s - "$2" || same=$?
        case "$same" in
        0) ;;
        1) exit 11 ;;
        *) exit 12 ;;
        esac
        if [ "$1" != remove ]; then
            folder=$(stat -c "%d:%i %u %a" "$7") || exit 12
            [ "$folder" = "$8" ] || exit 14
            inside=$(ls -A "$7") || exit 12
            [ "$inside" = "${2##*/}" ] || exit 15
        fi
        case "$1" in
        root) chown 0:0 "$2" || exit 13 ;;
        account) chown "$6" "$2" || exit 13 ;;
        remove)
            rm -f "$2" || exit 13
            if [ -e "$2" ] || [ -L "$2" ]; then exit 13; fi
            ;;
        esac' sh "$1" "$policy" "$policy_pinned" "$policy_owner" "$wanted" "$mine" "$managed" "$managed_was" || did=$?
    if [ "$did" -gt 128 ]; then
        now=$(stat -L -c %u:%g /dev/fd/9) || now=""
        case "$1:$now" in
        root:0:0 | "account:$mine") did=0 ;;
        remove:*) if gone "$policy"; then did=0; fi ;;
        esac
    fi
    case "$did" in
    0)
        case "$1" in
        root) policy_owner=0:0 ;;
        account) policy_owner=$mine ;;
        remove) policy_pinned="" ;;
        esac
        ;;
    10 | 11) policy_pinned="" ;;
    esac
    release
    return "$did"
}

# What it means for try $1 that a look at the policy file came back with $2. $3: when that was.
policy_failed() {
    case "$2" in
    10) fail "($1) $policy was gone $3, so the try shows nothing: somebody else took it away" ;;
    11) fail "($1) $policy wasn't the file the check made, or not as the check left it (its owner or group, its permissions or its bytes), $3, so the try shows nothing: left as it is" ;;
    13) fail "($1) couldn't change the owner of $policy $3" ;;
    14) fail "($1) $managed wasn't as it was when the file got its name (another folder, owner or permissions) $3, so the try shows nothing" ;;
    15) fail "($1) $managed held something else than the check's file $3, so the try shows nothing" ;;
    *) fail "($1) couldn't look at $policy $3, so the try shows nothing" ;;
    esac
}

# The policy file was what the try that is just over stood on: it has to be there still, the check's own file and
# as the check left it, in a folder that is as it was, or the try shows nothing. $1: the try.
policy_stood() {
    result=0
    policy_do look || result=$?
    [ "$result" = 0 ] || policy_failed "$1" "$result" "when the try was over"
}

# Removes folder $1, as root and in one go, and only while it is the one `pin` noted as $2. 0: removed. 10: no
# folder of that name. 11: another one has the name, or its owner, group or permissions aren't what they were.
# 12: it isn't empty. Anything else: couldn't look, or couldn't remove it. Gone after a sudo that was cut off is
# removed, too.
folder_away() {
    went=0
    # shellcheck disable=SC2016 # expanded by root's shell
    sudo sh -c '
        if [ ! -e "$1" ] && [ ! -L "$1" ]; then exit 10; fi
        if [ -L "$1" ] || [ ! -d "$1" ]; then exit 11; fi
        now=$(stat -c %d:%i:%u:%g:%a "$1") || exit 1
        [ "$now" = "$2" ] || exit 11
        if rmdir "$1" 2> /dev/null; then exit 0; fi
        inside=$(ls -A "$1") || exit 1
        [ -z "$inside" ] || exit 12
        exit 1' sh "$1" "$2" || went=$?
    if [ "$went" -gt 128 ] && gone "$1"; then went=0; fi
    return "$went"
}

# The policy file and the folders this trial made, away again, and nothing else. What couldn't be taken away
# stays noted, for another go on the way out. Not 0 when something stays, or isn't as the check left it: a file
# that somebody else took away is that too, since the check answers for it until it removes it itself.
policy_away() {
    away=0
    if [ -n "$policy_pinned" ]; then
        result=0
        policy_do remove || result=$?
        case "$result" in
        0) ;;
        10)
            echo "::error::$policy was gone before the check took it away: somebody else removed it while the check needed it" >&2
            away=1
            ;;
        11)
            echo "::error::$policy isn't what the check made any more (another file, other bytes, other permissions, another owner or group): left as it is" >&2
            away=1
            ;;
        *)
            echo "::error::couldn't remove $policy" >&2
            away=1
            ;;
        esac
    fi
    # Deepest first. One that isn't empty stays, and is the check's own left behind, whoever filled it. A signal
    # waits until what was removed is noted, or the way out would take it for gone.
    kept=""
    held=yes
    for entry in $folders_made; do
        folder=${entry%%=*}
        if [ -z "${entry#*=}" ]; then
            echo "::error::$folder couldn't be kept open, so it can't be told from another folder of that name: left as it is" >&2
            kept="$kept $entry"
            away=1
            continue
        fi
        result=0
        folder_away "$folder" "${entry#*=}" || result=$?
        case "$result" in
        0) ;;
        10)
            echo "::error::$folder, which the check made, was gone before the check took it away: somebody else removed it" >&2
            away=1
            ;;
        11)
            echo "::error::$folder isn't the folder the check made any more, or not as the check left it (its owner, group or permissions): left as it is" >&2
            away=1
            ;;
        12)
            if [ -z "$policy_pinned" ] && [ -z "$kept" ]; then
                echo "::error::$folder, which the check made, holds something the check doesn't know as its own, or not as it left it: left as it is" >&2
            fi
            kept="$kept $entry"
            away=1
            ;;
        *)
            echo "::error::couldn't remove $folder" >&2
            kept="$kept $entry"
            away=1
            ;;
        esac
    done
    folders_made=$kept
    release
    return "$away"
}

# The kernel's clock, read into `clock`: the time that went by, whatever was done meanwhile took. A read that
# fails counts as a second gone, so every wait still has an end, and fails the check: where it stands, or on the
# way out when it is on that already.
tick() {
    stamp=""
    { read -r stamp _ < /proc/uptime; } 2> /dev/null || stamp=""
    case "$stamp" in
    *[!0-9.]* | *.*.*) stamp="" ;;
    ?*.??) stamp=${stamp%.*}${stamp#*.} ;;
    *) stamp="" ;;
    esac
    if [ -z "$stamp" ]; then
        clock_lost=yes
        clock=$((clock + 100))
        [ -n "$leaving" ] || fail "couldn't read the kernel's clock (/proc/uptime), so no time the check measures is known"
        return 0
    fi
    # Without the zeros in front, which would make it an octal number.
    stamp=${stamp#"${stamp%%[!0]*}"}
    clock=${stamp:-0}
}

# The whole seconds left until the clock reaches $1, in `remaining`, and one at least: what a call gets that has
# to be over by then.
left() {
    tick
    remaining=$((($1 - clock + 99) / 100))
    [ "$remaining" -ge 1 ] || remaining=1
}

# Flatpak, asked something that has an end: told to end after $1 seconds and killed 2 seconds after that, so no
# call outlasts its time by more. Not 0 then.
asked() {
    limit=$1
    shift
    timeout -k 2 "$limit" flatpak "$@"
}

# What Flatpak lists as running, a line each: instance, application, child process. $1: the seconds it has. Not 0
# when it couldn't say, or didn't in that time. It lists an instance for a few seconds after it ended, too.
instances() { asked "$1" ps --columns=instance,application,child-pid; }

# What the kernel has on process $1, from its state on, in `line`. 0: read. 1: there is no such process. 2: there
# may be one, and that couldn't be read or made sense of: not known, which is never taken for "ended".
record() {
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
}

# Whether $1, which this shell started in the background, still runs. Its number is its own until the shell has
# reaped it, and could be another process's after that: so the process has to be this shell's child as well,
# which nothing but that start is while the check looks. 0: running. 1: ended. 2: not known.
own_child() {
    record "$1" || return
    # shellcheck disable=SC2086 # one word for each field
    set -- $line
    [ "$#" -ge 2 ] || return 2
    case "$1" in
    Z | X) return 1 ;;
    esac
    [ "$2" = "$$" ] || return 1
}

# When process $1 began, in the kernel's ticks since the computer started: with its number, that names one process
# and no other. 0: printed. 1: there is no such process, or only what is left of one that ended. 2: not known.
began() {
    record "$1" || return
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

# The instance of the try that is on, as Flatpak lists it. Its number stays in `instance` once it was read, and
# the process Flatpak would end is left in `child_pid`. $1: the seconds Flatpak has to answer. 0: listed, with
# such a process. 1: not listed. 2: couldn't look. 3: listed, with no process to end. 4: Flatpak has given this
# start no number so far.
instance_child() {
    child_pid=""
    if [ -z "$instance" ]; then
        [ -r "$work/$try.instance" ] || return 2
        { read -r instance < "$work/$try.instance"; } 2> /dev/null || true
        case "$instance" in
        "" | *[!0-9]*)
            instance=""
            return 4
            ;;
        esac
    fi
    list=$(instances "$1") || return 2
    child_pid=$(printf '%s\n' "$list" | awk -v id="$instance" -v app="$app" \
        '$1 == id && $2 == app { print ($3 == "" ? "none" : $3); found = 1 } END { exit !found }') || return 1
    # Flatpak writes that process down a moment after the instance, and `kill` given 0 would end this check and
    # everything started with it. A line that outlives its instance names a process that is gone.
    case "$child_pid" in
    "" | *[!0-9]* | 0 | 1) return 3 ;;
    esac
    [ -e "/proc/$child_pid" ] || return 3
}

# Whether the app of the try that is on runs: its start does, and Flatpak lists its instance with a process. A
# look at the start that fails is made again, twice. 0: yes. 1: no. 2: couldn't tell.
app_runs() {
    looks=0
    while :; do
        runs=0
        own_child "$launcher" || runs=$?
        if [ "$runs" != 2 ] || [ "$looks" -ge 2 ]; then break; fi
        sleep 1
        looks=$((looks + 1))
    done
    state=0
    instance_child 20 || state=$?
    if [ "$runs" = 0 ] && [ "$state" = 0 ]; then return 0; fi
    if [ "$runs" = 1 ] || [ "$state" = 1 ] || [ "$state" = 4 ]; then return 1; fi
    return 2
}

# Ends the start of the try that is on, on the kernel's clock. Flatpak has 10 seconds to end the instance by its
# number, once it has a process for it; then the start itself is told to end. Never by the application's name,
# which a Shellglow started by somebody else would share. Whichever told it: the start is killed 20 seconds
# later, and what isn't seen ended 25 seconds after it was told is said and named. Ended is: the start is seen
# ended; what Flatpak lists shows that for no start. Leaves in `last_ran_at` the clock before the last look that
# found the start running (nothing, when none did) and in `ended_at` the clock after the look that found it ended:
# it ended between the two. A start that Flatpak didn't end and that then ended when told itself is ended all
# the same: the try goes on, with a warning. Not 0 when something may be left.
end_start() {
    last_ran_at=""
    ended_at=""
    [ -n "$launcher" ] || return 0
    trouble=0
    told=""
    killed=""
    tick
    begun=$clock
    told_at=$clock
    while :; do
        tick
        looked=$clock
        runs=0
        own_child "$launcher" || runs=$?
        [ "$runs" != 1 ] || break
        [ "$runs" != 0 ] || last_ran_at=$looked
        if [ -z "$told" ] && [ $((looked - begun)) -lt 1000 ]; then
            # Each call gets what is left of the 10 seconds.
            left $((begun + 1000))
            state=0
            instance_child "$remaining" || state=$?
            if [ "$state" = 0 ]; then
                left $((begun + 1000))
                if asked "$remaining" kill "$instance" > /dev/null 2>&1; then
                    told=flatpak
                    tick
                    told_at=$clock
                    # Looked at again at once: the start ran for as long as Flatpak took.
                    continue
                fi
            fi
        elif [ -z "$told" ]; then
            told=signal
            told_at=$looked
            if [ "$runs" = 0 ]; then
                echo "::warning::($try) Flatpak ended no instance for the start, so the start itself was told to end" >&2
                # The signal goes out straight after a look that found the start running as this shell's child.
                # The look and the signal are two steps, and nothing makes them one: a shell may reap its child
                # at any moment, and a number that is free can go to a new process. That the start ends, is
                # reaped and has its number given away between the two is unlikely, and not impossible.
                if own_child "$launcher"; then kill -TERM "$launcher" 2> /dev/null || true; fi
            fi
        else
            if [ -z "$killed" ] && [ $((looked - told_at)) -ge 2000 ]; then
                killed=yes
                if own_child "$launcher"; then
                    kill -KILL "$launcher" 2> /dev/null || true
                    echo "::error::($try) the start (process $launcher) hadn't ended 20 seconds after it was told to: killed" >&2
                    trouble=1
                fi
            fi
            [ $((looked - told_at)) -lt 2500 ] || break
        fi
        sleep 1
    done
    if [ "$runs" = 1 ]; then
        tick
        ended_at=$clock
        # Seen ended: this wait comes back at once.
        wait "$launcher" 2> /dev/null || true
    else
        echo "::error::($try) nothing shows that the start (process $launcher) ended: it may still be running" >&2
        left_running="$left_running process:$launcher"
        trouble=1
    fi
    launcher=""
    return "$trouble"
}

# Flatpak has to stop listing the instance as well, which can take it a few seconds: it has 10 from when the
# start was seen ended, on the same clock, and each look gets what is left of them. Nothing more is ended on the
# strength of that list, and a failed look isn't "gone". Not 0 when the instance may still be listed.
unlisted() {
    trouble=0
    tick
    by=$((${ended_at:-$clock} + 1000))
    while :; do
        left "$by"
        state=0
        instance_child "$remaining" || state=$?
        case "$state" in
        1 | 4) break ;;
        2)
            echo "::error::($try) couldn't look at what Flatpak lists, so whether instance $instance is gone isn't known" >&2
            trouble=1
            break
            ;;
        esac
        tick
        if [ "$clock" -ge "$by" ]; then
            echo "::error::($try) instance $instance was still listed 10 seconds after its start had ended" >&2
            trouble=1
            break
        fi
        sleep 1
    done
    return "$trouble"
}

# Ends the app this check started, and waits until Flatpak no longer lists it. Not 0 when something may be left.
end_app() {
    [ -n "$launcher" ] || return 0
    ended=0
    end_start || ended=1
    unlisted || ended=1
    return "$ended"
}

# Looks for the sleep of try $1, `sleep $2`: the process whose number the tab's shell wrote down, running as that
# sleep. Leaves its number in `pid` and when it began in `at`. That time is written down the first time only: a
# process found under the number later that began at another time is another process, and not this check's.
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
    first=""
    { read -r first < "$work/$1.at"; } 2> /dev/null || true
    if [ -z "$first" ]; then
        echo "$at" > "$work/$1.at" || return 2
    elif [ "$first" != "$at" ]; then
        return 1
    fi
}

# Ends the sleeps of (e) that weren't seen ending: found by what the tabs wrote down, not by what this check
# remembers, so one that was started a moment before the way out is found too. A tab whose app was started gets
# three seconds to write its number down, the app being ended by now. Each sleep is signalled only while it is
# the process that was looked at, and then looked for again. Not 0 when one may be left.
probes_away() {
    away=0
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
            left_running="$left_running process:$pid"
            away=1
        fi
    done
    return "$away"
}

# The way out. $1: the exit code, when a signal is the reason.
cleanup() {
    code=${1:-$?}
    # Nothing interrupts the way out, and every wait in it has an end. Where nobody reads what it says any more, a
    # line it can't write fails, and the next step is made.
    deaf
    trap - EXIT
    set +e
    # A signal may have come while the shell's own messages were turned away for a moment.
    exec 2>&4
    held=""
    signalled=""
    leaving=yes
    # A sudo that was cut off may have given the file its name without the check noting it. The file is the one kept
    # open, so that can be told.
    if [ -n "$stage" ] && [ -z "$policy_owner" ] && named=$(stat -c %d:%i "$policy" 2> /dev/null) \
        && [ "$named" = "$(stat -L -c %d:%i /dev/fd/9 2> /dev/null)" ]; then
        policy_pinned=$named
        policy_owner=$mine
        echo "::warning::$policy is the check's own file: sudo was cut off once it had given the file that name" >&2
    fi
    # A folder it may have made in the same way can't be told from somebody else's. Until `managed_was` is set, the
    # check is still making them.
    if [ -z "$managed_was" ]; then
        for folder in $absent; do
            case " $folders_made" in
            *" $folder="*) ;;
            *) if [ -e "$folder" ]; then unsure="$unsure $folder"; fi ;;
            esac
        done
    fi
    policy_away || [ "$code" != 0 ] || code=1
    end_app || [ "$code" != 0 ] || code=1
    probes_away || [ "$code" != 0 ] || code=1
    # One that couldn't be kept open is named below, like a folder.
    if [ -n "$locked" ] && [ "$locked" != unknown ]; then
        result=0
        folder_away "$lock" "$locked" || result=$?
        case "$result" in
        0) locked="" ;;
        10)
            echo "::error::$lock was gone before the check took it away: somebody else removed it, so another trial may have run beside this one" >&2
            locked=""
            [ "$code" != 0 ] || code=1
            ;;
        11)
            echo "::error::$lock isn't the one the check made any more, or not as the check left it: left as it is, it may be another trial's" >&2
            locked=""
            [ "$code" != 0 ] || code=1
            ;;
        esac
    fi
    remains=""
    if [ -n "$policy_pinned" ]; then remains="$remains $policy"; fi
    for entry in $folders_made; do remains="$remains ${entry%%=*}"; done
    remains="$remains $left_running"
    if [ -n "$locked" ]; then remains="$remains $lock"; fi
    for folder in "$stage" "$work"; do
        if [ -n "$folder" ] && ! rm -rf "$folder"; then remains="$remains $folder"; fi
    done
    # shellcheck disable=SC2086 # one word for each thing
    set -- $remains
    if [ "$#" != 0 ]; then
        echo "::error::the check couldn't take away what it made. Still there, to take away by hand: $*" >&2
        [ "$code" != 0 ] || code=1
    fi
    for folder in $unsure; do
        echo "::error::$folder is there, and wasn't when the check last looked. Either somebody else made it, or the check did and was cut off before it could note that. It can't tell, so the folder stays. If nobody else made it: sudo rmdir $folder" >&2
        [ "$code" != 0 ] || code=1
    done
    if [ -n "$clock_lost" ]; then
        echo "::error::the kernel's clock (/proc/uptime) couldn't be read, so the times the check went by aren't known" >&2
        [ "$code" != 0 ] || code=1
    fi
    if [ "$code" = 0 ] && [ -n "$summary" ]; then echo "$summary"; fi
    exit "$code"
}
exec 4>&2
trap cleanup EXIT
trap 'on_signal 129' HUP
trap 'on_signal 130' INT
trap 'on_signal 131' QUIT
trap 'on_signal 141' PIPE
trap 'on_signal 143' TERM

[ "$me" != 0 ] || fail "run it as the account the Flatpak is installed for, not as root: it asks sudo itself"
command -v flatpak > /dev/null || fail "flatpak isn't installed"
command -v timeout > /dev/null || fail "timeout (coreutils) isn't installed: the check gives every question to Flatpak an end with it"
command -v cmp > /dev/null || fail "cmp (diffutils) isn't installed: the check compares its policy file byte for byte with it"
asked 20 info "$app" > /dev/null 2>&1 || fail "the Flatpak $app isn't installed for this account"
[ -n "${DBUS_SESSION_BUS_ADDRESS:-}" ] || [ -S "${XDG_RUNTIME_DIR:-/run/user/$me}/bus" ] \
    || fail "no session bus, which the Flatpak needs to start anything on the computer: run it inside dbus-run-session"
[ -n "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ] || fail "no display for the window: run it inside xvfb-run -a"
[ -r /proc/self/stat ] || fail "no /proc, by which the check follows the processes it started"
tick

# Whether a Shellglow is open in this account: listed by Flatpak, or running outside it. $1: the seconds Flatpak
# has to answer. A look that fails isn't "none".
shellglow_open() {
    list=$(instances "$1") || fail "flatpak ps failed or didn't answer, so whether a Shellglow is running isn't known"
    if printf '%s\n' "$list" | awk -v app="$app" '$2 == app { found = 1 } END { exit !found }'; then return 0; fi
    found=0
    pgrep -u "$me" -x shellglow > /dev/null || found=$?
    case "$found" in
    0) return 0 ;;
    1) return 1 ;;
    *) fail "pgrep failed, so whether a Shellglow is running isn't known" ;;
    esac
}
# One that has just ended (packages.yml runs this app for a picture right before) is still listed for a few
# seconds: it gets ten to go. One that is open stays, and the check doesn't start beside it.
from=$clock
while :; do
    left $((from + 1000))
    shellglow_open "$remaining" || break
    tick
    [ $((clock - from)) -lt 1000 ] || fail "close Shellglow first: only one runs for an account"
    sleep 1
done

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
gone "$lock" || fail "couldn't take $lock: another trial runs on this computer, or one that was killed or cut off left the folder (then: sudo rmdir $lock)"
made=0
held=yes
sudo mkdir -m 755 "$lock" || made=$?
if [ "$made" = 0 ]; then
    locked=unknown
    if pin "$lock" 5; then locked=$pinned; fi
    release
    [ -n "$pinned" ] || fail "couldn't keep $lock open, so it can't be told from another trial's: take it away by hand (sudo rmdir $lock)"
else
    if [ "$made" -gt 128 ] && [ -e "$lock" ]; then unsure=$lock; fi
    release
    fail "couldn't take $lock: another trial has just begun on this computer, or sudo said no or was cut off"
fi

# A policy that is there would change what every try shows, and isn't this check's to move. Looked at now, and
# once more just before the check creates its own.
policy_tree_clear() {
    absent=""
    for part in "$etc" "$policies" "$managed"; do
        [ ! -L "$part" ] || fail "$part is a link: the Flatpak can't read a policy through one"
        [ -d "$part" ] || [ ! -e "$part" ] || fail "$part isn't a folder"
        [ -e "$part" ] || absent="$absent $part"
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
# What the check keeps open for itself (4 to 9) isn't handed on.
start() {
    try=$1
    shift
    instance=""
    mkdir "$work/profile-$try"
    held=yes
    flatpak run --instance-id-fd=3 "$app" --profile "$work/profile-$try" "$@" \
        > "$work/$try.log" 2>&1 3> "$work/$try.instance" 4>&- 5<&- 6<&- 7<&- 8<&- 9<&- &
    launcher=$!
    release
}

# What the app itself said in a try, for whoever reads a failure: a command that never ran, or a tab that was
# refused, shows in the window and nowhere else.
said() {
    echo "--- what the app said in ($1):" >&2
    sed 's/^/    /' "$work/$1.log" >&2 || true
    echo "--- flatpak ps:" >&2
    asked 10 ps >&2 || echo "    (flatpak ps failed, or didn't answer within 10 seconds)" >&2
}

# What a try says when its app didn't end as it should.
ended_badly() {
    said "$try"
    fail "($try) the app the check started didn't end as it should"
}

# Ends the start of the try that is on, and fails when that didn't go as it should.
stop() { end_app || ended_badly; }

# Waits for a file, $2 seconds at most on the kernel's clock, and leaves in `took` how many it took, begun ones
# counted whole.
appears() {
    tick
    from=$clock
    while :; do
        shown=""
        [ ! -e "$1" ] || shown=yes
        tick
        took=$(((clock - from + 99) / 100))
        [ -z "$shown" ] || return 0
        [ $((clock - from)) -lt $(($2 * 100)) ] || return 1
        sleep 1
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
# The file is the check's own from its first moment: made here, in a folder only this account can use, and kept
# open from then on. Root gives it its name among the policies, a second name for the same file, which fails
# where anything has that name; then the first name goes, and root makes the file its own. A second name needs
# the same file system, so the folder is one this account can make on the policies' file system.
there=$(stat -c %d "$managed") || fail "(b) couldn't look at $managed"
# The folder as it is now, which is root's and nobody else's to change (made so a moment ago, or found so): the
# app passes over every file in a folder that isn't. It has to be like this at every look at the file.
managed_was=$(stat -c '%d:%i %u %a' "$managed") || fail "(b) couldn't look at $managed"
for place in /var/tmp "$home"; do
    if [ "$(stat -c %d "$place" 2> /dev/null)" = "$there" ] && stage=$(mktemp -d "$place/shellglow-check.XXXXXX"); then break; fi
done
[ -n "$stage" ] || fail "(b) neither /var/tmp nor $home is on the file system of $managed: this account has nowhere to make the file that root then names as a policy"
(umask 022 && printf '%s\n' "$wanted" > "$stage/check.json" && chmod 644 "$stage/check.json" \
    && chown "$mine" "$stage/check.json") \
    || fail "(b) couldn't write $stage/check.json"
pin "$stage/check.json" 9 || fail "(b) couldn't keep $stage/check.json open"
held=yes
if sudo ln -T "$stage/check.json" "$policy"; then
    policy_pinned=$pinned
    policy_owner=$mine
fi
release
[ -n "$policy_pinned" ] || fail "(b) couldn't give the file the name $policy (the reason is above). A file of that name is somebody else's, and stays"
rm -f "$stage/check.json" || true
result=0
policy_do root || result=$?
[ "$result" = 0 ] || policy_failed b "$result" "before the try"
result=0
shell_refused b || result=$?
case "$result" in
0)
    policy_stood b
    echo "    no trace of the command in $patience s or once the app was ended, and the app ran until then"
    ;;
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
policy_do account || result=$?
[ "$result" = 0 ] || policy_failed c "$result" "before the try"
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
    # A shell that opened because the file was gone, or wasn't one the app would use from root either, would be
    # no control at all.
    policy_stood c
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
policy_away || fail "(c) what the check made for the policy couldn't be taken away, or wasn't as the check left it (the reason is above)"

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
# process and no other. The 10 seconds run from the last look that found the app's start running, which is before
# the app ended, and the sleep has to be found gone by a look made before they are over: what Flatpak took to
# answer, or to stop listing the instance, gives the sleep no more time, and a first look that comes late shows
# nothing.
ends_with_the_app() {
    # shellcheck disable=SC2016 # expanded by the shell in the tab, not here
    start "$1" --exec "$(printf '%secho $$ > %s/%s.pid && exec sleep %s' "$3" "$work" "$1" "$2")"
    tick
    from=$clock
    while :; do
        seen=0
        probe_seen "$1" "$2" || seen=$?
        [ "$seen" != 0 ] || break
        if [ "$seen" = 2 ]; then
            stop
            said "$1"
            fail "(e) couldn't look at process $pid, which the tab started, so its ending would show nothing"
        fi
        tick
        if [ $((clock - from)) -ge 3000 ]; then
            stop
            said "$1"
            fail "(e) the tab started no 'sleep $2' on the computer, so its ending would show nothing"
        fi
        sleep 1
    done
    echo "    'sleep $2' runs on the computer as process $pid"
    end_start || ended_badly
    if [ -z "$last_ran_at" ]; then
        said "$1"
        fail "(e) the app had ended before the check ended it, so what ended 'sleep $2', and when, isn't shown"
    fi
    while :; do
        state=0
        same_process "$pid" "$at" || state=$?
        # Read after the look: what the look found was so no later than this.
        tick
        spent=$((clock - last_ran_at))
        part=$((spent % 100))
        [ "$part" -ge 10 ] || part=0$part
        gone="$((spent / 100)).$part s after the app's start was last seen running"
        case "$state" in
        1)
            [ "$spent" -le 1000 ] || {
                said "$1"
                fail "(e) 'sleep $2' (process $pid), started in a tab, was first seen gone $gone: that doesn't show it gone within 10 seconds"
            }
            break
            ;;
        2)
            said "$1"
            fail "(e) couldn't look for process $pid, so whether 'sleep $2' ended isn't known"
            ;;
        esac
        if [ "$spent" -gt 1000 ]; then
            said "$1"
            fail "(e) 'sleep $2' (process $pid), started in a tab, wasn't seen gone within 10 seconds: it was still running $gone, or a moment before"
        fi
        sleep 1
    done
    : > "$work/$1.done"
    unlisted || ended_badly
    echo "    it was gone $gone"
}

echo "(e) a sleep that a tab started ends with the app"
ends_with_the_app e1 4243 ""
# The first one ends from its terminal's hang-up alone, as in any terminal. This one ignores that, so something
# else ended it: Flatpak tells the computer's side when the app is gone. Which signal it was isn't looked at.
ends_with_the_app e2 4244 "trap '' HUP; "

summary="the installed Flatpak: a tab opened this account's shell on the computer; under root's policy the command left no trace, and under the account's the shell opened; bash ran the script file on the computer; both sleeps ended with the app"
