# Security policy

## Reporting a problem

Please **don't open a public issue** for a security problem. Report it privately through GitHub instead:
**Security** tab → **Report a vulnerability** (GitHub's private vulnerability reporting).

Include what you found, how to reproduce it, and which Burrow version and OS you used. You should get a reply within
a week. Once a fix is released, the problem is described in the [changelog](CHANGELOG.md) under "Security".

## Supported versions

Only the newest release gets security fixes. Burrow is below 1.0, so please update before reporting.

## What counts

Anything that lets a backup, a shared folder, a cloud account, a downloaded file or a web page make Burrow:
- write files outside the places it should restore to,
- run commands or install something you didn't choose,
- leak your files, passwords or cloud logins,
- skip a checksum check on a download or update.

Burrow is **fully AI-coded** (see the README); reviews of the code are very welcome.

## How Burrow is checked

Every push and release runs `cargo audit`, `cargo deny`, `cargo clippy` (warnings as errors, on Linux and Windows),
the tests and a `gitleaks` secret scan. Reviewed advisory exceptions are listed in
[KNOWN-ISSUES.md](KNOWN-ISSUES.md#security-notes).
