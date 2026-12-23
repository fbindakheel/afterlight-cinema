# Afterlight Cinema — Premium Private Watch Party Application

## 1. Project vision

Design, develop, test, optimize and package a production-quality Windows desktop application named **Afterlight Cinema**.

Afterlight Cinema is a private entertainment platform for a small group of friends to create rooms, upload media, download shared files, watch movies, television series and anime together, automatically obtain high-quality Arabic and English subtitles, and communicate through integrated voice and text chat.

Combine the best aspects of:

- Plex and Jellyfin — media playback and organization.
- Discord — private rooms, communication and file sharing.
- Teleparty — synchronized playback.
- VLC and mpv — broad media compatibility.
- Netflix — cinematic visual presentation.
- Modern premium desktop applications — responsiveness and polish.

Establish an original visual identity rather than directly copying existing applications.

This must be a genuinely functional application, not a prototype, mockup or collection of placeholder interfaces.

## 2. Non-negotiable requirements

- Windows 11 as the primary platform.
- Windows 10 compatibility where practical.
- Zero mandatory monthly costs.
- No mandatory paid APIs.
- No mandatory AI subscriptions.
- No advertisements.
- No subscription-locked features.
- No Electron.
- Rust-powered native backend.
- Exceptionally responsive user interface.
- Premium cinematic visual design.
- Original-quality media playback and downloads.
- Private, authenticated rooms.
- Automatic Arabic and English subtitles.
- Broad video and audio format compatibility.
- Secure file sharing for authorized media.
- Support for approximately 2–20 concurrent users per room.
- Minimal CPU, GPU and RAM consumption when idle.
- No unnecessary telemetry.
- No unnecessary video transcoding.
- No public media discovery or public file-sharing index.

Prioritize quality, performance, security, reliability and ease of use over unnecessary feature count.

## 3. Mandatory technology stack

### Windows desktop application

- Rust.
- Tauri 2.
- Windows WebView2.
- React.
- TypeScript with strict mode.
- Vite.
- Tailwind CSS.
- Radix UI or shadcn/ui primitives.
- Zustand.
- TanStack Query where appropriate.
- TanStack Virtual for large lists.
- Motion for lightweight animations.
- Lucide icons.

### Rust backend

Evaluate and use appropriate maintained libraries:

- Tokio for asynchronous operations.
- Axum for HTTP and WebSocket services.
- Serde for serialization.
- SQLite through rusqlite or SQLx.
- BLAKE3 for fast file verification.
- Reqwest for HTTP requests.
- Tracing for structured logging.
- windows-rs for native Windows integration.
- Rayon for appropriate parallel workloads.

### Media playback

- libmpv as the preferred playback engine.
- FFmpeg and FFprobe for media processing and inspection.
- libass for advanced subtitle rendering.
- Hardware-accelerated decoding through supported Windows and GPU interfaces.

Evaluate native video surface integration with Tauri early. Do not assume that embedding libmpv into a WebView2 interface is trivial.

Implement a reliable native video rendering architecture that preserves hardware acceleration, fullscreen behavior, HDR compatibility where supported, subtitle rendering and responsive playback controls.

### Automatic subtitle engine

Evaluate:

- Faster-Whisper.
- Whisper Large V3.
- Whisper Large V3 Turbo.
- CTranslate2.
- Silero VAD.
- CUDA acceleration.
- Suitable local multilingual translation models.
- Existing authorized subtitle providers.

Python may be used for an isolated subtitle inference worker where technically justified.

Do not use Python as the primary application backend.

### Communication

- WebSockets for room state and playback synchronization.
- WebRTC for real-time voice communication.
- Opus audio codec.
- LiveKit or an appropriate lightweight WebRTC architecture.
- Optional STUN and TURN services where required.

### Networking and storage

- Authenticated HTTPS file transfers.
- Resumable downloads.
- HTTP Range support.
- Direct peer connectivity where practical.
- Local-first storage.
- SQLite for local metadata.
- Optional self-hosted coordination server.

Use free and open-source dependencies where practical.

Review dependency maintenance, licensing, redistribution requirements and security before adoption.

## 4. Primary user workflow — room-first architecture

The application must be designed around rooms, not around a personal media library.

The mandatory workflow is:

1. Open Afterlight Cinema.
2. Create or join a private room.
3. Invite friends using a room code or invitation link.
4. Upload or share a movie, television episode, anime episode or other file directly into the room.
5. Automatically inspect the uploaded media.
6. Automatically obtain or generate Arabic and English subtitles.
7. Make the media available to authorized room members.
8. Allow members to stream or download the original file.
9. Start synchronized playback when participants are ready.
10. Continue communicating through voice and text chat.
11. Add additional media to the same room whenever desired.

Do not require users to import media into a separate library before sharing it.

Uploading media must feel as simple as uploading an attachment to Discord.

## 5. Accounts and private rooms

Implement secure, lightweight account and room management.

### User profiles

