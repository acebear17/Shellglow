# Local servers {#servers}

Shellglow can turn this computer into a small server for a while: to hand a file to a network switch, share a folder with a colleague, answer a device's clock or name questions, or measure the network. Open the **Local servers** page from the bar on the left.

The servers are listed on the left. Click one to see what it does and to set it up on the right. A dot beside a server's name shows its state: green while it runs, grey when it's turned on but stopped.

Every server is off until you turn it on, and even then it only runs once you press **Start**. At first, only programs on this computer can reach your servers; other computers need [Letting other computers connect](#servers-share). All servers stop when Shellglow quits.

What's available:

- [HTTP](#servers-http), [FTP](#servers-ftp), [TFTP](#servers-tftp) and [SSH](#servers-ssh) share a folder;
- [Telnet](#servers-telnet) opens a terminal on this computer;
- [Scheduler](#servers-scheduler) runs commands at set times;
- [DNS](#servers-dns), [DHCP](#servers-dhcp) and [NTP](#servers-ntp) answer devices on your network;
- [Speed test](#servers-speed) measures the network to another Shellglow;
- [Syslog](#servers-syslog) collects devices' log messages.

@index: local servers; built-in servers; share files; server page; host a server

## Starting and stopping a server {#servers-start}

1. Click the server in the list on the left.
2. Switch on **Turn this server on**. If your organisation decides this, the switch is greyed and says **Managed by your organisation**.
3. Fill in what it needs: most servers ask for a **Folder** (press **Choose** to pick one), and some for a password or a list.
4. If you want, type a **Port**; the grey number in the field is the one used when it's left empty.
5. Press **Start**.

While it runs you see **Running at** with its address and port, and a **Clients** list (**Devices** for DHCP) of who has used it: **connected**, **left**, **answered**, **not answered** or **received**, with the time. The box at the bottom shows what happens, newest first.

Press **Stop** to stop it. Switching off **Turn this server on** stops it as well.

For servers with a password, the user name is always shellglow. The password field empties once the server starts, so type it again next time. After ten wrong passwords, an address has to wait five minutes before trying again.

On Linux and macOS, ports below 1024 are kept for the administrator, so servers that usually use one start on that number plus 8000 (FTP on 8021, for example), except DHCP.

@index: start server; stop server; Turn this server on; port; clients; Running at

## Letting other computers connect {#servers-share}

At the top of the **Local servers** page is the switch **Let other computers connect**. When it's off, only programs on this computer can reach your servers, which is the safe choice for trying things out.

Switch it on when another computer or a device on your network needs to reach a server. Then:

- start (or stop and start again) the servers others need. A server started before you switched this on keeps listening on this computer only, and says **Only this computer can reach it: it started before other computers could connect. Stop it and start it again.**;
- each running server says whether other computers can reach it, for example **Other computers can reach it (TCP 8080). Its port is open in the firewall only while it runs.**;
- on most computers, the firewall has to let each server in. See [The firewall](#servers-firewall).

Switching it off again stops every server that was listening for other computers, and closes their ports in the firewall.

Some servers send everything unencrypted, passwords included (HTTP, FTP and Telnet), and HTTP, FTP and TFTP can be used without a password. Share them only on networks you trust, and only while you need them.

@index: let other computers connect; share on network; LAN access; reachable; unencrypted

## The firewall {#servers-firewall}

A firewall keeps other computers out unless a rule lets them in. Shellglow lets in only what a running server needs, and only while it runs.

#### On Windows

When you press **Start** on a server that other computers may reach, Shellglow says **Opening … in the firewall: your computer asks for an administrator's yes.** and Windows shows its usual question asking for permission. Say yes, and a rule is made for that server's port only, for Shellglow only, on Private and work (Domain) networks. Public networks stay closed. The rules are in Windows Defender Firewall under the group Shellglow servers.

The rule is removed, with another question, when the server stops, when you switch off **Let other computers connect** (one question for all), and when Shellglow quits.

- If you answer No when starting, the server doesn't start.
- If you answer No when stopping, the port stays open, a message says so, and Shellglow tries again the next time it starts.
- If Shellglow ended unexpectedly, it closes what it left open the next time it starts. With ufw, a rule Shellglow was still waiting on is only removed if ufw lists it with Shellglow's note (shellglow-server), so a rule you had already is never taken away; while ufw is turned off it can't list it, so Shellglow keeps it in mind for a later start. With nftables after a restart of the computer, Shellglow only asks for the administrator's yes when the saved rules (/etc/nftables.conf, or /etc/sysconfig/nftables.conf on Fedora and RHEL) still name its chain, or can't be read.

FTP also needs ports 50100 to 50199 for sending files, which are opened with it.

#### Messages you may see

- **This network is set as Public, where Windows keeps other computers out.** If you trust the network, make it Private in Windows Settings, Network.
- **An older rule lets other computers reach every port Shellglow listens on, even when no server runs.** Press **Remove it** to delete that rule (Windows asks first).

#### On Linux

Shellglow works with firewalld, ufw or nftables, asking for the administrator's password each time. With ufw it reads ufw's list of rules and makes its changes in that same single request: if you already have a rule of your own for that port, Shellglow leaves it exactly as it is and adds nothing (if your rule denies or rejects, the server says **Blocked by a firewall rule you already have**), and if ufw is turned off, nothing is added. If no firewall is on, nothing is asked. If the firewall is one Shellglow can't change safely, the page names the ports you need to let in yourself.

@index: firewall; Windows Defender Firewall; administrator; firewall rule; Public network; ufw; firewalld

## HTTP {#servers-http}

**HTTP** shares a folder as a web page. Anyone who reaches it can open the address in a browser, see the list of files and download them.

- **Folder**: the folder to share.
- **Password (username: shellglow)**: optional. Without one, anyone who can reach the server can read the files.
- **Port**: 8080 if left empty.
- **Let others change files**: lets others upload files into the folder (with a program that can send them, such as curl). Off at first.

On this computer, open http://127.0.0.1:8080 in your browser to see it. From another computer, use the address shown after **Running at** (with this computer's network address in place of 0.0.0.0).

@index: HTTP server; web server; share folder; browser; download files

## FTP {#servers-ftp}

**FTP** shares a folder with FTP programs, such as FileZilla or the file managers built into many systems. FTP is unencrypted: anyone on the network could read what passes, passwords included.

- **Folder**: the folder to share.
- **Password (username: shellglow)**: optional. Without one, anyone who can reach it can sign in.
- **Port**: 21 if left empty.
- **Let others change files**: lets others upload, rename and delete in the folder. Off at first.

When other computers may connect, files travel on ports 50100 to 50199, which the firewall lets in with the server. See [The firewall](#servers-firewall).

@index: FTP server; share folder; FileZilla; passive ports; unencrypted

## TFTP {#servers-tftp}

**TFTP** sends files to network devices, such as switches, routers and phones that load their software or settings this way. It has no passwords: anyone who reaches it can read the files in the folder.

- **Folder**: the folder holding the files.
- **Port**: 69 if left empty.
- **Let others change files**: lets devices send files to the folder too (for example, a backup of a switch's settings). Off at first.

To serve a device on your network, switch on [Letting other computers connect](#servers-share) first, and stop the server once the device has what it needs.

@index: TFTP server; firmware; switch configuration; network devices; PXE

## SSH {#servers-ssh}

**SSH** shares a folder over SFTP, the secure way of moving files. Any SFTP program can use it, including another Shellglow.

- **Folder**: the folder to share. Others see only this folder.
- **Password (username: shellglow)**: required; the server doesn't start without one.
- **Port**: 22 if left empty.
- **Let others change files**: lets others upload, rename and delete. Off at first.

While the server runs, its card shows the **Host key fingerprint**, with a button to copy it. Give it to whoever connects: their program shows the same fingerprint the first time, and that tells them they reached this computer.

Everything is encrypted, so this is the best choice for sharing files with someone over a network you don't fully trust.

@index: SSH server; SFTP server; secure file sharing; encrypted

## Telnet {#servers-telnet}

**Telnet** opens a terminal on this computer for whoever signs in, starting in the chosen folder. It is unencrypted: anyone on the network could read what's typed and shown, passwords included.

- **Folder**: where the terminal starts.
- **Password (username: shellglow)**: required; the server doesn't start without one.
- **Port**: 23 if left empty.

Whoever signs in can run commands as you. Use it only for a short time, on a network you trust, for old equipment that knows nothing better.

@index: Telnet server; remote terminal; command line; unencrypted

## Scheduler {#servers-scheduler}

**Scheduler** runs commands at set times, such as backups, while it is started.

- **Folder**: the folder the commands run in.
- The list below it: **One job on each line: minute, hour, day, month, weekday, then the command**.

For example, 30 2 1-31 1-12 0-6 followed by a command runs it every day at 02:30. You can also start a line with a word instead of the five numbers: @hourly, @daily, @weekly, @monthly or @yearly, or @reboot to run it once when the scheduler starts. Weekdays count from 0 (Sunday).

What each command does is shown in the box at the bottom. Jobs are only typed here, never read from a file. The scheduler doesn't listen on the network, so the firewall isn't involved.

@index: scheduler; cron; scheduled jobs; backups; run at set times

## DNS {#servers-dns}

**DNS** answers questions about the names you list, and no others. It's useful for giving devices on a small network easy names.

- In the list, write **One name on each line: an address, then its names**, for example: 192.168.1.10 nas files.
- **Port**: 53 if left empty.

Text after # on a line is ignored, so you can add notes. For a device to use it, set this computer's address as its DNS server.

@index: DNS server; name server; local names; hosts file

## DHCP {#servers-dhcp}

**DHCP** hands addresses to devices on your network as they join. Use it only where no router or other server does that already: two of them give devices conflicting addresses.

It works only with [Letting other computers connect](#servers-share) switched on. Shellglow fills in sensible values from this computer's address:

- **First address** and **Last address**: the range handed out.
- **Network mask**: usually 255.255.255.0.
- **Lease (minutes)**: how long a device keeps its address; 720 at first.
- **This computer's address**: the address the server answers from.
- **Router** and **DNS servers**: optional; given to devices so they can reach other networks and look up names. Separate several DNS servers with commas.

While it runs, **Devices** lists each device by hardware (MAC) address, with its address and how long it keeps it, or **offered** while it is still deciding. To give one the same address every time, see [DHCP reservations](#servers-dhcp-reservations).

@index: DHCP server; IP addresses; lease; router; address range

### DHCP reservations {#servers-dhcp-reservations}

A reservation makes a device always get the same address, which helps for printers, cameras and the like.

- In the **Devices** list, press **Reserve** beside a device to keep the address it has now.
- Or press **DHCP reservations** to open the list: type a **Hardware (MAC) address** and an **Address**, then press **Add**.

A message confirms, for example aa:bb:cc:dd:ee:ff **always gets** 192.168.1.50. A running server knows at once. Press **Remove** beside a reservation to delete it, and **Done** to close the list.

@index: DHCP reservations; reserve address; static IP; fixed address; MAC address

## Speed test {#servers-speed}

**Speed test** measures how fast the network is between two computers that both have Shellglow.

1. On the first computer, start **Speed test** (with [Letting other computers connect](#servers-share) on). Its port is 5201 if left empty.
2. On the second computer, open **Speed test** on the **Local servers** page, type the first one's address in **Measure to another Shellglow**, and press **Measure**.

After a few seconds the result appears, for example 940.0 Mbit/s to 192.168.1.20, in a message and in the box at the bottom. Stop the server on the first computer when you're done.

@index: speed test; network speed; bandwidth; iperf; Mbit/s

## NTP {#servers-ntp}

**NTP** tells devices on the network this computer's time, so their clocks agree. It's handy for devices on a network with no internet access.

There is little to set: the **Port** is 123 if left empty. Point the devices' time server setting at this computer's address.

The **Stratum** says how far this clock is from a reference clock: 1 is right beside one (a GPS or atomic clock), and each step further from it adds one, up to 15. A device that can reach several time servers prefers the one with the lowest stratum. Left empty, it is 10: this computer announces itself as a modest time source, so devices that can also reach a proper time server prefer that one. Choose a lower number only when this computer's own clock is kept right by a good time server and you want devices to prefer it; a number outside 1 to 15 isn't accepted.

@index: NTP server; time server; clock; time sync; stratum

## Syslog {#servers-syslog}

**Syslog** collects log messages that devices send, such as routers, switches and storage boxes.

- **Folder**: where the messages are kept, in the file syslog.log.
- **Port**: 514 if left empty.

Messages are shown in the box at the bottom as they come in, and added to syslog.log, which is kept to at most 64 MB. Set each device to send its logs to this computer's address.

@index: syslog server; device logs; log collector; syslog.log
