# PROJECT_CONTEXT.md — Mak Download Manager (MDM)

## Project Overview
Mak Download Manager (MDM) is a Windows desktop download manager inspired by Internet Download Manager (IDM). It provides segmented parallel HTTP downloads, YouTube/video extraction via `yt-dlp` and `ffmpeg`, persistent SQLite task storage, and Chrome/Brave browser download interception via Native Messaging.

## Technology Stack
- **Desktop Shell**: Tauri 2 (`tauri ^2.2.0`)
- **Frontend**: React 18 (`^18.3.1`), TypeScript 5, Vite 6, Tailwind CSS 3, Lucide React (`^0.475.0`)
- **Backend Core**: Rust (2021 edition), Tokio (`1.43`), Reqwest (`0.12`, streaming), Rusqlite (`0.33`, bundled SQLite with WAL mode), `thiserror`, `chrono`, `uuid`, `sha2`, `futures-util`, `url`
- **Binaries**: `mdm` (Tauri desktop app, `src-tauri/src/main.rs`) and `mdm_host` (Native Messaging stdio bridge, `src-tauri/src/bin/mdm_host.rs`)
- **Video Extraction**: External `yt-dlp.exe` and `ffmpeg.exe` / `ffprobe.exe` in `%LOCALAPPDATA%\mdm\bin`
- **Browser Extension**: Chrome Manifest V3 (`browser-extension/`)

## Architecture Overview
- **Decoupled Engine**: UI handles presentation only and communicates via typed Tauri IPC commands (`src-tauri/src/commands.rs`) and real-time Tauri events (`download-progress`, `open-download-confirm`, etc.).
- **HTTP Download Engine**: `src-tauri/src/engine/` handles URL probing (`probe.rs`), segment planning (`planner.rs`), streaming workers to `.part<index>` / `.mdmpart` with atomic `.mdmmerge` finalization (`worker.rs`), and queue/progress orchestration (`manager.rs`).
- **Video Engine**: `src-tauri/src/video/` integrates `yt-dlp` metadata analysis (`analyzer.rs`), binary discovery/installation (`binaries.rs`), streaming stdout progress parsing (`downloader.rs`), and queue/progress state (`manager.rs`).
- **Native Messaging & IPC**: `mdm_host.exe` communicates over stdio with Chrome/Brave and forwards requests to the running desktop app via TCP (`127.0.0.1:47990`) or Named Pipe (`\\.\pipe\mdm_ipc`), with offline `pending_confirm.json` launch fallback (`native_messaging/mod.rs`, `native_messaging/ipc.rs`, `native_messaging/registry.rs`).

## Directory Structure and Important Files
- `src-tauri/Cargo.toml` — Rust crate and binaries configuration (`mdm`, `mdm_host`, `mdm_lib`)
- `src-tauri/.cargo/config.toml` — Redirects build target directory to `%LOCALAPPDATA%\CargoTarget\mdm` (OneDrive lock avoidance)
- `src-tauri/capabilities/default.json` — Tauri v2 window/event/webview permissions
- `src-tauri/src/main.rs` — Desktop entrypoint, panic hook (`crash.log`), `--register-host` / `--unregister-host` CLI flags
- `src-tauri/src/lib.rs` — App initialization, tray menu, event wiring, IPC startup, window event handling
- `src-tauri/src/commands.rs` — Tauri IPC command handlers
- `src-tauri/src/db/schema.rs` & `repository.rs` — SQLite schema (`downloads`, `settings`) and persistence repository
- `src-tauri/src/engine/{task,probe,planner,worker,manager}.rs` — HTTP segmented engine
- `src-tauri/src/video/{analyzer,binaries,downloader,manager}.rs` — Video download engine
- `src-tauri/src/native_messaging/{mod,ipc,registry}.rs` & `src-tauri/src/bin/mdm_host.rs` — Browser native messaging integration
- `browser-extension/{manifest.json,background.js,content.js,popup.html,popup.js}` — Browser extension
- `src/{App.tsx,index.css}` & `src/components/*` — React desktop UI and compact dialogs (plus `?shot=` browser preview hook)
- `prepare-resources.cjs` — Packages binaries/extension assets during build
- `scripts/capture_screenshots.cjs` & `scripts/build_landing_page.cjs` — Captures real UI screenshots (`docs/screenshots/*.png`) via headless Chrome and builds self-contained `mdm_tanitim.html` & `dist-installer/index.html`

