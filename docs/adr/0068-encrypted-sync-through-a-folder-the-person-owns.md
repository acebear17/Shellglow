<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0068 — Encrypted sync through a folder the person owns

- **Status:** Proposed
- **Date:** 2026-12-22
- **Would amend, once accepted:** [ADR 0004](0004-runtime-data-and-enterprise-management.md) #3 (each item gets a
  version for each device, with a step up of the profile's version) and #5 ("Sync: none"),
  [ADR 0020](0020-vault-file-cryptography-and-user-binding.md) D6 ("Keys stay on the machine"),
  [ADR 0022](0022-recovery-codes.md) §1 (a new recovery code also renews the sync keys)
- **Relates to:** ADR 0020 (vault), [ADR 0060](0060-one-way-to-replace-a-file.md) (replacing files),
  [ADR 0064](0064-the-account-opens-the-vault-at-the-start-only.md) #7, ADR 0066 (fuzzing), issue #238
- **The rules in full:** [the sync protocol](../security/sync-protocol.md), a draft

## Context

Issue #238 asks to use the same hosts and saved passwords on several computers, through a folder the person already
syncs (Syncthing, Nextcloud, OneDrive, a network share). It asks for three things: a choice of folder, each device
authorised once without untying the others, and no silent overwriting of what another device changed.

It suggests a vault file that can be moved into that folder. ADR 0020 rules that out for good reasons. The vault is
tied to one account by a secret only that account's system can open (B). A vault several computers can open needs a
way in without B, and a copy of it in someone's cloud could then be attacked away from any of them. Two computers
writing one file through a sync program also lose each other's changes.

ADR 0020 D6 left sync to a decision of its own. This is it.

**The rule for this decision:** with sync off, nothing about Shellglow's security changes. With sync on, no existing
protection is weakened, and whoever holds the folder gets nothing they can read or guess at.

**What this record holds.** It decides what sync is (Decisions), what it must never do (What must hold), and what has
to be shown before it is accepted. The exact rules behind that are in [the sync protocol](../security/sync-protocol.md):
who is in the group when files arrive late or out of order, and how two changes merge. The bytes of every file go
there too, and are still to be written. That document can change without a new ADR while every promise here still
holds (Before this is accepted).

## How it works

Ana has a PC and a laptop, and a folder that OneDrive keeps the same on both.

1. She turns sync on at the PC and chooses that folder, then pairs the laptop once. For that, both computers are on.
2. She adds a host on the PC. The PC writes its sealed file in the folder. OneDrive uploads it, and she turns the PC
   off.
3. The next day she opens Shellglow on the laptop and unlocks its vault. The laptop reads the PC's file, sees what is
   new, and adds the host.

There are still two vaults, each tied to its own account, with its own master password. No vault is opened by two
accounts, and none is in the folder. **Shellglow never sends the files anywhere: it only reads and writes the folder.**
Getting the files to the other computer is the work of whatever keeps the folder in sync.

## Decisions

### D1 — The vault stays where it is
`vault.sgv` never leaves the account's own folder and stays tied to it. ADR 0020 D1 to D5 don't change. Each computer
keeps its own vault, master password, PIN and recovery code. What syncs is separate files, made for that purpose.

### D2 — Off by default, and passwords are a second choice
- The person turns sync on, chooses the folder in the system's dialog, and types the master password again. Without a
  vault, one is made first.
- Hosts and what belongs to them sync first. **Saved passwords and keys are a separate switch, off by default**, on
  each computer. A computer with it off neither sends its saved passwords nor can read the others' (D4).
- **The recommended way is to sync hosts only, and keep passwords in a password manager** (1Password, Proton Pass,
  Passbolt, Bitwarden or KeePassXC, ADR 0006 and 0031). The hosts carry references, and each computer gets the
  passwords from the manager. The manual and the documentation say so, and so does the switch itself: "Recommended:
  leave this off and keep passwords in a password manager. Your hosts still sync, and each computer gets their
  passwords from there."
- Sync needs a vault tied to the account. With `vault.require_user_binding` off and no B, it is refused. The sync keys
  name the computer they were made on. On another one (a roaming profile), sync stays off and says so.
