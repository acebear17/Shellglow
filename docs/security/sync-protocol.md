<!-- SPDX-License-Identifier: GPL-3.0-only -->
# Sync protocol

- **Status:** Draft. It goes with [ADR 0068](../adr/0068-encrypted-sync-through-a-folder-the-person-owns.md), which
  is Proposed. Nothing here is built.
- **Missing:** the exact bytes (section 11) and the model (section 12). ADR 0068 isn't accepted before both are there.

ADR 0068 decides what sync is and what it must never do. Its promises are named P1 to P14 there. This document says
how: every rule a device follows so that they hold. Where the two disagree, the ADR is right.

This document can change without a new ADR, as long as every promise still holds. When a rule the model covers
changes, the model is run again (section 12). A change to a promise is a change to the ADR.

## 1. Words

| Word | Meaning |
|---|---|
| Device | One vault on one account, paired into a group. It has an id, made from its public keys |
| Group | The devices that were paired with each other. They share one folder. Its id comes from the keys of the first device |
| Entry | One signed statement in the list of devices: a device added, removed, given a new id, and so on |
| Write | One version of a device's file. Each has a counter, one higher than the write before |
| Key message | The signed message that brings a new group key to the devices that stay |
| Counts | An entry, a write or a key counts on a device when that device acts on it. What doesn't count changes nothing there |
| The cut | The last entry and the last write of a removed device that still count. The removal names them |
| Gone | An id that was removed, that left, or that its device gave up for a new one |
| Seen | The person has answered for it on this computer (ADR 0068 D10) |
| Not there yet | A file or an item that is waited for. What is known stays, and nothing is deleted |
| A member that lies | A device of the group that someone else controls. It has real keys, and adds, removes, hides and signs as it likes |

## 2. Keys

Where they are kept, and the algorithms, are in ADR 0068 D4 and D6.

| Key | Made | Held by | Changes when |
|---|---|---|---|
| Group key, 256 random bits | By the first device. The next one by the remover, by a device that stays when one leaves, or by a device with a new id | Every device of the group | A device is removed, leaves or gets a new id |
| Secrets key, 256 random bits | By the first device to turn the second switch on. The next one by a holder that stays | Devices with that switch on | A device is removed or leaves, or a holder turns the switch off or gets a new id |
| Receiving pair (MLKEM1024-P384) | By each device, for itself | The private half never leaves the device | The device gets a new id |
| Signing pair (MLDSA87-ECDSA-P384-SHA512) | By each device, for itself | The same | The same |
| Pairing pair (MLKEM1024-P384) | By the new computer, for one pairing | Memory only | Wiped when the pairing ends |
| File key | From the group key and a fresh salt, for each write | Nobody keeps it | Every write |

**The secrets key.**
- With no holder in the list, the device that turns the switch on makes the key and signs itself in as its holder.
- With a holder, the person allows it on one of them, with the master password there. That holder seals the key to
  the new one's receiving key and signs it into the list as a holder.
- A device never takes up a secrets key by itself. Two that were made apart are joined only by the person.
- Turning the switch off wipes the key there, and the device signs that. A holder that stays then makes a new one,
  sealed only to that key's holders in the list.
- Of two made for the same holders at once, the one from the lower device id counts.
- After a removal it is made again for the holders that stay: by the remover when it is one of them, or else by the
  first holder to unlock. A holder that was left out gets it as a member gets the group key (section 6.3).

**A new id.** After a new recovery code (ADR 0022), or when a computer finds it was put back (section 9), the device
makes new keys and goes on under the id they give. It gives up the old id by a signed entry, and makes the next group
key, and the next secrets key if it holds one.

## 3. The list of devices

### 3.1 Entries

An entry says one thing, and names its kind.

| Kind | Says | Signed by |
|---|---|---|
| First | The group starts with this device. Its keys give the group its id | The device |
| Add | A device joins: its id, a name no other device of the group has, and its public keys | The device itself, and the one that added it |
| New id | A device gives up its id and goes on under another, with new keys | The old id, and the new one |
| Remove | A device is out, and where its cut is | The remover |
| Leave | This device is out | The device |
| Holder | A device holds the secrets key, or holds it no longer | The holder that gave it, or the device itself when it is the first. For "no longer", the device itself |
| Close | The group is closed (Start again) | The device that closes it |

