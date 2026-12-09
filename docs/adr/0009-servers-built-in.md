# ADR 0009 — Servers built in

- **Status:** Accepted
- **Date:** 2026-12-04

## Decision
Shellglow has its own small servers (HTTP, FTP, TFTP, SSH, Telnet, DNS, DHCP, NTP, syslog over UDP, scheduled jobs, speed test). NTP tells this computer's own time at stratum 10 by default, so devices prefer any real time server; the person may pick another stratum from 1 to 15, checked in core (`ServerConfig::stratum`, `NTP_STRATA`) before the server starts, and never persisted. Syslog keeps at most 64 MB in one file. Each is off until the person enables it, listens on this computer only until they allow the network, and stops with the program. Wrong passwords are counted per address (per network for IPv6). A server that others may write to can fill the disk: that is what the person allowed, and it is off at first. Scheduled jobs and names are typed in the window, never read from a shared folder.

## Why
A command read from a folder that others may write to would be theirs to choose.

## Other option
Call the system's own servers.