- It runs only while the vault is open, and the sync status says when it is waiting for that. Startup never waits for
  it, and the UI thread never reads the folder.
- Only the person changes the folder, with the master password. This computer's file moves with it, and it joins no
  other group that way. A folder that already holds a group offers pairing. When the person says none of that group's
  computers is left, a new group is started there, with the master password, and the old files are left alone.

### D3 — What syncs

| Syncs | Never leaves the computer |
|---|---|
| Hosts, groups, sign-ins, snippets, forwards, macros | Master password, PIN, recovery code, B, every vault key |
| The public half of the person's own keys, and their certificates | Known host keys: each computer checks a server for itself |
| With the second switch: saved passwords, private keys and passphrases kept in the vault | Password managers' sign-in material (`own/…`) |
| | AI access rules and records, scripts and their permissions, settings, history, logs, hosts from policy |

What only means something on one computer stays there, and is never sent, compared or overwritten: local folders,
paths to key files, serial ports, and what Shellglow notes by itself (last use, the system it found). Every field is
listed as one that syncs or one that stays, down to the entries of a host's extra settings. One that isn't listed
stays.

A host, group, sign-in, key or proxy names its secret by a reference, and the two kinds differ:
- **One that names a password manager's item** syncs as it is. It means the same on every computer signed in to the
  same account there.
- **One that names a secret in this computer's vault** travels only with that secret, between computers that have the
  second switch on. Everywhere else it stays where it is, and whatever named it arrives set to **ask here**. It takes
  nothing in its place from a group above it, also while a secret hasn't arrived yet.

**A merge never takes a saved password or key away.** When another device removes or replaces what names one (a host,
a group, a sign-in, a key), what this computer saved for it stays until the person has seen that change here.
Removals that arrive are listed in the sync status, to confirm or undo. The details are in the protocol, section 8.

### D4 — The keys each device holds
- **The group key**, random and 256 bits, seals the files. No password, PIN or recovery code opens it, so the folder
  holds nothing that can be guessed.
- **The secrets key** seals saved passwords and keys inside the files. Only devices with the second switch on hold it.
  Turning the switch on shows which devices hold it already, and asks for the master password. When others hold it,
  the person also allows it on one of those, with the master password there. A device never takes up a secrets key by
  itself. Turning the switch off wipes the key there, and the holders that stay get a new one.
- **A key pair to receive keys** (ML-KEM-1024 with P-384) and **a key pair to sign** (ML-DSA-87 with ECDSA P-384).
  The group knows the public halves.
- They are kept in the device's own vault header as a slot of kind `sync`, in the fields a slot has today, sealed
  under `HKDF-SHA-512(DEK ‖ B, "shellglow/vault/v1/sync")` with a fresh nonce. It needs **both** the open vault and
  the account, and all of them are wiped from memory whenever the vault locks.
- So a stolen vault file with its recovery code doesn't open the sync folder. A vault restored with the recovery code
  gets a new B, and that computer is paired again.
- **A new recovery code** (ADR 0022) seals the slot again under the new vault key, in the same write. The device then
  goes on under a new id with new keys, and the group moves to a new group key. Once the others have moved, an older
  copy of the vault opens nothing they write, as ADR 0064 #7 says.

**The list of devices** says who is in the group. A device's id is made from its public keys. Its entry holds the id,
a name that no other device of the group has, and the public keys, and is signed **by the device itself and by the
one that added it**. So no device can list another under keys that aren't its own, and keys are sealed only to an
entry both have signed. Removals, new ids, and who holds the secrets key are signed entries too. Every entry is
checked back to the first device, whose keys give the group its id. Every device says when one was added, removed or
given a new id, and by which.

Files arrive late, twice and out of order, and a device of the group may lie. The rules that keep the list the same
on every device all the same are in the protocol, section 3. The rules for the keys are in its sections 2 and 6.

### D5 — Each device is authorised once, by pairing
- On a computer already in the group, the person chooses **Add a device** and types the master password. Shellglow
  shows a **pairing code**: 130 random bits as 26 letters and digits. It works once, for 15 minutes, and is kept in
  memory only.