- Username.
- Display name.
- Profile picture.
- Online status.
- Custom status.
- Preferred subtitle language.
- Preferred audio language.
- Personal appearance settings.

### Rooms

Support:

- Permanent private rooms.
- Temporary private rooms.
- Room names.
- Room descriptions.
- Room artwork.
- Invitation codes.
- Expiring invitation links.
- Member management.
- Room ownership.
- Moderator permissions.
- Room passwords where appropriate.
- Room activity history.
- Configurable member limits.

### Permissions

Provide configurable permissions for:

- Uploading files.
- Downloading files.
- Starting playback.
- Pausing playback.
- Seeking.
- Changing the playback queue.
- Deleting shared media.
- Inviting members.
- Managing room settings.
- Starting voice sessions.

Room owners should be able to transfer ownership.

Prevent unauthorized users from discovering or accessing private rooms.

## 6. Premium visual design — extremely high priority

The application must look like a polished commercial entertainment product.

Create an original design system inspired by cinematic streaming platforms and premium desktop applications.

### Visual direction

- Pure OLED-friendly black and deep charcoal backgrounds.
- Restrained violet, indigo or cinematic blue accents.
- Large cinematic artwork.
- Beautiful typography.
- Excellent visual hierarchy.
- Consistent spacing.
- Subtle gradients.
- Tasteful depth and shadows.
- Smooth transitions.
- High-quality media thumbnails.
- Elegant iconography.
- Immersive fullscreen playback.

Avoid:

- Generic AI-generated dashboard designs.
- Excessive glassmorphism.
- Excessively rounded cards.
- Excessive gradients.
- Neon overload.
- Unnecessary whitespace.
- Oversized headings.
- Cluttered interfaces.
- Emoji-based navigation icons.
- Distracting animations.
- Placeholder artwork in production.

### Main navigation

Include:

- Home.
- My Rooms.
- Downloads.
- Watch History.
- Watchlist.
- Friends.
- Settings.

Use a collapsible sidebar with clear navigation and unread indicators.

### Home screen

Include:

- Active rooms.
- Friends currently watching.
- Continue watching.
- Recent watch parties.
- Recently shared media.
- Upcoming scheduled watch parties.
- Personal and group watchlists.

### Room interface

The room interface is the central experience.

Include:

- Room name and artwork.
- Online member list.
- Voice chat controls.
- Room text chat.
- Prominent upload button.
- Shared media list.
- Current playback status.
- Media queue.
- Download progress.
- Subtitle availability.
- Ready check.
- Start watch party button.

Provide both compact and expanded room layouts.

### Media cards

Each shared video should display:

- Thumbnail.
- Title.
- Episode information where available.
- Duration.
- Resolution.
- File size.
- HDR indicator where applicable.
- Audio languages.
- Available subtitle languages.
- Uploader.
- Upload date.
- Availability status.
- Download button.
- Play button.
- Add-to-queue button.
- Context menu.

### Video player interface

Design a premium cinematic playback experience.

Include:

- Play and pause.
- Timeline.
- Buffered progress.
- Current time and duration.
- Volume.
- Playback speed.
- Audio track selection.
- Subtitle selection.
- Subtitle customization.
- Quality selection where alternative versions exist.
- Fullscreen.
- Picture-in-picture or mini-player where practical.
- Voice chat controls.
- Room synchronization status.
- Participant readiness.
- Next episode controls.

Playback controls should automatically disappear when inactive.

Provide an optional collapsible friends and chat panel.

### Interaction quality

- Immediate feedback.
- Smooth scrolling.
- Responsive resizing.
- Keyboard shortcuts.
- Context menus.
- Drag-and-drop uploads.
- Skeleton loading.
- Accessible contrast.
- Reduced-motion mode.
- Proper focus management.
- High-DPI support.
- Support for 1080p, 1440p, 4K and ultrawide displays.

Keep most animations between 100 and 250 milliseconds.

Animations must never delay actual functionality.

## 7. Room media uploads and file sharing

Allow authorized members to upload or share files directly inside a room.

### Supported media

Support commonly used formats where the playback engine and installed components permit:

- MP4.
- MKV.
- AVI.
- MOV.
- WebM.
- M4V.
- MPEG.
- MPG.
- TS.
- M2TS.
- WMV.
- FLV.
- MP3.
- AAC.
- FLAC.
- WAV.
- Other supported media containers and codecs.

Also support general file attachments, including:

- Images.
- Documents.
- Archives.
- Subtitle files.
- Other user-selected files.

Do not automatically execute downloaded files.

### Upload behavior

Support:

- Drag-and-drop.
- File picker.
- Multiple simultaneous files.
- Entire episode collections.
- Folder imports.
- Upload queue.
- Transfer progress.
- Pause and resume.
- Cancel.
- Retry.
- Bandwidth limits.
- Transfer speed.
- Estimated completion time.
- File integrity verification.

### Zero-cost architecture

Do not assume uploaded media must be stored on a paid cloud server.

By default, sharing a file into a room should register an authorized file source on the uploader's computer.

