# Android device read-only status — 2026-12-14

Captured at `2026-12-13T16:10:50Z` on local dirty worktree HEAD `abc37f2` (174 changed/untracked paths). Structured fields are in [the JSON record](android-device-readonly-status-2026-12-14.json).

The attached HUAWEI BKL-AL20 runs Android 10/API 29. Its installed Agent is `0.1.0-agent`, version code 100, SHA-256 `3aa7cd1cefdada561f03b8aeccec2aa4d856cfc2e14b124c1d3e065ca02662d4`; `dumpsys media_projection` reports `null`. The current locally built Debug Agent APK has SHA-256 `baa87a60c85504f53fe38fc832479af414082a0a2ee2ece46d252080a29ae719`, so today's local build is not installed. The installed hash is the same artifact identity used by the separately retained 180.802-second historical LAN observation; this check did not rerun that test.

This was a read-only identity and projection-status check. No app launch, install/update, permission prompt, screen capture, endpoint connection, or performance measurement occurred. It does not establish the current build's device behavior, release signing or upgrade lineage, physical display, end-to-end latency, sustained frame rate, or power use; mobile assessment task 2.2 remains open.