- On the new computer, the person chooses the same folder, types the code, and types that computer's master password.
  The two computers then leave each other one sealed file in the folder.
- The first computer shows the new one's name and a short check word. The new one shows the same word, and the person
  says **yes**. The new computer gets the group key and the list of devices, and checks that the list holds its own
  entry, with its own keys.
- The code proves each side to the other, so whoever controls the folder can neither join nor lead a new computer into
  a group of their own. A key pair made for this one pairing makes the code worthless afterwards: with the code and
  every old copy of the folder, an attacker still has to break both ML-KEM-1024 and P-384.
- No other device is asked for anything or untied. Only a device on the current group key can add one. The new one
  starts from what the pairing computer holds, and takes as seen what was seen there (D10).
- When the new one takes the place of a computer that is gone (a restored vault, a new disk), the guide offers to
  remove the old one in the same step.

**A short guide leads the person through it**, since it takes two computers and a few steps. Each screen has one
thing to do and says what to do next on the other computer. It starts by saying both must be on with Shellglow open.
It shows how long the code still works, and whether the other computer's file has reached the folder yet, so a slow
sync program reads as waiting, not as a failure. Closing it cancels the pairing and removes its files.

Each step, and what each side refuses, is in the protocol, section 4.

### D6 — Cryptography
Everything in ADR 0020 D3 is used as it is: XChaCha20-Poly1305 with random nonces, HKDF-SHA-512, and an HMAC-SHA-512
key commitment checked before anything is decrypted. New here:

- **Receiving keys:** MLKEM1024-P384, as `draft-irtf-cfrg-concrete-hybrid-kems-04` defines it. That revision is the
  one built, and its test vectors are used.
- **Signing:** MLDSA87-ECDSA-P384-SHA512, as RFC 10073 defines it. Both halves must check out. A signature can have
  more than one valid form, so what was signed is told apart by its contents, never by its bytes.
- **Post-quantum.** Reading what was recorded, or signing in a device's name, takes breaking both halves: the
  post-quantum one and P-384. P-384 is the curve both documents pair with these, so there is one curve, not two.
- **Files.** Each write is sealed under a key of its own, made from the group key and a fresh salt, and the device
  signs the whole sealed file. So no member can write a file in another's name, and a file can be checked without the
  key that opens it. Contents are padded and not compressed. Device names and the list are always sealed.
- **Saved passwords** are sealed one by one under the secrets key, each bound to its item, version and device.
- **Dependencies.** `libcrux-ml-kem`, which ADR 0020 D8 set aside for this, and `libcrux-ml-dsa` from the same
  project. `p384` is already in the build through the SSH library. Its documentation says it was never independently
  audited, and nothing here rests on it alone. libcrux is what the vault already uses, so the `ml-kem` and `ml-dsa`
  crates the SSH library brings aren't. All are pinned with `=` and checked by `cargo deny`.

How each key is made is in the protocol, sections 2, 4 and 5. The exact bytes and labels are for it to fix (its
section 11).

### D7 — Each device writes only its own file
- The folder holds one sealed file per device, with everything that syncs from it as it is now, not a list of changes.
  The newest file is always enough: none that was missed matters, and a new device has no history to replay.
- A device never writes another's file, so sync programs have no conflicts to make, and no locks are needed.
  Everything else in the folder is left alone: conflict copies, older versions a sync program keeps.
- A device looks at the folder when the vault opens and about once a minute after. A file kept only in the cloud
  (OneDrive does that by default) is asked for from the system.
- A file that is damaged, half-copied or can't be fetched counts as **not there yet**: what is known stays, nothing is
  deleted, and the next look tries again. The sync status says which device's file is waiting.
- A file that checks out and comes from a newer Shellglow than this one understands stops sync here, and says to
  update Shellglow. It would otherwise drop what it doesn't know and pass that on.
- **Locking and quitting never wait for the folder.** The file is sealed and signed in memory, the keys are wiped, and
  the bytes are written after.

**Any folder the system shows as one will do.** It must let files be made, replaced and removed, and bring whole files
in the end, however late. Shellglow has no code for any one service. Before a release, OneDrive, Nextcloud, Syncthing
and an SMB share are tried on the systems they run on. The manual names those, and says others should work.