Other authorized room members should be able to access that file while the source is online.

Implement:

- Direct authenticated transfers.
- Resumable downloads.
- HTTP Range requests.
- BLAKE3 integrity verification.
- Configurable download locations.
- Local file caching.
- Detection of unavailable file sources.
- Multiple authorized sources for the same file where feasible.
- Optional self-hosted storage.
- Clear online and offline availability indicators.

Never misrepresent a locally hosted file as permanently uploaded to cloud storage.

If the uploader goes offline and no other authorized source exists, clearly indicate that the media is temporarily unavailable.

### Peer-assisted distribution

After the core transfer system is reliable, evaluate optional peer-assisted transfers.

Authorized members who already possess a verified copy may optionally serve it to other authorized room members.

Require explicit user consent before using their upload bandwidth.

Provide upload speed limits and the ability to disable participation.

Do not implement public peer discovery.

Do not use public torrent trackers.

### Networking limitations

Research and address:

- NAT traversal.
- CGNAT.
- Firewall configuration.
- Direct connections.
- IPv6.
- Secure private networking.
- Relay fallback.
- Connection recovery.

Prefer a direct, zero-cost connection architecture.

Provide an optional private-network deployment method using suitable existing tools if automatic NAT traversal is unavailable.

Never silently route large files through paid infrastructure.

Clearly communicate when a direct connection cannot be established.

## 8. Three media playback modes

### Mode A — Direct streaming

Allow friends to stream media directly from an available authorized source.

Requirements:

- Original-quality playback whenever bandwidth permits.
- HTTP Range support.
- Seeking.
- Buffer management.
- Adaptive buffering.
- Connection recovery.
- No unnecessary transcoding.

### Mode B — Download and watch

Allow room members to download the original media file.

Requirements:

- Exact original quality.
- Integrity verification.
- Resume interrupted downloads.
- Local playback.
- Automatic recognition of previously downloaded copies.
- Minimal network usage during synchronized playback.

### Mode C — Progressive download

Where the media container and playback engine permit, allow playback before the complete file has downloaded.

Prioritize the required playback segments.

Continue downloading remaining data in the background.

Clearly indicate buffering and download progress.

Provide a safe fallback to full download when progressive playback is unsupported.

## 9. Intelligent automatic subtitle engine — flagship feature

Automatic subtitles are a primary selling point of Afterlight Cinema.

Every uploaded video should automatically enter a subtitle inspection pipeline.

The default goal is to provide both Arabic and English subtitles with minimal user intervention.

### Priority 1 — Existing embedded subtitles

Inspect all embedded subtitle tracks.

Identify:

- Language.
- Format.
- Forced subtitles.
- Hearing-impaired subtitles.
- Signs and songs tracks.
- Track titles.
- Timing.
- Styling.

Reuse high-quality existing Arabic and English subtitles whenever available.

Preserve advanced ASS/SSA anime subtitle formatting.

Do not replace suitable existing subtitles with inferior AI-generated subtitles.

### Priority 2 — Existing external subtitles

Check for matching local subtitle files.

Support:

- SRT.
- ASS.
- SSA.
- VTT.
- SUB.
- Other supported formats.

Evaluate authorized subtitle providers, including OpenSubtitles where permitted.

Search using appropriate combinations of:

- Media filename.
- File hash.
- Title.
- Release year.
- Season number.
- Episode number.
- Duration.
- Release metadata.

Respect provider authentication, rate limits, licensing and terms.

Never require a paid subtitle subscription.

If a provider is unavailable, continue using local methods.

### Priority 3 — Automatic speech recognition

When suitable subtitles are unavailable, automatically generate them using a local speech recognition model.

Evaluate Faster-Whisper with:

- Large V3 for maximum accuracy.
- Large V3 Turbo for faster processing.
- Smaller models for lower-end computers.

Use:

- GPU acceleration when available.
- CUDA on supported NVIDIA hardware.
- CPU fallback.
- Voice activity detection.
- Automatic spoken-language detection.
- Timestamped transcription.
- Word-level timestamps where beneficial.
- Context-aware segmentation.
- Configurable model quality.
- Background processing.

Support common source languages, including:

- English.
- Arabic.
- Japanese.
- Korean.
- Chinese.
- French.
- Spanish.
- Other supported languages.

### Priority 4 — Automatic translation

Generate missing Arabic and English subtitle tracks using suitable local translation models.

Evaluate multiple translation approaches rather than blindly selecting one model.

Prioritize:

- Natural Arabic phrasing.
- Accurate meaning.
- Context preservation.
- Character names.
- Consistent terminology.
- Slang.
- Humor.
- Idioms.
- Emotional tone.
- Dialogue continuity.
- Anime-specific terminology.

Translate contextual groups of subtitle lines where beneficial rather than treating every sentence independently.

Preserve subtitle timing and segmentation.

Use natural Modern Standard Arabic by default.

Avoid unnecessarily literal or awkward translations.

