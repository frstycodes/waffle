# Upload fit: feasibility

Mock: `design/explore-upload-fit.html`. Nothing is built yet.

## Where uploads are built today

- `src/sending.rs` `add_files` (≈line 213): picked, dropped and pasted files become `attachments::PendingFile`s, and `attachments::admit` (`src/attachments.rs:61`) turns away any file over the limit with "{name} is over your {limit} upload limit."
- `src/chat/composer.rs` `attachment_tray` / `tray_card` (≈line 278): the 184px cards, hover bar (Spoiler, Modify, Remove), name and size line.
- `PendingFile.path` is what gets uploaded (`PendingFile::upload`), so a compressed or clipped file is simply a new temp file the card points at, with a new `size`. No change to the upload protocol is needed.
- `FileKind::of` already sorts image and video by extension. Thumbnails come from `os_image::thumbnail` on a background task.

Hook point: in `add_files`, a file over the limit goes into the tray as **Compressing** instead of being dropped by `admit`. A background task writes the smaller file and swaps the card's path and size when it's done. Send waits while any card is still compressing.

## How the limit is known

- `discord::upload_limit(premium_type, guild_tier)` (`src/discord/http.rs:259`) returns the larger of the user's limit (Nitro 500 MB, Basic or Classic 50 MB, free 10 MB) and the server's boost limit (level 3 100 MB, level 2 50 MB, otherwise 10 MB). `my_account.premium_type` comes from READY, and `guild.premium_tier` from the guild. `src/discord/tests.rs:169` tests it.
- Discord's own client calls this "Send Compressed" and has an "Auto-compress Images" setting ("When this is on, images sent will be compressed."). Its tray copy reads "Upload up to 10 files. Max {fileUploadLimit} total.", and an error says "Maximum total size is {maxSizeMb} MB".
- **Open question.** Those strings say the limit covers the whole message. `admit` checks each file on its own. Not verified: which of the two the API enforces. If it's the total, the target for each file is its share of what's left, and the rule below runs on that share. This needs settling before build. It's a one-request test with two 6 MB files on a free account.

## The fit rule

Every video compresses to fit, however long it is. Watchability is reported, never enforced, except at the physical floor. The rule is in the mock's section 2 and in the trimmer's JS:

- budget = limit × 0.97 (container overhead and VBR overshoot)
- total bits/s = budget × 8 ÷ duration
- audio takes 128 kbps (total ≥ 2 Mbps), 96 (≥ 800 kbps), 64 (≥ 300 kbps), or 32 kbps
- video = total − audio. Under **100 kbps** of video, nothing is sent: **Clip** is required. This is the only hard stop.
- resolution: the first of source, 1080, 720, 540, 480, 360 and 240p (never above the source) where video ÷ (w × h × 30 fps) ≥ **0.07 bpp**. If none, 240p at whatever bitrate is left. Both resolution and bitrate drop.
- tier, from what that gives: **Sharp** ≥ 720p, **Clear** 480–540p, **Soft** 360p, **Blurry** 240p at ≥ 0.07 bpp, **Very blurry** 240p below it
- shown: Sharp and Clear as a quiet size line. Soft with its tier in the line. Blurry and Very blurry with a warning tier and one composer line that suggests Clip. All of them send on Enter, with no confirm dialog.

At 10 MB, a 1080p source stays Sharp to 0:40, Clear to 1:26, Soft to 2:29, Blurry to 5:30, and Very blurry to 10:17. Past that it needs Clip. The mock has the table for 50, 100 and 500 MB. The 0.07 bpp floor and the tier cut-offs are tuning knobs, so they should be named constants. Check them against real clips before fixing them, because game footage is harder to compress than a talking head. 30 fps is held throughout. Dropping to 24 or 15 fps on the lowest tiers would buy back sharpness, but it's not in the mock.

## Encoders

**Images.** The `image` crate (0.25, `png` + `jpeg` features, already a dependency) has `JpegEncoder::new_with_quality`, verified in the crate source. Its WebP encoder is lossless only, so it's no help here.

- Opaque pictures: decode, then binary-search JPEG quality between 92 and 60. If quality 60 still doesn't fit, scale by √(target ÷ size) and search again.
- Pictures with alpha: stay PNG and only downscale.
- HEIC and AVIF: `image` can't decode them. On macOS, `os_image` already opens any picture with `NSImage::initWithContentsOfFile` and draws it into an `NSBitmapImageRep`, and a full-size decode is the same code without the 96px target. On Windows, `os_image` goes through the Shell's `IShellItemImageFactory`, which only makes thumbnails, so full-size HEIC there needs WIC. That's new code. Not verified: whether WIC decodes HEIC without the HEIF extension.
- GIF: out of scope. It keeps today's too-big error. Discord compresses GIFs only for avatars ("This GIF was compressed to fit the {maxSize} upload limit.").

**Video.** Use the OS frameworks, because phone video is usually HEVC.

- **macOS (recommended first):** AVFoundation `AVAssetReader` → `AVAssetWriter` with `AVVideoAverageBitRateKey` and the target size, hardware H.264 through VideoToolbox, and AAC passed through or re-encoded at 96 kbps. `timeRange` on the reader does the trim. This decodes everything the Mac plays, HEVC and ProRes included. `objc2-av-foundation` is already a dependency, but only with player and capture features, so the `AVAssetReader*` / `AVAssetWriter*` features need adding. A clip that fits untouched can use `AVAssetExportSession` with the passthrough preset and `timeRange`, which is fast but cuts on keyframes. Not verified: the exact cut behaviour of passthrough with a non-keyframe start. It's believed to snap to the previous keyframe.
- **Windows:** Media Foundation `IMFSourceReader` → `IMFSinkWriter`, with the H.264 encoder MFT at `MF_MT_AVG_BITRATE`. `src/voice/video_mf.rs` already drives a hardware H.264 MFT for Go Live, so the encoder side is known ground. The source reader decodes H.264 always, and HEVC only with the HEVC extension installed. Not verified on a clean Windows install.
- **Fallback, any OS:** Waffle already demuxes MP4 (`mp4` 0.14), decodes H.264 (`crate::h264`, OpenH264) and encodes with OpenH264 (`src/voice/video.rs`). That covers H.264 MP4 or MOV only, with no HEVC, VP9 or AV1, and it needs an MP4 muxer: the `mp4` crate has `Mp4Writer`, which isn't used yet. It's worth having only if Linux matters. Otherwise anything else lands in the **Can't compress** state.

**Recommendation:** images with `image` plus OS decode, and video with AVFoundation on macOS and Media Foundation on Windows, both behind one `fit::video(path, budget, range) -> Task<PathBuf>`. Ship macOS first, since that's where the AVFoundation features are one Cargo line away. Encoding runs off the main thread. Progress comes back as a fraction on the card's own small entity, so a 30 fps progress tick never notifies `Waffle` (CLAUDE.md, Rendering).

## Size of the build

- `src/upload_fit/` with `image.rs`, `video_mac.rs`, `video_win.rs`, and `rule.rs`, which holds the fit rule with a unit test of the table in the mock.
- `PendingFile` gains a state (`Ready` / `Compressing(progress)` / `Clipped { range }` / `TooLong` / `Unreadable`). It carries the tier the encoder settled on, and the tray card reads both.
- A `ui` trimmer component (a filmstrip plus a range slider with two thumbs). `src/ui/slider.rs` exists. The second thumb is added there as an option of `Slider` (shadcn's Slider takes a two-value `value`), not as a new component.
- The Clip Video dialog through `ui::Dialog`. Its filmstrip frames come from the same reader, sampled at 10 points.