Files are replaced as ADR 0060 says. How one is named, checked and read is in the protocol, section 5.

### D8 — Nothing is overwritten silently
- Each item carries a version for each device that changed it, saved with the item in one step. So Shellglow knows
  whether one change followed another or both were made apart. **Clocks never decide.**
- A change that followed another replaces it. Changes made apart that differ are a **conflict**: this computer keeps
  its own value in use, keeps every other beside it, and asks which to keep. Many can be settled with one choice.
  For a password, it shows the names, devices and times, never the values.
- Changes made apart that are the same merge silently. A deletion against a change made apart is a conflict.
- Items get their versions with the Shellglow that brings sync, as a step up of the profile's version. An older
  Shellglow then refuses the profile, as it does today, rather than change it blind.
- **A computer that joins a group again** starts from what the group holds. What only it still has is shown, to add
  or drop.

Every case is in the protocol, section 7.

### D9 — A folder that lies, and a computer that was put back
- **A folder that was put back** shows a file older than one already seen. It is named, as an older vault is
  (ADR 0020 D7), and what is known stays.
- **A computer that was put back or copied** (a backup, a snapshot, a cloned disk, in whole or in part) finds a write
  of its own that is newer than it remembers. What it changed since then counts as made apart, so neither side wins
  silently, and what only it has is shown, to add or drop. It goes on under a new id with new keys, and says what
  happened. Nothing is paired again, unless two copies of one computer are both in use.
- **A device never replaces its own file without having read the one that is there.**
- Whoever holds the folder can hold back new files. That can't be prevented, so the list of devices shows when each
  was last heard from.

How each of those is noticed is in the protocol, section 9.

### D10 — What arrives is seen before it is used
The keys say a file came from one of the person's devices, not that it is harmless. A device that was taken over could
point a host at another server, to be handed the password this computer keeps for it.

- **A host that arrives, or that another device changed, isn't used here until the person has seen it here.** That
  holds too for a change to a group above it or to anything it uses, and for a snippet, macro or forward.
- Only changes that can't matter pass without that: a host's notes, colour, tags and the like, and its name, unless
  another host here has or had that name. A field added later counts until it is listed.
- **Seeing it takes one answer.** The first time the person connects, Shellglow says what changed and which device's
  file brought it, and asks once. The sync status lists what waits, and the same answer can be given there.
- **No** puts back what this computer had, or removes what was new, as a change made here.
- Until then nothing uses the host, by any way in: the window, AI access, scripts, the command line, background work,
  reconnecting and restored workspaces.
- **Rules made here keep holding.** When a move or a removed group would take a host out from under an AI rule or a
  script's permission on this computer, or put it under one, the question says which. A rule that refuses keeps
  covering the hosts it covered until the person changes it.
- AI programs and scripts can't turn sync on, pair, remove a device or give these answers.

The details are in the protocol, section 10.

### D11 — Removing a device takes one step
- The person picks the device on any other one and types the master password. **Nothing is paired again.**
- That device signs the removal and makes a new group key, sealed to the public key of each device that stays. Every
  device that has that message keeps a copy, so a late device doesn't depend on the remover.
- Each device takes it at its next unlock, says which device removed which, and moves to the new key. From then on it
  refuses what the removed device signs, **and no removal comes undone**. The secrets key is renewed too, for the
  holders that stay.
- The removed computer can't open the message, and can't sign for anyone else. For each device it had added, the
  screen asks whether to remove that too.
- Removals made at the same time end the same on every device: all of those devices stay out. One that a device has
  taken stays, also when its signer was itself removed since. **Two devices that remove each other** need the
  person: every other device then asks its own person which to follow, once.
- **What removal can't do, said on the screen.** That computer keeps what it already had. While it still gets the
  folder, it can read what the others write until each has moved to the new key, and the limits under What isn't
  promised hold. So the screen shows which devices have moved, lists every saved password and key that was ever under
  a key that computer held, to change on the servers, and says to take away its access to the folder.
- **Leaving only says so.** A device where sync is turned off, or forbidden by policy, signs that it left and wipes
  its keys. A device that stays makes the next keys at its next unlock.