Do not claim AI-generated translations are equivalent to professional human subtitles.

### Subtitle quality validation

Implement automated checks for:

- Missing dialogue segments.
- Invalid timestamps.
- Overlapping subtitles.
- Excessively long lines.
- Excessively short display durations.
- Repeated hallucinated text.
- Invalid characters.
- Incorrect language detection.
- Broken Arabic shaping.
- Incorrect bidirectional text.
- Missing punctuation.
- Translation omissions.
- Subtitle timing drift.

Use confidence information where available.

Flag uncertain segments for optional manual correction.

### Subtitle synchronization

Implement tools for correcting subtitle timing.

Evaluate:

- Speech activity alignment.
- Audio-to-subtitle alignment.
- Timestamp offset detection.
- Linear drift correction.
- Segment-level correction.
- Frame-rate mismatch correction.

Provide manual adjustment controls.

Do not automatically overwrite original subtitle files.

### Subtitle customization

Support:

- Arabic only.
- English only.
- Arabic and English simultaneously.
- Subtitles disabled.
- Original-language subtitles.
- Custom fonts.
- Font size.
- Text color.
- Outline.
- Background opacity.
- Vertical positioning.
- Line spacing.
- Subtitle delay.
- Separate styling for dual-language tracks.

Proper Arabic RTL rendering is mandatory.

Support mixed Arabic and English text, punctuation and numbers.

### Subtitle processing interface

Display:

- Current processing stage.
- Model being used.
- Detected language.
- Estimated completion time where measurable.
- Progress percentage.
- GPU or CPU processing mode.
- Completed subtitle tracks.
- Errors and retry controls.

Allow users to watch media before subtitle generation finishes.

Evaluate progressive subtitle generation for long videos.

### Subtitle caching and sharing

Cache generated subtitles using:

- Media content hash.
- Audio track identifier.
- Source language.
- Model version.
- Translation model version.
- Subtitle generation settings.

Avoid regenerating identical subtitles unnecessarily.

Allow authorized room members to download completed subtitle tracks.

Provide subtitle export and import.

Allow users to edit subtitles and save corrected versions.

### AI model management

Implement an optional model manager.

- Download models only when needed.
- Show model download sizes.
- Show available disk space.
- Verify model integrity.
- Display model licenses.
- Allow model removal.
- Support CPU-only operation.
- Support GPU acceleration.
- Avoid loading AI models during normal application startup.
- Release GPU memory after subtitle processing.
- Provide configurable GPU resource limits.

No mandatory paid AI API.

## 10. Synchronized watch parties

Implement robust synchronization between all room participants.

### Authoritative room state

Maintain authoritative state containing:

- Current media identifier.
- Playback position.
- Play or pause state.
- Playback speed.
- Playback timestamp.
- Room revision.
- Current queue.
- Host identity.
- Participant readiness.

Use synchronized server time or an appropriate clock-offset estimation mechanism.

Do not synchronize solely by repeatedly broadcasting raw playback positions.

### Playback synchronization

Support:

- Synchronized play.
- Synchronized pause.
- Synchronized seeking.
- Late joining.
- Automatic reconnection.
- Host migration.
- Playback state recovery.
- Queue synchronization.
- Buffering detection.
- Drift correction.

Use gentle playback-speed correction for small drift.

Use seeking for significant drift.

Avoid unnecessary visible jumps.

### Engineering targets

- Typical synchronization drift below 150 milliseconds under suitable network conditions.
- Fast recovery after reconnection.
- Reliable synchronization across local and streamed playback.
- No cumulative drift during long viewing sessions.

Treat these as measurable targets, not guaranteed results.

### Ready check

Before starting a watch party, display:

- Who is ready.
- Who is downloading.
- Who is buffering.
- Who is missing the required media.
- Who has disconnected.

Allow the host to start immediately or wait for everyone.

### Smart pause

Provide configurable behavior:

- Pause when a participant buffers.
- Pause when a participant disconnects.
- Continue playback despite unavailable participants.
- Allow participants to temporarily desynchronize.
- Rejoin synchronized playback instantly.

### Independent preferences

Participants must be able to independently select:

- Subtitle language.
- Subtitle styling.
- Audio track.
- Volume.
- Fullscreen mode.
- Voice chat volume.

These preferences must not change playback settings for everyone else.

## 11. Media playback quality

Use the native playback engine to support high-quality local and remote playback.

Where supported:

- 720p.
- 1080p.
- 1440p.
- 4K.
- High-bitrate media.
- HDR10.
- HDR tone mapping.
- H.264.
- H.265/HEVC.
- AV1.
- VP9.
- Multiple audio tracks.
- Surround audio.
- Hardware decoding.
- Advanced anime subtitle rendering.

Do not transcode media unless necessary or explicitly requested.

Never claim support for codecs or HDR modes that have not been validated.

### Playback enhancements

Provide:

- Resume playback.
- Playback speed controls.
- Frame stepping.
- Audio delay.
- Subtitle delay.
- Aspect ratio controls.
- Audio normalization where appropriate.
- Optional night listening mode.
- Screenshot capture.
- Chapter navigation.
- Configurable keyboard shortcuts.
- Remembered playback preferences.

Preserve the original media file.

## 12. Voice chat

Integrate low-latency voice communication into private rooms.

Support:

- Join and leave voice.
- Push-to-talk.
- Voice activity detection.
- Microphone mute.
- Deafen.
- Individual participant volume.
- Input device selection.
- Output device selection.
- Microphone testing.
- Speaking indicators.
- Noise suppression.
- Echo cancellation.
- Automatic gain control where appropriate.
- Connection quality indicators.

### Cinema audio ducking

Provide optional automatic media-volume reduction when friends speak.

Allow users to configure:

- Ducking intensity.
- Attack speed.
- Recovery speed.
- Minimum voice activity duration.
- Whether ducking is enabled.

Voice chat should not noticeably interrupt movie playback.

Use existing WebRTC audio processing capabilities where appropriate.

Do not unnecessarily reinvent real-time media networking.

## 13. Text chat and reactions

Implement room-based text chat.

Support:

- Persistent messages.
- Replies.
- Mentions.
- Reactions.
- Image attachments.
- File attachments.
- Message editing.
- Message deletion.
- Unread indicators.
- Typing indicators.
- Search.
- Timestamps.

### Movie timestamp messages

Allow users to attach the current playback timestamp to a message.

Clicking the timestamp should allow authorized seeking or local preview where appropriate.

### Live reactions

Provide optional lightweight reactions during playback.

Examples:

- Laughing.
- Surprised.
- Applause.
- Scared.
- Custom reactions.

Reactions must be optional and must not obscure subtitles.

Include a distraction-free cinema mode that hides chat and reactions.

## 14. Movie, television and anime metadata

Automatically identify shared media where practical.

Extract:

- Title.
- Release year.
- Season.
- Episode number.
- Duration.
- Resolution.
- Video codec.
- Audio codec.
- Audio languages.
- Subtitle languages.
- HDR information.
- File size.

Evaluate authorized metadata providers such as TMDB and AniList.

Respect API requirements, attribution and usage terms.

Provide manual metadata correction.

Do not prevent playback when metadata is unavailable.

Generate local thumbnails when external artwork cannot be obtained.

Cache metadata and artwork.

## 15. Episode queues and group watchlists

Allow rooms to maintain organized media queues.

Support:

- Drag-and-drop queue reordering.
- Play next.
- Add to queue.
- Remove from queue.
- Automatic next episode.
- Season grouping.
- Episode progress.
- Resume group playback.
- Configurable autoplay countdown.

### Skip intro and credits

Support manual intro and credits markers.

Evaluate automatic detection using repeated audio or video fingerprints across episodes.

Do not skip content without reliable detection or user confirmation.

### Group watchlist

Allow members to suggest movies, television shows and anime.

Include:

- Voting.
- Personal recommendations.
- Priority rankings.
- Watched status.
- Random selection.
- Genre filters.
- Duration filters.

### Movie roulette

Allow the group to randomly select a title from its watchlist.

Provide filters for:

- Genre.
- Duration.
- Release year.
- Unwatched titles.
- Movies versus television versus anime.

## 16. Watch history and statistics

Maintain local and room-level watch history.

Include:

- Recently watched media.
- Completed movies.
- Completed episodes.
- Total watch time.
- Watch time with friends.
- Favorite genres.
- Most active rooms.
- Group viewing history.
- Personal ratings.
- Group ratings.
- Continue watching.

Provide optional yearly viewing recaps.

Allow users to clear their own history.

Respect room privacy and individual history preferences.

## 17. Download manager

Create a dedicated premium download manager.

Display:

- Active downloads.
- Queued downloads.
- Completed downloads.
- Failed downloads.
- Paused downloads.
- Transfer speed.
- Remaining time.
- File size.
- Source availability.
- Integrity verification status.
- Destination folder.

Support:

- Pause and resume.
- Retry.
- Cancel.
- Prioritization.
- Concurrent download limits.
- Upload bandwidth limits.
- Download bandwidth limits.
- Automatic retry.
- Disk-space checks.
- Safe temporary files.
- Atomic completion.
- Duplicate detection.

Allow users to open downloaded media directly in Afterlight Cinema.

Do not automatically delete completed downloads.

## 18. Optional media compression

Provide an optional media optimization feature for users with limited bandwidth or storage.

Use FFmpeg with hardware acceleration where supported.

Support:

- H.264.
- HEVC.
- AV1.
- NVIDIA NVENC.
- Other supported hardware encoders.
- Configurable resolution.
- Configurable quality.
- Estimated output size.
- Batch processing.

Preserve original files.

Clearly label optimized copies.

Do not automatically compress shared media.

## 19. Zero-cost deployment strategy

Design the application to operate without mandatory recurring payments.

Separate the infrastructure into:

### Coordination service

Responsible for:

- Authentication.
- Room membership.
- Invitations.
- Presence.
- Chat.
- Playback synchronization.
- Connection negotiation.

### Media sources

Responsible for:

- Serving authorized media.
- File transfers.
- Streaming.
- Subtitle generation.
- Local storage.

### Voice infrastructure

Responsible for:

- WebRTC signaling.
- Direct voice connectivity.
- Optional media routing.
- TURN fallback where available.

Evaluate the following deployment modes:

1. Local network mode.
2. Host-on-PC mode.
3. Private virtual-network mode.
4. Optional self-hosted coordination server.
5. Optional compatible free cloud infrastructure.

Do not assume a free cloud service provides permanent availability, unlimited bandwidth or unrestricted UDP connectivity.

Verify actual infrastructure requirements before recommending a deployment.

### User-friendly hosting

Provide a guided hosting setup.

Display:

- Server status.
- Connection status.
- Local address.
- Remote connection availability.
- NAT and firewall diagnostics.
- Connected participants.
- Upload bandwidth.
- Active transfers.

Provide clear instructions for friends joining remotely.

Do not automatically expose services to the public internet without explicit configuration and authorization.

## 20. Performance engineering — non-negotiable

Optimize performance from the beginning.

### Reference development hardware

Primary reference system:

- Intel Core i7-14700K.
- NVIDIA RTX 4080.
- Windows 11.
- 1440p high-refresh-rate OLED display.
- Fiber internet connection.

Also test on lower-end hardware where available.

### Engineering targets

| Metric | Target |
|---|---|
| Cold startup | Under 1.5 seconds |
| Warm startup | Under 750 milliseconds |
| Idle CPU usage | Below 0.5% average |
| Idle RAM usage | Ideally below 150 MB; investigate above 250 MB |
| Idle GPU usage | Near zero |
| Cached navigation | Under 100 milliseconds |
| Interface responsiveness | Consistent 60 FPS or higher |
| Playback | Smooth hardware-accelerated playback |
| Playback synchronization | Typically below 150 ms drift |
| Background transfer overhead | Minimal |
| Voice latency | Below 100 ms where network conditions permit |

Measure the entire application process tree, including WebView2, playback processes and optional background workers.

Measure playback, voice chat and subtitle processing separately.

These are ambitious engineering targets, not guaranteed results.

### Required optimizations

- Lazy-loaded routes.
- Lazy-loaded AI components.
- Asynchronous Rust operations.
- Efficient IPC.
- Bounded memory caches.
- Batched database writes.
- Indexed SQLite queries.
- Virtualized long lists.
- Efficient thumbnail generation.
- Hardware video decoding.
- Hardware encoding where appropriate.
- Background worker pools.
- Cancellation of obsolete operations.
- Event-driven networking.
- Minimal frontend re-rendering.
- Efficient streaming buffers.
- Backpressure handling.
- Adaptive background processing.
- Release-mode optimization.

Never block the main UI thread with:

- File hashing.
- Video inspection.
- Subtitle generation.
- File transfers.
- Compression.
- Database maintenance.
- Network operations.

### Gaming-friendly background mode

Provide a low-resource mode that:

- Pauses optional subtitle generation.
- Limits upload and download bandwidth.
- Releases unused AI models.
- Reduces background activity.
- Preserves essential room connectivity.
- Avoids unnecessary GPU usage.

## 21. Security and privacy

Security is mandatory.

Implement:

- Authenticated private rooms.
- Strong password hashing where passwords are used.
- Secure session tokens.
- Expiring invitations.
- Per-room authorization.
- Per-file authorization.
- Encrypted network transport.
- Secure credential storage.
- Rate limiting.
- Input validation.
- Restrictive Tauri capabilities.
- Content security policy.
- Path traversal protection.
- Safe filename handling.
- Archive extraction protection.
- SQL injection protection.
- Command injection protection.
- Secure temporary files.
- Safe file permissions.
- Connection timeouts.
- Resource limits.
- Dependency vulnerability checks.

Never expose arbitrary filesystem access to remote participants.

Only expose explicitly shared files.

Prevent unauthorized users from accessing files by guessing identifiers or URLs.

Do not execute uploaded files automatically.

Do not automatically open executable attachments.

Do not bypass DRM, platform authentication or access restrictions.

Require users to share only media and files they have permission to distribute.

Do not implement public piracy indexes or unauthorized content acquisition.

Do not claim end-to-end encryption unless it has genuinely been implemented and validated.

Clearly document which data is stored locally and which data is transmitted.

## 22. Reliability and recovery

Handle:

- Application crashes.
- Unexpected shutdowns.
- Network interruptions.
- Host disconnections.
- Participant disconnections.
- Corrupted downloads.
- Insufficient disk space.
- Locked files.
- Invalid media.
- Unsupported codecs.
- Subtitle processing failures.
- GPU memory exhaustion.
- Model download failures.
- Database migration failures.
- Server restarts.

Implement:

- Automatic reconnection.
- Session recovery.
- Resumable downloads.
- Transactional database operations.
- Atomic file writes.
- Structured error reporting.
- Useful diagnostic logs.
- Safe retry mechanisms.

Never lose original user media during processing.

## 23. Application architecture

Use a modular architecture with clear separation of responsibilities.

Suggested repository structure:

```text
afterlight-cinema/
├── apps/
│   └── desktop/
│       ├── src/
│       │   ├── components/
│       │   ├── features/
│       │   ├── routes/
│       │   ├── stores/
│       │   ├── hooks/
│       │   ├── services/
│       │   └── styles/
│       └── src-tauri/
├── crates/
│   ├── core/
│   ├── media/
│   ├── playback/
│   ├── synchronization/
│   ├── transfers/
│   ├── networking/
│   ├── subtitles/
│   ├── database/
│   └── security/
├── services/
│   ├── coordination/
│   └── subtitle-worker/
├── packages/
│   └── shared-types/
├── tests/
├── benchmarks/
├── docs/
├── assets/
└── scripts/
```

Adapt this structure when technically justified.

Avoid unnecessary microservices and overengineering.

Use strongly typed communication between Rust, TypeScript and optional subtitle workers.

## 24. Testing requirements

Implement comprehensive automated testing.

### Backend tests

- Authentication.
- Room permissions.
- Invitation expiration.
- File authorization.
- File transfers.
- Interrupted download recovery.
- File integrity.
- Database migrations.
- Media inspection.
- Subtitle parsing.
- Subtitle synchronization.
- Playback state synchronization.
- Clock drift handling.
- Host migration.
- Security validation.

### Frontend tests

- Navigation.
- Room creation.
- Room joining.
- File uploads.
- Download management.
- Playback controls.
- Subtitle preferences.
- Voice controls.
- Error states.
- Arabic RTL layout.
- Keyboard accessibility.
- Responsive layouts.

### Integration tests

Simulate multiple participants.

Test:

- Two users watching together.
- Five users watching together.
- Twenty connected participants.
- Late joining.
- Simultaneous downloads.
- Host disconnection.
- Reconnection.
- Buffering.
- Playback seeking.
- Network latency.
- Packet loss.
- Subtitle generation during playback.

Use authorized test media and synthetic fixtures.

Do not use copyrighted media without appropriate rights in test fixtures or repository assets.

### Performance benchmarks

Measure:

- Startup time.
- Idle RAM.
- Idle CPU.
- Playback resource consumption.
- Subtitle generation speed.
- Translation speed.
- Transfer throughput.
- Synchronization drift.
- Voice latency.
- Interface responsiveness.

Do not fabricate benchmark results.

## 25. Development roadmap

### Phase 0 — Research and architecture

- Inspect the development environment.
- Validate toolchains.
- Research native video embedding.
- Evaluate media playback architecture.
- Evaluate direct file transfer architecture.
- Evaluate NAT traversal.
- Evaluate subtitle models.
- Establish dependency licenses.
- Design database schemas.
- Establish performance baselines.
- Identify technical risks.

Prototype the highest-risk integrations before committing to the final architecture.

### Phase 1 — Application foundation and design system

- Initialize Rust and Tauri.
- Configure frontend.
- Establish design system.
- Build navigation.
- Create application shell.
- Implement settings.
- Establish database.
- Create reusable components.
- Implement dark and OLED themes.

### Phase 2 — Accounts and private rooms

- Authentication.
- Profiles.
- Room creation.
- Room invitations.
- Member management.
- Permissions.
- Presence.
- Room persistence.

### Phase 3 — Media playback

- Native video engine.
- Media inspection.
- Playback controls.
- Hardware decoding.
- Audio track selection.
- Subtitle rendering.
- Fullscreen.
- Media metadata.

### Phase 4 — File sharing and downloads

- Room uploads.
- Authorized file serving.
- Direct transfers.
- Download manager.
- Resume support.
- Integrity verification.
- Streaming.
- Progressive playback where feasible.
- Source availability.

### Phase 5 — Synchronized watch parties

- Authoritative room state.
- Clock synchronization.
- Play and pause.
- Seeking.
- Drift correction.
- Ready checks.
- Reconnection.
- Queue synchronization.
- Smart pause.

### Phase 6 — Intelligent subtitle engine

- Embedded subtitle extraction.
- External subtitle matching.
- Authorized provider integration.
- Local speech recognition.
- GPU acceleration.
- Arabic translation.
- English translation.
- Subtitle validation.
- Subtitle caching.
- Subtitle editor.
- Dual-language rendering.

### Phase 7 — Voice and text communication

- Voice channels.
- Push-to-talk.
- Noise suppression.
- Audio ducking.
- Text chat.
- Reactions.
- Timestamped messages.

### Phase 8 — Entertainment features

- Group watchlists.
- Voting.
- Movie roulette.
- Episode organization.
- Watch history.
- Statistics.
- Skip-intro tools.
- Continue watching.