Every entry also names:
- the group;
- **the entry it follows**, so the list has an order;
- **its signer's own entry before it**, so what one device signed is a single line.

A device's id is made from its public keys, and its entry is signed by the device itself. So no entry can list a
device under keys that aren't its own. A key is sealed only to an entry that both the device and the one that added
it have signed. Every entry is checked back to the first device.

The whole list is inside every device's file and every key message, always sealed. Each device shows when one was
added, removed or given a new id, and by which.

### 3.2 Who can add

Only a device on the current group key can add one, and only by pairing (section 4).

### 3.3 Three rules

They keep the list the same on every device, whatever order the files arrive in.

1. **A removal names the cut.** What the removed device signed after it is refused: it adds no device and no key. The
   same holds for an id a device gave up. Of several removals of one device, the one with the earliest cut counts,
   everywhere.
2. **A removal never comes undone.** When a removed device had itself removed another, and a device that stays had
   taken that, the other stays out (section 3.4).
3. **Two entries from one id that follow the same entry** mean its keys are in two hands. The id counts as given up at
   that point, nothing it signed after counts, and each computer that used it is paired again.

**Their order.** Where they meet, rule 3 is looked for first. The question about two devices that remove each other
(section 6.5) is asked before any removal is signed again under rule 2.

### 3.4 What a removed device signs later

- What it signed after its cut adds nothing, and asks nothing.
- A removal it signed after its cut counts only on a device that stays and had taken it before learning that its
  signer was removed. Rule 2 keeps it there. That device signs it again in its own name, so it then holds everywhere.
- One that arrives too late to count is shown, for the person to make again.
- The one exception is a removal of the device that removed it. That may have been made apart, and is handled as two
  devices that remove each other (section 6.5).

This is how a removed computer that still gets the folder can remove others on a device that hasn't seen its removal
yet. ADR 0068 lists that under What isn't promised. The other way round, a stolen computer could come back in.

## 4. Pairing

1. On a computer already in the group, the person chooses **Add a device** and types the master password. Shellglow
   shows the pairing code.
2. On the new computer, the person chooses the same folder, types the code, and types that computer's master password.
3. The new computer makes its own keys (section 2), and the pairing pair, kept in memory. It leaves the request in
   the folder.
4. The pairing computer shows the new one's name and the check word. The new computer shows the same word, and the
   person compares them. On **yes**, the pairing computer signs the new entry in the list and leaves the answer in
   the folder.
5. The new computer checks that the list holds its own entry, with its own keys, and stops when it doesn't. Both wipe
   the code and the pairing pair, and remove the pairing files.

**The code.** 130 random bits, shown as 26 letters and digits. It works once, for 15 minutes, and is kept in memory
only. Making one takes the master password.

**The request**, from the new computer:
- is sealed under a key made from the code;
- holds the new computer's own entry for the list, signed by it, and the public half of the pairing pair;
- holds nothing secret.

**The check word** is made from the request, and both screens show it. It catches a mix-up, as when two computers are
paired at once. It is no second secret: the code is what keeps others out.

**The answer**, from the pairing computer, once the person said yes there:
- is sealed to the pairing pair **and** the code. Its key is `HKDF-SHA-512` over the shared secret and the key from
  the code, with the SHA-512 of the whole exchange as salt;
- holds the group key, the list with the new entry signed by the pairing computer, the newest file it has seen from
  each device (section 9), and what the person has already seen there.

**What is refused.**
- A request that the key from the code doesn't open: a wrong, expired or used code.
- Copies of one request count once. Two different requests for one code cancel the pairing and say why.
- Locking the vault on either side cancels it. So does closing the guide.
- The new computer stops when the list in the answer doesn't hold its own entry, with its own keys.