- A device that finds itself removed stops, and says which device removed it. It offers to pair again, or to start
  again when the person didn't ask for that removal.
- **Start again** is a second choice, for a computer someone else may have controlled while its vault was open. It
  closes the group and makes a new one, and every device is paired again.

Every case is in the protocol, section 6, and what a removed device signs later in its section 3.4.

### D12 — Policy

| Key | Default | Effect |
|---|---|---|
| `sync.enabled` | false | The person's switch. A managed policy can only turn it off: the device then leaves the group (D11) at the next unlock, and is paired again if that is lifted |
| `sync.secrets` | false | Also sync saved passwords and keys. A managed policy can only turn it off |
| `sync.locations` | empty | Folders sync may use, with the folders inside them. Empty allows any |

- Policy never turns sync on for anyone: a managed `true` is ignored and logged. A recommended value is only where a
  switch starts (ADR 0063), and never removes keys.
- **The folder is the person's choice**, kept with the profile and not a setting, so policy never sets or moves it.
  When the folder in use is no longer allowed, sync stops there and says why.
- **Rules for exporting hold here too.** A managed `sharing.enabled` off forbids sync, and a managed
  `sharing.locations` limits the folder while `sync.locations` is empty. So an organisation that keeps hosts from
  leaving in files keeps that without a new policy.
- **What arrives passes the policy that saving here does.** With `vault.save_passwords` at `never`, whoever set it,
  no saved password is sent or taken. A reference to a source the organisation doesn't list is kept unused.
- A managed `vault.allow_recovery_code` off or `vault.require_external_provider` on also forbids syncing secrets, so
  an organisation that keeps secrets on one account keeps that without a new policy.
- One profile per account can sync. The sync keys name their profile, and another one is refused.

## What must hold

These are the promises. The protocol, the model and the tests are measured against them, and each has a name so they
can say which they cover. Three attackers are meant throughout:
- **whoever holds the folder**, with every copy it ever held;
- **a removed device**, with the folder and every key it held;
- **a member that lies**: a device of the group that someone else controls. It has real keys, and adds, removes,
  hides and signs as it likes.

| | Promise |
|---|---|
| P1 | **Off is off.** Where sync was never turned on, Shellglow makes no sync key and reads or writes no folder, and the vault and all that ADR 0020 protects are as they are today. Turning it off again wipes the sync keys, and what was waiting to be seen still waits |
| P2 | **The vault isn't in it.** No vault, vault key, master password, PIN, recovery code or B is in the folder, or can be worked out from what is. A sync key is reached only with the vault open on its own account: the vault file with its password or recovery code, anywhere else, gives none |
| P3 | **The folder can't be read or guessed at.** Whoever holds the folder reads no host, name or password, and finds nothing there that a password, PIN or recovery code opens. They can't change a file without that being noticed, add a device, or lead a new computer into a group of their own |
| P4 | **Recording it doesn't help later.** Reading what was recorded, or signing in a device's name, takes breaking both the post-quantum half and P-384. A pairing code learned after the pairing opens nothing |
| P5 | **A device signs only for itself.** No one can write a file, an entry or a key message in another device's name, or list a device under keys that aren't its own. A key is sealed only to an entry that both the device and the one that added it have signed. That holds against a member that lies |
| P6 | **Out stays out.** A removed device reads nothing written under a key made after its removal. Where its removal has arrived, nothing it signs afterwards counts, and no removal comes undone, whatever arrives later and in whatever order. That holds against a member that lies. The cases outside this are under What isn't promised |
| P7 | **Removing one doesn't untie the rest.** Removing a device takes one step on any other, and no device that stays is paired again. The cases outside this are under What isn't promised |
| P8 | **Passwords go only where they were switched on.** A device without the second switch can't read, change or remove a saved password or key. None gets the secrets key without the person's answer on a device that holds it. That holds against a member that lies, as long as it isn't one of the holders |
| P9 | **Nothing is lost silently.** A change replaces another only when it was made knowing of it. Changes made apart that differ are a conflict, never a winner that Shellglow picks, and no clock decides. No merge takes a saved password or key away. That holds too when a folder, a profile or a vault is put back from a backup |
| P10 | **Every device ends the same.** Devices that have the same files and gave the same answers hold the same list of devices and, in everything that syncs to them, the same items, however late, how often or in what order the files arrived. While a conflict is open, each keeps its own value in use |
| P11 | **Nothing waits without saying why.** Whatever sync holds back is named in the sync status, with what it waits for. Each wait ends when a file arrives, or by something the person can do there |
| P12 | **What arrives is seen before it is used.** A host, snippet, macro or forward that arrived, or that another device changed, is used by nothing here before the person has seen it here, apart from the short list of changes that can't matter (D10). A reference to a secret in another computer's vault arrives as **ask here** wherever the secret itself didn't arrive, and takes nothing in its place from a group. AI programs and scripts can't give the answer. That holds against a member that lies |
| P13 | **Sync never holds Shellglow up.** Startup, locking and quitting never wait for the folder, the UI thread never reads it, and every sync key is wiped from memory when the vault locks |
| P14 | **Policy holds.** Policy can forbid sync and never turns it on. What policy forbids saving or exporting here isn't sent through sync, and what arrives against it isn't used |

