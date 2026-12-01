# DECISIONS.md

### 2026-11-15 — Single-Instance IPC Delegation Before WebView2 Startup
- **Date:** 2026-11-15
- **Decision:** Check `127.0.0.1:47990` with a short TCP connect timeout (`400ms`) inside `src-tauri/src/main.rs` before calling `mdm_lib::run()`, send `{"type":"open_mdm_app"}`, and exit cleanly if an instance is already active.
- **Reasoning:** Launching a second WebView2 instance against the same user data directory causes `HRESULT(0x800700AA) "İstenen kaynak kullanımda"` crashes (recorded in `crash.log`). Checking the existing local IPC port delegates focus cleanly without adding extra Tauri single-instance plugin dependencies.
- **Alternatives considered:** Adding `tauri-plugin-single-instance` crate. Rejected to keep dependencies minimal and leverage the already-present IPC listener.
- **Consequences and trade-offs:** Requires the running instance's IPC TCP listener (`127.0.0.1:47990`) to be healthy; CLI flags (`--register-host`, `--unregister-host`) must continue executing before this check.

### 2026-11-15 — Native Win32 FFI Folder Picker Instead of Shell/PowerShell
- **Date:** 2026-11-15
- **Decision:** Implement `pick_folder` in `src-tauri/src/commands.rs` using Windows `shell32`/`ole32` FFI (`SHBrowseForFolderW` + `SHGetPathFromIDListW`) inside `tokio::task::spawn_blocking` instead of `window.prompt` or spawning PowerShell.
- **Reasoning:** Complies with both `GEMINI.md` (never use PowerShell) and `AGENTS.md` (no arbitrary shell command execution; explicit sanitized Windows APIs), while giving users a real native folder browser dialog.
- **Alternatives considered:** Adding `tauri-plugin-dialog` Cargo/NPM dependencies. FFI avoids extra plugin capability/JS dependency churn for a single directory picker.
- **Consequences and trade-offs:** Windows-specific `#[cfg(windows)]` implementation with explicit COM initialization/cleanup on the blocking worker thread.

### 2026-11-15 — Decouple Extension Confirmation UI From Blocking IPC Analysis
- **Date:** 2026-11-15
- **Decision:** Have `ProbeVideo` and offline Native Messaging launches open the compact dialog immediately (`dialog_opened` / `open-download-confirm`) and run `yt-dlp` metadata analysis asynchronously inside `AddDownloadModal.tsx`, while tracking DASH video+audio stream bytes cumulatively.
- **Reasoning:** Blocking IPC on `yt-dlp --dump-json` caused slow/double invocations and missing download dialogs; cumulative DASH byte accounting prevents progress/size resets when `yt-dlp` switches from video stream to audio stream.
- **Alternatives considered:** Pre-analyzing inside `ipc.rs` before emitting the UI event. Rejected because it stalls the native messaging host response and duplicates work triggered by React modal mount.
- **Consequences and trade-offs:** Compact dialog shows an explicit Turkish analysis spinner immediately while quality options load.

### 2026-11-15 — Live Atomic Speed Limiter & Cumulative DASH Progress Accounting
- **Date:** 2026-11-15
- **Decision:** Replace static `RateLimiter` configuration with `Arc<AtomicU64>` updated via `set_speed_limit` IPC, compute video + audio DASH stream bytes cumulatively across `yt-dlp` download phases, and derive speed/ETA from a rolling 3.0s byte window with EMA smoothing.
- **Reasoning:** Static rate limits ignored live user adjustments in Settings/Progress Speed Limiter tabs, while per-stream `yt-dlp` progress resets and cumulative elapsed division distorted file size, progress %, speed, and ETA.
- **Alternatives considered:** Re-spawning active HTTP transfers on limit changes or reading disk file sizes via polling. Rejected due to TCP teardown overhead and noisy multi-stream temp file naming in `yt-dlp`.
- **Consequences and trade-offs:** Requires monotonic guards in DB progress writes and cumulative offset tracking across `yt-dlp` format ID transitions.