**Where the new one starts.** From what the pairing computer holds: the items, their versions, and the newest write
seen from each device. It takes as seen what was seen there. It has nothing of its own to compare, so pairing trusts
the computer it is done from.

## 5. Files

### 5.1 Names

A file has a fixed name made from its device's id, at the top of the folder. Only files named for a device of the
group are opened, and whose a file is comes from its signature, never from its name. Everything else is left alone:
conflict copies, older versions a sync program keeps, leftovers of a write. Each device clears its own leftovers.

### 5.2 What a file holds

- **A header**, authenticated and not sealed: magic, format and data versions, group id, which group key, device id,
  write counter.
- **Sealed contents:** the list of devices; the newest write counter this device has seen from every device, its own
  too (section 9); every item that syncs from it, as it is now, with its versions; its own part of everything it
  changed, also of passwords it holds no longer; what is left of deleted items (section 7.6); and saved passwords,
  each sealed again under the secrets key and bound to its item, version and device.
- Contents are padded to fixed steps and not compressed. Device names and the list are always sealed.
- **The key** is new for each write: `HKDF-SHA-512(group key, fresh 256-bit salt, "shellglow/sync/v1/file" ‖ group id
  ‖ device id)`.
- **The signature** covers the whole sealed file, with the label of its kind. So no member can write a file in
  another's name, and a device knows its own file from a forgery. A signature can have more than one valid form, so a
  file is told apart by what was signed, never by its bytes.

### 5.3 Reading

A device looks at the folder when the vault opens and about once a minute after, off the UI thread, and opens only
what changed. A file kept only in the cloud is asked for from the system.

Each file is checked in this order:
1. Its name is one of the group's, and it is an ordinary file of at most 64 MiB. Links aren't followed, and reading
   has a time limit.
2. The signature is its device's, over the whole file. This needs no group key, and where the signature sits is the
   same in every version of the format.
3. The format and data versions are ones this Shellglow understands.
4. The group key it names is one this device holds, and the key commitment matches, before anything is decrypted.
5. The contents open, and say what the header says.

What follows from each:
- **Fails check 1, 2 or 5, or the commitment in check 4** (damaged, half-copied, not fetched, forged): the file
  counts as not there yet. What is known stays, nothing is deleted, and the next look tries again. The sync status
  says which device's file is waiting.
- **Signed, but from a newer Shellglow than this one understands** (check 3): sync stops here and says to update
  Shellglow. It would otherwise drop what it doesn't know and pass that on.
- **Signed, but under a group key this device doesn't hold** (check 4). Each key names the one it follows. Under a key
  that follows this device's, and newer than the last file seen from its device, the group has moved on: this device
  stops writing and waits for the key message (section 6), and the sync status says so. After a week without one, it
  says to pair this computer again. Under an earlier key, the file only waits for its own device to move.
- **Older than one already seen from that device:** the folder was put back (section 9).

### 5.4 Writing

- A device writes only its own file, and the whole of it each time.
- **It never replaces its own file without having read the one that is there** (section 9). While that one can't be
  fetched, the write waits.
- Its own counter, and what the file says, are saved with the items in one step that survives a power cut, before the
  folder is written.
- A file that would pass the 64 MiB limit isn't written, and the device says so.
- Changes made within a few seconds of each other are written once.
- Files are replaced as ADR 0060 says, and take the folder's permissions, so the sync program can read them.
- **Locking and quitting never wait for the folder.** The file is sealed and signed in memory, the keys are wiped, and
  the bytes are written after. When that fails (a share that is gone), the file is made again after the next unlock.

## 6. Group keys and removal

### 6.1 The key message

The device that removes another signs the removal and makes a new group key. Its message is signed, names the key it
follows, and holds the list of devices and the new key, sealed to the receiving key of each device that stays. Every
device that has the message keeps a copy and puts it back in the folder when it goes missing, so a late device
doesn't depend on the remover.

### 6.2 Taking it