## What isn't promised

- **A device taken over while its vault is open** gives up everything that syncs to it, passwords too if it has that
  switch. It can add a device of the attacker's, and every other device says so when it sees one added.
- **A removed computer that still gets the folder** can read what the others write until each has moved to the new
  key, and can hide its removal from a device that hasn't seen it yet. On such a device it can still remove others,
  which are then paired again. It can make each other device ask once which removal to follow.
- **What a removed computer changed last.** What it hadn't sent stays only on it. What it wrote after the cut its
  removal names is dropped, except where the person had already seen it on a device that stays.
- **Two devices that remove each other** make every other device ask which to follow, and the removal that isn't
  followed is dropped there. Answered differently on two devices, that splits the group, and each says so.
- **Whoever holds the folder** can delete files, hold them back or put old ones back, and sees how many devices there
  are, when they write and roughly how much. A folder that was put back is noticed. Files that are held back only
  show as a device not heard from. A device kept from a new group key for a week says to pair that computer again.
- **Pairing trusts the computer it is done from.** The new one takes as seen what was seen there.
- **Copies someone else keeps.** Services such as OneDrive keep earlier versions of files, so an old password may
  stay there, sealed, after it was changed. New keys don't reach those copies. Key messages stay in the folder, so
  someone who later opens the vault of a device that stayed, and kept old copies of the folder, can read what was
  written under earlier keys too.

## Before this is accepted

This record stays Proposed until:

1. **The protocol is complete.** Every file, message and rule is written down to the byte, exactly enough for someone
   else to build it from that text alone. Today it is a draft: the rules are there, the bytes aren't (its section
   11).