### 2026-11-15 — Interruptible Worker I/O & Synchronized Pause/Cancel Lifecycle
- **Date:** 2026-11-15
- **Decision:** Wrap worker HTTP request sends and `bytes_stream()` reads in `tokio::select!` with a channel-close-safe `wait_for_cancel` helper, flush `BufWriter` / truncate partial files on exit, and await worker completion (`done_rx`) inside `pause_task` and `cancel_task` (while guarding against duplicate `start_download` entries in `active_tasks`).
- **Reasoning:** Unawaited background workers kept Windows file handles open during immediate `resume_task` or `cleanup_task_temp_files` calls and overwrote completed/paused SQLite statuses; blocking `stream.next().await` delayed pauses on stalled servers.
- **Alternatives considered:** Fire-and-forget cancellation flags without waiting. Rejected due to Windows file-sharing violations and test/UI status races.
- **Consequences and trade-offs:** `pause_task` / `cancel_task` take up to a bounded 2s timeout waiting for clean shutdown, returning `<1ms` when the server or stream is active/stalled.

### 2026-11-23 — XDM-Inspired Browser Header Capture, HTML Error Guard & Segment Connection Fallback
- **Date:** 2026-11-23
- **Decision:** Move Chrome/Brave download interception strictly to `downloads.onDeterminingFilename` backed by bounded `webRequest.onSendHeaders` / `onHeadersReceived` wire metadata maps (`Cookie`, `Referer`, `User-Agent`, `Content-Type`, `Content-Disposition`, `Content-Length`) + `tabs` URL fallback, probe via `GET Range: bytes=0-0` before `HEAD`, reject unexpected non-attachment `text/html` error pages in both `probe.rs` and `worker.rs`, and fall back to single-stream download when multi-segment connections hit `403/416/429/503`.
- **Reasoning:** Sites such as Gofile (`gofile.io` -> `store*.gofile.io`) enforce per-session tokens/cookies (`accountToken`), `Referer`, and strict per-IP connection limits while blocking or ignoring `onCreated`-time metadata and `HEAD` probes. Intercepting at `onCreated` without wire headers caused MDM to probe without session credentials and save 3 KB HTML challenge/error pages instead of the file, or fail whole tasks when secondary parallel chunks received `403`/`429`.
- **Alternatives considered:** Leaving `onCreated` active with delayed timeouts or routing all Chrome downloads back to Chrome without single-stream fallback. Rejected because premature cancellation in `onCreated` destroys Chrome's resolved redirects/MIME/`totalBytes`, and strict segment failure breaks valid token-limited file hosts.
- **Consequences and trade-offs:** Requires `"tabs"` permission alongside `"webRequest"` and a manual unpacked extension reload (`chrome://extensions`) by existing users; explicit `.html`/`.htm` downloads still work when URLs end in HTML extensions or `Content-Disposition: attachment` is present.

### 2026-11-24 — Adaptive Rate-Limit Throttling, Progress-Reset Retries & Non-Destructive Multi-GB Fallback
- **Date:** 2026-11-24
- **Decision:** Add `WorkerError::RateLimited` (`Retry-After` parsing clamped `1..=120s`) and single-stream EOF length verification in `worker.rs`; coordinate per-task concurrency via `AdaptiveThrottle` in `manager.rs` (halving active parallel segment slots on `429`/`503`, applying shared cooldown windows with stagger/jitter, and resetting consecutive retry counters whenever disk bytes advance); restrict multi-segment destructive single-stream cleanup (`cleanup_task_temp_files`) to `RangeIgnoredByServer` or `downloaded_bytes == 0`; and route single-stream execution through `download_single_with_retries`.
- **Reasoning:** Large downloads (e.g., 5.90 GB Gofile transfers) routinely receive periodic `HTTP 429` or `503` responses every 10–15% of progress. Previously, 2 short `429` retries caused destructive single-stream fallback that wiped gigabytes of `.part*` files, and `download_single` lacked retry/resume handling.
- **Alternatives considered:** Fixed global retry count without concurrency reduction or keeping `fallback_to_single` active after partial bytes were written. Rejected because fixed 8-connection concurrency re-triggers `429`, while deleting `.part*` files mid-transfer wastes bandwidth and progress.
- **Consequences and trade-offs:** Downloads encountering transient `429` wait out `Retry-After` (or `5s..60s` backoff) automatically and throttle concurrency down to 1–2 connections instead of failing; genuine prolonged rate limits (>12 consecutive retries without progress) still preserve `.part*` files on disk for manual resumption.