Each device takes the message at its next unlock. It says which device removed which, moves to the new key and writes
its file again. It keeps the old key, for reading only, until it has seen a file under the new key from every device
that stays. From the removal on, it refuses what the removed device signed after its cut (section 3.3).

### 6.3 A member that was left out

A device that stays may have added one while the removal was made. A device with the current key that sees such a
member seals the key to it, as the message would have.

### 6.4 Removals made apart

- When two new keys shut out different devices, the devices that stay write under neither. One of them makes the next
  key, which shuts out all of those.
- That holds too when one of the removers was itself removed since (section 3.4).
- Of two keys that shut out the same devices, the one from the lower device id counts.
- A key made by, or sealed to, a device that any removal shuts out, or that isn't in the list, never counts.

### 6.5 Two devices that remove each other

Each keeps to its own removal. Every other device that sees both stops and asks its own person which to follow, and
takes no answer from another device. The one not followed is closed for good there: nothing it signs counts again, so
it can make a device ask only once. Different answers on two devices split the group, and each says so.

### 6.6 What the removed device added

- An id it gave itself (section 2) goes with it.
- For each device it added, and each those added in turn, the screen asks whether to remove that too.
- The screen also names the devices it gave the secrets key to.

### 6.7 Leaving

A device where sync is turned off, or forbidden by policy, signs that it left and wipes its keys. A device that stays
makes the next keys at its next unlock. When the folder can't be reached at that moment, the person removes the device
from another one.

### 6.8 A device that finds itself removed

It stops, and says which device removed it. It offers to pair again, or to start again when the person didn't ask for
that removal.

### 6.9 Start again

It closes the group and makes a new one, and every device is paired again. A device that finds its group closed stops
and says so. A closing that a removed device signed after its cut is void, and a device that had stopped for it goes
on.

### 6.10 What the screen says at a removal

The removed computer keeps what it already had, and what it changed but hadn't sent stays only there. While it still
gets the folder, it can also read what the others write until each has moved to the new key, and hide the removal
from one that hasn't seen it. On such a device it can still remove others, which are then paired again. It can make
each other device ask once which removal to follow. So the screen shows which devices have moved, lists every saved
password and key that was ever under a key that computer held, to change on the servers, and says to take away its
access to the folder.

## 7. Versions and merging

### 7.1 Versions

- Each item carries a version: one counter for each device that changed it, saved with the item in one step.
- **A version steps when a field that syncs changes, and only then.** What Shellglow notes by itself (last use) steps
  nothing.
- Undo is a change like any other: it steps the version, and never puts an old one back. It is offered only while the
  item is as that step left it.
- Items get their versions with the Shellglow that brings sync, as a step up of the profile's version. An older
  Shellglow then refuses the profile, as it does today, rather than change it blind.
- On a profile that is away from its own computer (ADR 0068 D2), changes still get their versions, and go out once it
  is back.

### 7.2 Where a change started

A change made here carries the version it started from. When the item moved on meanwhile (an editor left open while a
change arrived), the two were made apart.

### 7.3 Comparing two versions of one item

| The two | Result |
|---|---|
| One followed the other | It replaces it |
| Made apart, and the same in every field that syncs | They merge silently |
| Made apart, and different, also when in different fields | Conflict |
| The same version with different contents | Conflict |
| A deletion, against a change made apart | Conflict |
| Moves made apart that would put a group inside itself | Conflict |

Clocks never decide.

### 7.4 A conflict

This computer keeps its own value in use, keeps every other beside it, and asks which to keep. Many can be settled
with one choice. For a password, it shows the names, devices and times, never the values.

### 7.5 Whose part of a version is believed

A device's own part of a version is believed only as far as that device's own file shows it.
- **While that device is in the group** and its file hasn't arrived, the item waits as not there yet, and the sync
  status names the device whose file is waited for.
- **For an id that is gone,** its parts count up to its last write that counts (section 3.3), as the devices that stay
  hold them. What they took from after that is dropped where the person hadn't seen it yet. What they had seen goes
  on as their own change, and still says where it came from.
- **A device that joins** takes the pairing computer's word (section 4).