## Database Schema and Important Relationships
SQLite database initialized in `%LOCALAPPDATA%\mdm` (WAL mode):
- `downloads` table: stores task metadata, URLs, destination paths, `total_bytes`, `downloaded_bytes`, `status`, `error_message`, `segments_json`, headers/cookies/referrer/user-agent, `completed_at`, etc.
- `settings` table: key-value store (`app_settings` JSON storing concurrency, default paths, speed limits, appearance).

## API Endpoints and Integrations
- **Local IPC Server**: TCP `127.0.0.1:47990` & Windows Named Pipe `\\.\pipe\mdm_ipc` for `mdm_host.exe` -> `mdm.exe` requests (`ProbeVideo`, `AddDownload`, `OpenMdmApp`, etc.).
- **Native Messaging Host**: Registry manifest `com.mak.mdm.json` pointing to `mdm_host.exe`.

## Authentication and Authorization
- Browser cookies, referrer, and user-agent headers forwarded per download task when captured from the extension or specified in options.

## Environment and Configuration Requirements
- Windows OS with CMD workflow; `.cargo/config.toml` targets `%LOCALAPPDATA%\CargoTarget\mdm`.
- `%LOCALAPPDATA%\mdm\bin` houses `yt-dlp.exe`, `ffmpeg.exe`, `ffprobe.exe`.
- `%LOCALAPPDATA%\mdm\com.mak.mdm.json` registers the native messaging host.

## Important Implementation Details
- Streams directly to disk without memory buffering; verifies HTTP 206 Partial Content (with `HEAD` -> `GET Range: bytes=0-0` fallback) before segmenting. Uses `connect_timeout(20s)` + `tcp_keepalive(30s)` on `reqwest::Client` and a 30s per-chunk idle timeout + automatic up-to-5 retry resumption in `DownloadManager`/`DownloadWorker`, flushing buffered bytes before returning errors.
- Uses `.part<index>` / `.mdmpart` and `.mdmmerge` atomic renames, explicit temp cleanup on cancel/remove, `tokio::select!` interruptible worker I/O, and collision-free filename resolution; default segmentation is 8 connections (including one-time migration `migrated_default_segments_8` for legacy `app_settings`).
- Live speed limiting via shared `Arc<AtomicU64>` `RateLimiter` synced with SQLite settings and compact modal Speed Limiter UI.
- Video downloads track DASH/HLS multi-stream and fragment progress cumulatively (`video/downloader.rs` + `video/manager.rs`) with rolling 3.0s EMA speed/ETA smoothing, separate `--progress-template` byte/fragment tokens (`total_bytes`, `total_bytes_estimate`, `fragment_index`, `fragment_count`), fragment-ratio total size estimation for HLS `.m3u8` streams, preference-ordered format size estimation (`analyzer.rs`), and non-premature ETA/percentage caps (`DownloadProgressModal.tsx`).
- Browser extension sniffs HLS (`.m3u8` / `master.txt` / `playlist.txt`), DASH (`.mpd`), and `.mp4`/`.webm`/`.mkv` stream requests across embedded movie/video players (`background.js`), ignores `.ts`/`.m4s` segment chatter, records the request `documentUrl`/`initiator` as `Referer`, and forwards `referrer`, `cookies`, `user_agent`, and page `title` through Native Messaging (`ProbeVideo`) and the React video modals (`App.tsx`, `AddDownloadModal.tsx`, `DownloadDialogApp.tsx`) to `yt-dlp` (`--referer`, `--user-agent`, `--add-header Cookie:...`, `--concurrent-fragments 4`).
- Uses `.part<index>` / `.mdmpart` and `.mdmmerge` atomic renames (`finalize_segments_with_progress` emitting live `merging` / `merge_progress` 0%–100% IPC progress events).
- Chromium extension caches `interceptDownloads` synchronously in `background.js` and cancels/erases intercepted browser downloads in both `onCreated` and `onDeterminingFilename` before async Native Messaging calls, preventing Chromium's OS "Save As" dialog from popping up alongside MDM.
- Single-instance desktop startup checks `127.0.0.1:47990` before WebView2 initialization to avoid `HRESULT(0x800700AA)` collisions; native folder browsing uses Win32 `SHBrowseForFolderW` FFI.