2. **A model of pairing, the list of devices and removal is checked**, with all three attackers, and kept in the
   repository beside the protocol, with how to run it. It shows P3 to P8, and P10 and P11 for the list of devices
   (the protocol's section 12). What stays secret and who can sign is checked with ProVerif or Tamarin. Where the
   order of arrival is the question, the model tries every order for a small group.
3. **What the model finds is settled first.** A rule that breaks a promise is changed in the protocol. A promise that
   can't be kept is changed here, in the open, and listed under What isn't promised.

Merging of items (P9, and P10 for items) isn't in that model. It is checked on the code, with random edits and with
every order of arrival for small cases (How it would be checked).

After that, the protocol can change without a new ADR while every promise still holds. When a rule the model covers
changes, the model is run again. Changing a promise is amending this record.

## What was asked, and where it is

| Issue #238 | Here |
|---|---|
| Choose the folder | D2: any folder, for the synced files instead of the vault |
| Authorise each device once, without untying the others | D5, with a code made for that one device instead of the recovery code |
| Warn instead of overwriting | D8 |
| Opt-in, today's behaviour by default | D2 |

## Consequences

- **What the person accepts by turning it on:** hosts, and passwords if chosen, are then on every paired computer, and
  are as safe as the least safe of them, down to how each is unlocked.
- A host, snippet, macro or forward that was added or changed on one computer asks once on each other one before it
  is used there, unless only its notes, colour, tags or name changed. Most of those questions are about the person's
  own changes.
- Pairing needs both computers on, with Shellglow open. After that they needn't be on together, unless the sync program
  itself needs it: Syncthing keeps no copy elsewhere, unless a third device that is always on has the folder too.
- A change reaches another computer once the sync program has brought the file there and the vault there is open.
- Every change uploads the device's whole file again.
- Until every computer has the new Shellglow, sync stops on those that don't. An older Shellglow refuses a profile
  that one with sync has opened, as after any change to the profile's format.
- An older Shellglow that writes the vault's slots again drops the sync keys. That computer is then paired again.
- Sync isn't a backup. If every computer is lost, the folder can't be opened by anyone. Each vault still needs its own
  recovery code.
- Hosts made separately on two computers before pairing stay two hosts.
- Two changes to one host made apart are a conflict, also when they touch different fields.
- There are two documents to keep in step, and a model to run again whenever a rule it covers changes.
- On acceptance, these change with the code: AGENTS.md "Secrets" (a secret may also persist in a sealed sync file),
  ADR 0022 §1, the threat model, PRIVACY.md, the data flows, the manual and the roadmap.

## Alternatives

| Option | Why not |
|---|---|
| A setting for the vault's folder | Needs a way in without B, puts a file that can be guessed at in the cloud, and two writers lose changes |
| One shared vault with a slot for each device | Still one file with several writers, and each vault's password slot would be in the folder |
| The recovery code to authorise devices | It opens the whole vault until it is replaced. Typing it on each new computer spreads the most valuable secret there is |
| The pairing code alone, without key pairs | No new dependency, but the code and an old copy of the folder would open everything |
| ML-KEM-1024 with X25519, as the roadmap said | No published definition or test vectors for that pair, and a second curve beside the one the signatures use |
| Ed25519 signatures | Not post-quantum |
| A shared key for each two devices, instead of signatures | No new algorithm, but a key for every two devices, more steps to make them, and more ways for two devices to disagree |
| One key for hosts and passwords | A computer with passwords switched off could still read the others' |
| Pairing every device again after each removal | Fewer steps to get wrong, but people would put off removing a device to avoid the work, which is worse. Kept as **Start again** |
| A list of changes to approve before they apply | A list nobody empties. Asking at the first connection is when it matters |
| The newest change wins | Loses changes silently, and trusts clocks |
| Files with only the changes | One that is lost or late breaks the chain, they pile up, and each change can be seen from outside |
| Shellglow reaches the storage itself | Network code and cloud sign-ins inside sync, for what people's sync programs already do. Not planned |
| A Shellglow server | Accounts, running costs, and someone else holding the data |
| Every rule in this record, with no protocol document | Each change to a rule would need a new ADR, and rules about the order of arrival are better checked by a model than by reading |

## How it would be checked

Before acceptance, by the protocol and the model (above). After it, with the code:

- **Tests come first**, through core, with a fake folder, clock and binding. Each promise has tests that name it, and
  the cases are listed in the protocol, section 13.
- **A second, independent implementation**, made from the protocol's text alone, makes the fixed vectors for pairing
  and the file format. The published vectors for MLKEM1024-P384 and MLDSA87-ECDSA-P384-SHA512 are used as they are.
- **Merging (P9, P10, P11):** random edits on up to five devices, moves among them, with files arriving late, twice,
  out of order, cut short or rolled back, and every order tried for small cases. All devices end the same, and no
  change disappears without a conflict.
- **Each attacker (P3, P5, P6, P8)** is played in tests: a folder that lies, a removed device with its keys, a member
  that lies.
- **Every way in (P12, P14):** before the person's answer, and under each rule of D12, no way in uses a host that
  waits or turns sync on.
- **Locking (P13):** with a folder that never answers, the vault locks at once and no key stays in memory.
- **Folders:** OneDrive, Nextcloud, Syncthing and an SMB share are tried before a release.
- **Fuzzing:** the readers of sync and pairing files join the targets of ADR 0066.
- The budgets of ADR 0004 #1 hold with sync on and 10,000 hosts.