### 7.6 Deleted items

A deleted item leaves only its id and versions, and a group also the group above it. That is kept for a year, and
until every device of the group has seen the deletion. The list of devices says when one hasn't been heard from for
long, so it can be removed.

### 7.7 Items that name others

- An item that names one which hasn't arrived yet (a group, a sign-in, a key, a jump host) is kept, shown as
  incomplete, and not used until it is whole.
- One that was removed elsewhere isn't waiting. A removed group means the group above it. A removed sign-in, key or
  jump host that something still names is a conflict.
- An id this computer keeps for itself, as for hosts from policy, is refused.

### 7.8 Joining a group again

The computer starts from what the group holds. What only it still has is shown, to add or drop. Where it differs on
an item both hold, that is a conflict.

## 8. Saved passwords and references

- A reference to a secret in a computer's vault travels only with that secret, under the secrets key, between
  computers that have the second switch on. The two have a version of their own, apart from the item's, so a computer
  without the switch can change the item and leave them as they are.
- Everywhere else the reference stays where it is, and is never sent, compared or overwritten. Whatever named it
  arrives set to **ask here**, and takes nothing in its place from a group above it. That holds for a host, a group,
  a sign-in, a key and a proxy alike, and while a secret hasn't arrived yet.
- Passwords that two computers each saved for one host count as the same when their values are. A manager's item and
  a saved password set for one host on different computers are a conflict.
- Only a device that holds the secrets key can change or remove a saved password.
- **A merge never takes a saved password or key away.** When another device removes or replaces what names one, what
  this computer saved stays until the person has seen that change here. Removals that arrive are listed in the sync
  status, to confirm or undo. The other values of a password in conflict are kept in the vault.
- The clean-up of unused secrets leaves alone whatever sync still holds: what waits, what is in conflict, and what a
  removal that isn't confirmed yet named.
- **A saved password goes into the vault before the profile notes it.** At unlock, one that the profile notes and the
  vault lacks counts as not arrived, and is taken again. So a vault put back alone loses nothing for good.

## 9. Counters, and what was put back

- Each device remembers the newest write counter it saw from every device, its own too, and every file says those.
  It also notes the last of its own writes that it saw arrive in the folder.
- **The folder was put back** when the newest file from a device is older than the newest seen from it. That is
  named, as an older vault is (ADR 0020 D7). What is known stays, and each device writes its own file again.
- **A device reads its own file too.** One that is behind only by writes that never arrived is made again.
- **This computer was put back or copied** (a backup, a snapshot, a cloned disk, in whole or in part) when it finds a
  write of its own that is newer than it remembers, in its own file or in what another device's file says it saw, or
  an own file with the same counter and different contents. Then:
  - what it changed since counts as made apart from what its file holds, so neither wins silently;
  - what it takes from the file is seen first, like anything that arrives (section 10);
  - what only it has is shown, to add or drop;
  - it goes on under a new id with new keys (section 2), and says what happened;
  - nothing is paired again, unless two copies of one computer are both in use (section 3.3, rule 3).
- Whoever holds the folder can hold back new files. That can't be prevented, so the list of devices shows when each
  was last heard from.

## 10. What arrives

What arrives isn't used before the person has seen it here, apart from a short list of changes that can't matter
(ADR 0068 D10). These are the details.

- **Checking.** Every item is checked as one typed here would be. What an import refuses outright (a program on a
  share, say) is refused here too. What an import only takes off, such as references, stays. One that fails is kept,
  unused and named, so devices don't drift apart.
- **What passes unseen.** Only changes to a short list of fields that can't matter: a host's notes, colour, tags and
  the like, and its name, unless another host here has or had that name. Everything else counts, whether known today
  or added later: where it connects, what it runs, what it hands over, and how well the connection is protected.
- **What counts as a change to a host:** one on the host itself, on a group above it, on anything it uses (its
  sign-in, key, jump hosts, snippet or macro), and moving or removing any of them.
- **A snippet, macro or forward** that arrives, or that another device changed, asks before it runs or starts here,
  however it is started, and also when a macro runs it.
