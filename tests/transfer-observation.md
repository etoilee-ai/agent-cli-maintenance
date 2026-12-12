# Payload progress experiment

The pinned macOS scripts call silent curl for both metadata and downloads. Codex uses a private temporary archive and can switch mirrors after a failed digest. Claude Code may download a compressed binary, decompress it and retry with the uncompressed file. A directory scan cannot distinguish another process, an extraction or a retry. A separate HEAD request can describe a different representation.

## Experiment

Run `python3 tests/transfer_probe.py` on macOS. A loopback server pauses between chunks, returns a failure for compressed data and serves a fallback without a length. The test exercises both pinned argument layouts. It checks that the real output file grows while the final response header is available, that failures keep the curl exit code, and that metadata stays outside the count. It uses no account or upstream installation.

On disposable Macs the upstream job also runs the reviewed old-version bootstrap with a private curl adapter. It checks that at least one payload completed, reports byte counts, then uses the existing version, update and authentication checks. The first install checks the native transfer event against the final installation and verifies that a reported length agrees with the body size. Windows uses PowerShell with progress disabled. Keep Windows phase-only until an equivalent signal is validated.

## Decision

Use an operation-private adapter only during verified macOS installation. Preserve official URLs, file destinations, timeouts, fallback and checksum verification. For matching payload calls, use system curl without user curlrc, record each attempt separately and keep headers private. Other calls pass through. Report file growth as bytes written, never as network throughput. Only accept a length from an unambiguous final successful response. Never reuse a compressed size for a fallback. Skip live sampling of pre-existing files. Keep the three current phases when observation is unavailable. Completion of curl is never evidence of installation success.

A stall timer can use observed growth while a transfer is active. A silent opaque step cannot establish a stalled download. Bound that step separately and always respect an explicit total deadline and the independent cleanup allowance. Codex's own primary asset timeout (300 seconds in the reviewed script) and mirror behavior still apply.