## Current Development Status
- Backend engine stability (per-chunk idle timeout, auto-retry resumption, 0%–100% merge progress reporting, default 8 segments + DB migration), Tauri v2 capabilities, SQLite progress/conflict handling, DASH/HTTP progress/ETA metrics, accurate video format size estimation, generic embed/HLS video stream sniffing with header forwarding (`Referer`/`Cookie`/`User-Agent`/title fallback), synchronous Chromium download interception, and classic IDM-inspired Turkish desktop UI overhaul are implemented and verified.
- Fresh release binaries (`mdm.exe`, `mdm_host.exe`) and updated extension assets (`14` files including `background.js`, `content.js`, `content.css`) are synchronized across `src-tauri/resources/`, `%LOCALAPPDATA%\mdm`, `%LOCALAPPDATA%\Mak Download Manager`, `dist-installer\portable\`, and Native Messaging Host is registered at `%LOCALAPPDATA%\mdm\com.mak.mdm.json` (note: NSIS setup EXE / `drive-yuklenecekler/` archives predate this final embed stream sniffing update unless rebuilt).
- Separate ready-to-upload Google Drive packages (`Mak Download Manager_0.1.0_x64-setup.exe`, `mdm-setup-v0.1.0-x64.zip`, `mdm-browser-extension-v1.0.0.zip`, `mdm-portable-v0.1.0-x64.zip`) and standalone single-file HTML (`mdm_tanitim.html`) with 6 embedded high-DPI UI screenshots (`docs/screenshots/*.png`) and `DRIVE_CONFIG` (`setupExe`, `extensionZip`, `portableZip`) remain in `drive-yuklenecekler/` and `dist-installer/`.

## Known Bugs and Limitations
- Previously installed unpacked Chrome/Brave extensions require clicking **Yenile (Reload)** in `chrome://extensions` (or re-loading `browser-extension/`) and refreshing open tabs so Chromium picks up updated `background.js` / `content.js` / `popup.js`.
- External runtime behavior with live DRM-free video extraction depends on `yt-dlp.exe` / `ffmpeg.exe` in `%LOCALAPPDATA%\mdm\bin` (no live movie-site GUI click test executed in headless terminal).

## Pending Tasks and Next Steps
- Reload the extension in `chrome://extensions`, refresh any open streaming/movie tabs (`F5`), play the video briefly, and verify MDM extracts and downloads embedded `.m3u8`/`.mp4` streams instead of failing with HTTP 404 on iframe URLs.
- Rebuild NSIS setup / `drive-yuklenecekler/` ZIPs before uploading to Google Drive if you want the distributable installers/extension ZIP to include the generic embed stream sniffing update.

## Build, Test and Deployment Commands
- Frontend dev: `npm run dev`
- Frontend typecheck & production build: `npx tsc --noEmit && npm run build`
- Backend check/test/build (inside `src-tauri`): `cargo check --bins`, `cargo test`, `cargo build --release --bins --features custom-protocol` (`custom-protocol` is enabled by default in `Cargo.toml` so standalone `cargo build --release` embeds `dist/` instead of targeting `devUrl` `http://localhost:1420`)
- Landing page & screenshots: `node scripts/capture_screenshots.cjs` and `node scripts/build_landing_page.cjs`
- Native host registration: `mdm.exe --register-host`

## Session Handoff
- **Completed this session**:
  - Reviewed `xdm-master` (`browser-extension/chrome-extension/{app.js,request-watcher.js}`, `CaptureHandler.kt`, `HttpDownloader.kt`, `HttpChunkRetriever.kt`, `FileNameHelper.kt`, `RetryPolicy.kt`) and integrated its download capture & HTTP resilience patterns into MDM:
    - Browser extension (`browser-extension/manifest.json`, `browser-extension/background.js`): added `"tabs"` permission, bounded `webRequest.onSendHeaders` / `onHeadersReceived` / `onErrorOccurred` wire metadata tracker (`Cookie`, `Referer`, `User-Agent`, `Content-Type`, `Content-Disposition`, `Content-Length`), moved interception exclusively to `downloads.onDeterminingFilename` (removed `downloads.onCreated`), skipped non-`GET` and non-attachment HTML pages, merged wire + browser cookies, resolved `tabId` fallback referrers, and forwarded `file_size`/`mime_type`.
    - HTTP probe & engine guards (`src-tauri/src/engine/{probe.rs,worker.rs,manager.rs}`): prioritized `GET Range: bytes=0-0` before `HEAD` fallback in `probe_url_with_headers`, rejected non-attachment `text/html` / `application/xhtml+xml` responses (`ProbeError::UnexpectedHtmlResponse` and `WorkerError::HtmlResponseInsteadOfFile`) so challenge/error pages are never saved as binary files, added case-insensitive RFC 5987 `filename*=`/`filename=` parsing, and added retry/single-stream fallback when multi-segment requests receive `403/416/429/503`.
    - Native Messaging & UI metadata wiring (`src-tauri/src/native_messaging/{mod.rs,ipc.rs}`, `src/App.tsx`, `src/components/AddDownloadModal.tsx`): added `file_size` and `mime_type` to `ExtensionRequest::AddDownload` and surfaced `initialFileSize` plus HTML probe errors in `AddDownloadModal`.
    - Added 3 integration tests in `src-tauri/tests/integration_tests.rs` and verified `node --check browser-extension\background.js`, `npx tsc --noEmit && npm run build`, `cargo test` (`34 passed, 0 failed` in `4.11s`), and `cargo build --release --bins --features custom-protocol` (`3m 51s`).
    - Synced portable & resource binaries, rebuilt NSIS installer (SHA-256 `255cf8f30868a19f3f59d153f96433acfdd92ab0c5ce3dea4decdfd197e206e4`) and ZIP archives, updated `latest.json` and `docs/DECISIONS.md` / `docs/CHANGELOG.md`.
- **Remaining/incomplete work**: Push commit to `origin main` and refresh `v0.1.0` GitHub Release assets; live test Gofile download capture after reloading unpacked Chrome/Brave extension.
- **Current implementation status**: Code, unit/integration tests, release binaries, NSIS installer, ZIPs, and docs updated and verified.
- **Known errors or blockers**: None.
- **Exact next recommended step**: Push to `main`, upload refreshed `v0.1.0` Release assets, reload unpacked browser extension (`chrome://extensions`), and test Gofile download interception live.
- **Important files to inspect when continuing**: `browser-extension/background.js`, `src-tauri/src/engine/probe.rs`, `src-tauri/src/engine/worker.rs`, `src-tauri/src/engine/manager.rs`, `src/components/AddDownloadModal.tsx`.
- **Tests still to be executed**: End-to-end manual test against live Gofile (`gofile.io` -> `store*.gofile.io`) link in Chrome/Brave after reloading unpacked extension or installing updated `.exe`.