- **The answer.** The first time the person connects, Shellglow says what changed and which device's file brought
  it, and asks once. The sync status lists what waits, and the same answer can be given there. One answer covers
  that change for every host it reaches. A host that starts a program on this computer shows the program, and is
  answered by itself. Editing or copying a host that waits asks first, too.
- **No** puts back what this computer had, or removes what was new, as a change made here. The other computers then
  see that in turn.
- **Rules made here keep holding.** When a move or a removed group would take a host out from under an AI rule or a
  script's permission on this computer, or put it under one, the question says which. A rule that refuses keeps
  covering the hosts it covered until the person changes it.
- **Until the answer, nothing uses the host, by any way in:** AI access, scripts, scheduled transfers, forwards that
  start by themselves, reconnecting, a restored workspace, the command line, the check for hosts that answer. Each
  says why, and the sync status counts the hosts that wait.
- Turning sync off leaves what waits waiting.
- AI programs and scripts can't turn sync on, pair, remove a device or give these answers.

## 11. Still to be written

The rules above say what happens. These say exactly how, and are missing:

| Part | Missing |
|---|---|
| Files | Field order and sizes of the header, the padding steps, how the name is made from the device id |
| Entries and key messages | Their fields and encoding, and the label of each kind of signed thing |
| Pairing | The bytes of the request and the answer, how the code becomes a key, how the check word is made, the code's alphabet |
| Ids | How a device id is made from its public keys, and a group id from the first device's |
| Labels | Every string given to HKDF. Fixed so far: `shellglow/vault/v1/sync` and `shellglow/sync/v1/file` |
| Limits | The time limit for reading a file, and the "few seconds" within which changes are written once |
| Fields | For every field of every item, whether it syncs or stays (ADR 0068 D3), and the short list that passes unseen (section 10) |
| Vectors | Fixed test vectors for pairing and the file format, from the second, independent implementation |

## 12. The model

**What it covers:** pairing, the list of devices, key messages and removal (sections 2 to 6).

**Who attacks:** the three of ADR 0068.
- Whoever holds the folder: they read, delete, hold back, put back, copy and replace any file, and keep every copy.
- A removed device: the same, with every key it held.
- A member that lies.

For P4, each of them also learns the pairing code after the pairing ended.

**What it must show:**

| Promise | Shown as |
|---|---|
| P3 | The group key, the secrets key and what files hold stay secret from whoever holds the folder. No device joins without a code the person typed, and a new computer joins only the group whose device showed that code |
| P4 | The same, with the pairing code given away after the pairing ended. That breaking it takes both halves follows from how the algorithms are joined, and isn't modelled |
| P5 | Whatever a device takes as signed by another was signed by it. No entry that is taken lists a device under keys it didn't sign for |
| P6 | A key made after a removal stays secret from the removed device. Once a device has taken a removal, it takes nothing the removed device signed after its cut, and that device is never in its list again. The one exception is a removal of its remover, which asks the person (section 6.5) |
| P7 | After a removal, every device that stays reaches the new key without being paired |
| P8 | The secrets key stays secret from every device that isn't a holder, also one that lies |
| P10, for the list | Devices that took the same entries and gave the same answers hold the same list, in every order of arrival |
| P11, for the list | No state is reached where a device that has every file neither goes on nor asks |

**How.** What stays secret and who can sign is checked with ProVerif or Tamarin. Where the order of arrival is the
question, the model tries every order, for a group of at least four devices with two removals and a new id. That is
the smallest that holds two devices removing each other while a third watches, a remover that was itself removed, and
a device added while another is removed.

**Where it is kept.** In the repository, beside this document, with how to run it. It is run again whenever sections
2 to 6 change.

**What it leaves out:**
- merging of items and what arrives (sections 7 to 10), which are checked on the code, in every order of arrival
  (section 13);
- the algorithms themselves, which are taken as sound;
- the bytes, which the vectors and the fuzzing of ADR 0066 cover.

## 13. Cases the tests cover