### Phase 9 — Optimization and visual refinement

- Startup profiling.
- Memory profiling.
- CPU profiling.
- GPU profiling.
- Playback testing.
- Transfer testing.
- Network simulation.
- Subtitle quality evaluation.
- Accessibility.
- Visual refinement.
- Security review.

### Phase 10 — Production packaging

- Generate Windows installers.
- Create portable distribution if supported.
- Write user documentation.
- Create hosting instructions.
- Perform regression testing.
- Validate clean installation.
- Prepare GitHub release artifacts.

## 26. Autonomous development execution

You are authorized to implement all phases sequentially without waiting for routine approval.

Do not stop after Phase 0.

Do not stop after creating a plan.

Do not stop after building a prototype.

Proceed autonomously through all feasible phases.

### Execution rules

- Inspect the current environment and repository.
- Create a detailed implementation plan.
- Begin implementation immediately.
- Resolve ordinary technical problems independently.
- Install necessary free dependencies when permitted.
- Select suitable maintained libraries.
- Make reasonable architectural decisions.
- Test actual functionality.
- Preserve previously working features.
- Avoid unrelated changes.
- Prioritize a reliable core application over speculative advanced features.

If an advanced feature is blocked, document the limitation and continue with other independent work.

Only request intervention when:

- Credentials are required.
- A paid service is required.
- An irreversible or destructive operation is necessary.
- External network configuration requires user action.
- A critical blocker cannot be resolved independently.
- A major product requirement is technically infeasible.

### After every phase

1. Compile the application.
2. Execute relevant tests.
3. Launch the actual application.
4. Inspect implemented screens.
5. Test the relevant user workflows.
6. Identify deficiencies.
7. Fix discovered problems.
8. Measure relevant performance.
9. Update documentation.
10. Create a Git checkpoint.
11. Continue to the next phase.

Do not claim completion based solely on source-code inspection.

## 27. Persistent development documentation

Maintain:

- `MASTER_PLAN.md`
- `PROGRESS.md`
- `ARCHITECTURE.md`
- `DESIGN_SYSTEM.md`
- `DECISIONS.md`
- `KNOWN_ISSUES.md`
- `BENCHMARKS.md`
- `SECURITY.md`
- `SUBTITLE_QUALITY.md`
- `NETWORKING.md`
- `HOSTING_GUIDE.md`

These files must allow another agent or a new session to resume development without losing context.

If approaching an execution or context limit:

- Save the implementation.
- Update documentation.
- Record the exact remaining tasks.
- Create a Git checkpoint.
- Leave the repository in a recoverable state.

## 28. Visual refinement requirements

Perform at least three dedicated visual refinement passes.

### Pass 1 — Foundation

- Layout.
- Typography.
- Spacing.
- Information hierarchy.
- Navigation.

### Pass 2 — Interaction

- Component consistency.
- Hover states.
- Loading states.
- Animations.
- Context menus.
- Keyboard controls.

### Pass 3 — Cinematic polish

- Artwork presentation.
- Room experience.
- Fullscreen playback.
- Dual-language subtitles.
- OLED appearance.
- Accessibility.
- Responsive behavior.

Capture and inspect actual application screenshots.

Do not rely solely on source-code analysis.

Target a premium commercial-quality experience.

## 29. Production delivery

Deliver:

- Fully functional Windows application.
- Optimized release executable.
- Windows NSIS installer.
- MSI installer where supported.
- Portable distribution where properly validated.
- Complete source code.
- Server deployment files.
- Hosting setup instructions.
- Automated test results.
- Performance benchmarks.
- Subtitle quality evaluation.
- Security review.
- Screenshots of all major interfaces.
- User documentation.
- Known limitations.
- SHA-256 release checksums.

Provide clear instructions that allow a friend to install the application, join a private room, download or stream authorized media and participate in a synchronized watch party.

Prepare the repository for GitHub publication, but do not make source code public or choose a software license without my authorization.

## 30. Final acceptance scenario

The application is not considered complete until the following scenario works:

1. I install and open Afterlight Cinema.
2. I create a permanent private room.
3. I invite my friends.
4. My friends join from separate Windows computers.
5. I drag an authorized MKV or MP4 video into the room.
6. The application automatically identifies the media properties.
7. The application finds, extracts or generates Arabic and English subtitles.
8. My friends can download the original file.
9. My friends can stream the file when connectivity permits.
10. We complete a ready check.
11. We start synchronized playback.
12. Everyone can independently select subtitles and audio tracks.
13. We communicate through voice and text chat.
14. Pausing and seeking synchronize correctly.
15. A disconnected participant can reconnect and recover playback state.
16. We can add another episode without creating a new room.
17. The application remains responsive and stable.
18. No mandatory paid infrastructure is required for the validated deployment mode.

Any unverified portion of this scenario must be explicitly documented as incomplete.

Begin immediately.

Build Afterlight Cinema into a beautiful, fast, reliable and private entertainment platform that my friends and I genuinely prefer using for watching media together.