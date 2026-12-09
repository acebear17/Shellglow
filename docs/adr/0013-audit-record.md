# ADR 0013 — The AI access record

- **Status:** Accepted
- **Date:** 2026-12-04

## Decision
One file of lines, each with the fingerprint of the one before. The app checks it when the AI page opens and refuses calls when the file was moved. Removing lines from the end while the app is closed isn't noticed: whoever can change the file can change any note about it too. The file isn't split up yet.

**The page.** The AI page shows the newest 150 lines under **AI Audit Log**, each saying what kind of entry it is, with a multi-select of the kinds to show, all ticked at first. The kinds follow what happened rather than each step of a call: Came in (`Received`), Allowed (`Allowed`, `Approved`), Asked you (`Asked`), Refused (`Refused`, `Denied`), Done (`Finished`), Failed or cancelled (`Failed`, `Cancelled`) and AI access turned on, off or stopped (`Control`); every event is in exactly one (`pages::AUDIT_KINDS`, kept so by a test). Outcome was chosen over the kind of tool or the program: it is what a person reads the log for (what was let through, what was refused, what went wrong), the program is already on each line, and one list keeps the panel small. The choice goes to `AuditFilter::events`, applied while the record is read off the window's thread, so the 150 lines are the newest of the kinds chosen and a long record never slows the page; only the newest reading is shown. The choice is the page's alone: nothing is left out of the record, and it isn't kept between runs.

## Why
ADR 0003 #4 asks for every AI call to be written to an audit record.

## Other option
Keep the last fingerprint in the keychain.