Through core, with a fake folder, clock and binding. Each case names the promise it tests.

**Cryptography (P3, P4, P5).** The published vectors for MLKEM1024-P384 and MLDSA87-ECDSA-P384-SHA512. Fixed vectors
for pairing and the file format, made by a second, independent implementation from this text alone. Any change to
what a file says is refused before decryption. A file one member wrote in another's name is refused.

**Pairing (P3, P5).** A wrong, expired or used code. Swapped keys. A pairing computer that lists the new one under
other keys. An answer from someone without the code. Copies of one request, and two different ones. A lock half-way.
The guide, when the other computer's file is late or never arrives, or the guide is closed half-way.

**Removal (P6, P7, P10).**
- A removed device, with every key it held and the folder in its hands, can't read what is written under the new key
  or sign for anyone else. After two removals at once, neither removed device reads what follows.
- A removed device that signs an addition, a new id or the removal of a third device after the others moved changes
  nothing and asks nothing, in whatever order its files arrive.
- One that signs the removal of its remover makes each other device ask once, and never again.
- A device removes another, and is then removed by one that hadn't seen that: the first stays out on every device.
- One id that signs two entries after the same one.
- Two devices that remove each other end the same on every device that gave the same answer.
- Two removals of one device that name different cuts.
- A device that leaves, one that leaves while being removed, one that added a device before it was removed, and one
  added while another was removed.
- Key messages deleted from the folder. A file under the old key that arrives late. A new device beside one that is
  still under an earlier key. A device that was away for months, and one that was shut out.

**Vault (P2).** The vault file with its recovery code, or with its password on another account, never gives a sync
key. Nothing in the folder can be opened with a password, PIN or recovery code. After a new recovery code, the device
is still in the group, and an older copy of its vault opens nothing the others write once they have moved.

**Merging (P9, P10, P11).**
- Random edits on up to five devices, moves among them, with files arriving late, twice, out of order, cut short or
  rolled back, and every order tried for small cases. All devices end the same, and no change disappears without a
  conflict.
- The same with undo, two versions of Shellglow, conflict copies and leftovers in the folder, a device that left and
  joins again, and an item whose group, sign-in or jump host was removed elsewhere.
- A version part from a device whose file never comes. A device that joins after an id was given up or removed.
- The profile, the vault or both put back from a backup, with changes made before the folder is next read. The vault
  put back alone, and a stop between the vault and the profile.
- A write that never reached the folder isn't taken for a computer that was put back. A computer that was put back
  and can't read its own file doesn't write over it.
- An editor left open while a change arrives, undo after the file went out, and a connection that only notes last
  use.

**Passwords (P8, P9, P12).**
- With the second switch on, off, on at one end only, and turned on at two computers apart: a saved password reaches
  every computer that should have it, and no merge deletes or replaces one, also after hosts are removed elsewhere
  and Shellglow starts again.
- A device without the switch can't read, change or remove one. A device that says it holds the secrets key gets
  nothing without the person's answer.
- A host that arrives without its password, or before it, never takes a sign-in from a group. The same for a group, a
  sign-in, a key and a proxy.
- A key removed elsewhere keeps its private half here until that is confirmed.

**Arrivals (P12).**
- Every field of a host, a group and what a host uses either is on the short list or asks once, also through a group,
  a move or a removal.
- A field added later asks until it is listed, and stays on its computer until it is listed as one that syncs.
- Before the answer, no way in uses the host. A changed snippet, macro or forward asks however it is started.
- Two hosts that swap names ask.
- A host that a move or a removed group would take out from under an AI rule that refuses stays under it.

**Off, locking and folders (P1, P11, P13).**
- Where sync was never turned on, no sync key is made and no folder is read or written.
- With a folder that never answers, the vault locks at once and no key stays in memory.
- A file kept only in the cloud is fetched, and one that can't be is named in the sync status.

**Policy (P14).** Each rule in ADR 0068 D12 on every way in, a managed `true` that turns nothing on, exporting
forbidden, and a folder outside the allowed ones.
