use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::Duration;

use image::codecs::jpeg::JpegEncoder;
use image::{ExtendedColorType, ImageEncoder, ImageFormat, ImageReader};

use crate::decode;
use crate::jail::{self, JAIL_FAILED, find_executable};
use crate::pixels;
use crate::reencode::{MAX_ANIMATED_FRAMES, Reencoded, Use, animated, reencode};

pub const FORMAT_WHITELIST: &str = "mov,mp4,matroska,webm";
pub const CODEC_WHITELIST: &str = "h264,hevc,vp8,vp9,libdav1d";

const FFMPEG_TIMEOUT_MS: u64 = 15_000;
const FFMPEG_MEMORY_BYTES: u64 = 1024 * 1024 * 1024;
const MAX_FRAME_BYTES: usize = 64 * 1024 * 1024;
const POSTER_WIDTH: u32 = 320;
const MAX_VIDEO_SECONDS: u32 = 10;
const FPS: u32 = 24;
const TRANSCODE_TIMEOUT_MS: u64 = 120_000;
const TRANSCODE_MEMORY_BYTES: u64 = 1536 * 1024 * 1024;
const CHAT_TRANSCODE_TIMEOUT_MS: u64 = 10 * 60_000;
const PROBE_TIMEOUT_MS: u64 = 30_000;
const CHAT_AUDIO_DECODERS: &str = "aac,mp3,mp3float,opus,vorbis,flac,pcm_s16le,pcm_f32le";
const FRAGMENTED_MP4: [&str; 5] = ["-movflags", "+frag_keyframe+empty_moov+default_base_moof", "-f", "mp4", "pipe:1"];

pub struct Tools {
    pub ffmpeg: Option<PathBuf>,
    pub prlimit: Option<PathBuf>,
    pub jail: Option<(Option<PathBuf>, String)>,
    pub host_refused: bool,
}

pub fn find_tools(production: bool) -> Tools {
    let socket = std::env::var("FFJAIL_SOCKET").ok().filter(|s| !s.is_empty());
    if socket.is_none() && production && std::env::var("GRYT_ALLOW_HOST_FFMPEG").as_deref() != Ok("1") {
        return Tools { ffmpeg: None, prlimit: None, jail: None, host_refused: true };
    }
    Tools { ffmpeg: find_executable("ffmpeg"), prlimit: find_executable("prlimit"), jail: socket.map(|s| (find_executable("ffjail"), s)), host_refused: false }
}

pub struct Fail {
    pub refused: bool,
    pub reason: String,
}

fn fail(refused: bool, reason: impl Into<String>) -> Fail {
    Fail { refused, reason: reason.into() }
}

type Command = (PathBuf, Vec<String>);

pub fn frame_command(t: &Tools, args: &[String], memory: u64, timeout_ms: u64) -> Result<Command, String> {
    if let Some((client, socket)) = &t.jail {
        let client = client.clone().ok_or("ffjail is not installed")?;
        if !Path::new(socket).exists() {
            return Err("the ffmpeg jail isn't running".into());
        }
        let head = ["run", socket, &memory.to_string(), &timeout_ms.to_string(), "--"].map(String::from);
        return Ok((client, head.into_iter().chain(args.iter().cloned()).collect()));
    }
    if t.host_refused {
        return Err("no ffmpeg jail, and GRYT_ALLOW_HOST_FFMPEG=1 isn't set".into());
    }
    let ffmpeg = t.ffmpeg.clone().ok_or("ffmpeg is not installed")?;
    if let Some(prlimit) = &t.prlimit {
        let head = [format!("--as={memory}"), "--".into(), ffmpeg.to_string_lossy().into_owned()];
        return Ok((prlimit.clone(), head.into_iter().chain(args.iter().cloned()).collect()));
    }
    if cfg!(target_os = "linux") {
        return Err("prlimit is not installed, so ffmpeg would have no memory cap".into());
    }
    Ok((ffmpeg, args.to_vec()))
}

fn strs(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

pub fn ffmpeg_args(seek: u32) -> Vec<String> {
    strs(&[
        "-nostdin", "-hide_banner", "-loglevel", "error", "-filter_threads", "1", "-protocol_whitelist", "fd",
        "-format_whitelist", FORMAT_WHITELIST, "-codec_whitelist", CODEC_WHITELIST, "-threads", "1",
        "-ss", &seek.to_string(), "-fd", "3", "-i", "fd:", "-map", "0:v:0", "-an", "-sn", "-dn", "-frames:v", "1",
        "-threads", "1", "-f", "image2pipe", "-c:v", "png", "pipe:1",
    ])
}

fn input_args(log_level: &str, decoders: &str) -> Vec<String> {
    strs(&["-nostdin", "-hide_banner", "-loglevel", log_level, "-protocol_whitelist", "fd,pipe", "-format_whitelist", FORMAT_WHITELIST, "-codec_whitelist", decoders, "-fd", "3", "-i", "fd:"])
}

const STRIP: [&str; 10] = ["-map", "0:v:0", "-map", "0:a:0?", "-sn", "-dn", "-map_metadata", "-1", "-map_chapters", "-1"];

pub fn transcode_args(banner: bool) -> Vec<String> {
    let (w, h) = if banner { (960, 492) } else { (256, 256) };
    let mut a = strs(&["-nostdin", "-hide_banner", "-loglevel", "error", "-filter_threads", "1", "-protocol_whitelist", "fd,pipe", "-format_whitelist", FORMAT_WHITELIST]);
    a.extend(strs(&["-codec_whitelist", &format!("{CODEC_WHITELIST},libsvtav1,png"), "-fd", "3", "-i", "fd:", "-map", "0:v:0", "-an", "-sn", "-dn"]));
    a.extend(strs(&["-map_metadata", "-1", "-map_chapters", "-1", "-t", &MAX_VIDEO_SECONDS.to_string()]));
    a.extend(strs(&["-vf", &format!("fps={FPS},scale={w}:{h}:force_original_aspect_ratio=increase:flags=bicubic,crop={w}:{h},setsar=1,format=yuv420p")]));
    a.extend(strs(&["-c:v", "libsvtav1", "-preset", "8", "-crf", "42", "-g", &(FPS * MAX_VIDEO_SECONDS).to_string(), "-svtav1-params", "lp=2"]));
    a.extend(strs(&FRAGMENTED_MP4));
    a
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ChatMode {
    Original,
    Balanced,
    Small,
}

impl ChatMode {
    pub fn parse(s: Option<&str>) -> ChatMode {
        match s {
            Some("balanced") => ChatMode::Balanced,
            Some("small") => ChatMode::Small,
            _ => ChatMode::Original,
        }
    }

    fn encode(self) -> (u32, u32, u32, u32) {
        match self {
            ChatMode::Original => (2560, 60, 30, 192),
            ChatMode::Balanced => (1920, 60, 32, 160),
            ChatMode::Small => (1280, 30, 38, 128),
        }
    }
}

pub fn chat_transcode_args(mode: ChatMode) -> Vec<String> {
    let (side, fps, crf, kbps) = mode.encode();
    let mut a = strs(&["-filter_threads", "1"]);
    a.extend(input_args("error", &format!("{CODEC_WHITELIST},{CHAT_AUDIO_DECODERS},libsvtav1,aac")));
    a.extend(strs(&STRIP));
    a.extend(strs(&["-vf", &format!("scale=w='min({side},iw)':h='min({side},ih)':force_original_aspect_ratio=decrease:force_divisible_by=2,setsar=1,format=yuv420p")]));
    a.extend(strs(&["-fpsmax", &fps.to_string(), "-c:v", "libsvtav1", "-preset", "10", "-crf", &crf.to_string(), "-g", "240", "-svtav1-params", "lp=2"]));
    a.extend(strs(&["-c:a", "aac", "-b:a", &format!("{kbps}k"), "-ac", "2", "-ar", "48000"]));
    a.extend(strs(&FRAGMENTED_MP4));
    a
}

pub fn chat_probe_args() -> Vec<String> {
    let mut a = input_args("info", &format!("{CODEC_WHITELIST},{CHAT_AUDIO_DECODERS}"));
    a.extend(strs(&["-map", "0:v:0", "-map", "0:a:0?", "-t", "1", "-f", "null", "-"]));
    a
}

pub fn parse_probe(stderr: &str) -> (Option<String>, Option<String>) {
    let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
    let mut found: [Option<String>; 2] = [None, None];
    for part in stderr.split("Stream #0:").skip(1) {
        let hit = (|| {
            let rest = part[digits(part)..].strip_prefix(" -> #0:")?;
            let (out, rest) = rest.split_at(digits(rest));
            let rest = rest.strip_prefix(" (")?;
            let name: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
            (!name.is_empty() && rest[name.len()..].starts_with(" (")).then_some((out.to_string(), name))
        })();
        match hit {
            Some((o, name)) if o == "0" => found[0] = Some(name),
            Some((o, name)) if o == "1" => found[1] = Some(name),
            _ => {}
        }
    }
    let [video, audio] = found;
    (video, audio)
}

pub fn chat_remux_args(video: Option<&str>, audio: Option<&str>) -> Vec<String> {
    let audio_args = if audio.is_none_or(|a| a == "aac" || a == "mp3") {
        strs(&["-c:a", "copy"])
    } else {
        strs(&["-c:a", "aac", "-b:a", "192k", "-ac", "2", "-ar", "48000"])
    };
    let mut a = input_args("error", &format!("{CODEC_WHITELIST},{CHAT_AUDIO_DECODERS},aac"));
    a.extend(strs(&STRIP));
    a.extend(strs(&["-c:v", "copy"]));
    // SEI (NAL type 6) rides inside the copied stream, past -map_metadata, and can carry encoder or camera text.
    if video == Some("h264") {
        a.extend(strs(&["-bsf:v", "filter_units=remove_types=6"]));
    }
    a.extend(audio_args);
    a.extend(strs(&FRAGMENTED_MP4));
    a
}

fn can_remux(video: Option<&str>) -> bool {
    matches!(video, Some("h264" | "vp9" | "av1"))
}

pub fn describe_failure(stderr: &str) -> String {
    let cleaned: String = stderr.chars().map(|c| if c == '\n' || ('\x20'..='\x7e').contains(&c) { c } else { '?' }).collect();
    let mut seen: Vec<String> = Vec::new();
    for line in cleaned.split('\n') {
        let line = match line.strip_prefix('[').and_then(|l| l.split_once(']')) {
            Some((_, rest)) => rest.trim_start(),
            None => line,
        }
        .trim();
        if !line.is_empty() && !line.starts_with("Last message repeated") && !seen.iter().any(|s| s == line) {
            seen.push(line.to_string());
        }
    }
    let joined: String = seen.into_iter().take(2).collect::<Vec<_>>().join(" / ").chars().take(300).collect();
    if joined.is_empty() { "ffmpeg failed without saying why".into() } else { joined }
}

fn run(cmd: &Command, input: &Path, timeout_ms: u64, max_bytes: usize) -> Result<jail::RunResult, std::io::Error> {
    jail::run(&cmd.0, &cmd.1, input, Duration::from_millis(timeout_ms), max_bytes)
}

pub fn grab_frame(input: &Path, t: &Tools) -> Result<Vec<u8>, Fail> {
    for seek in [1, 0] {
        let cmd = frame_command(t, &ffmpeg_args(seek), FFMPEG_MEMORY_BYTES, FFMPEG_TIMEOUT_MS).map_err(|m| fail(false, m))?;
        let r = run(&cmd, input, FFMPEG_TIMEOUT_MS, MAX_FRAME_BYTES).map_err(|e| fail(false, format!("could not start ffmpeg: {e}")))?;
        if r.timed_out {
            return Err(fail(true, format!("ffmpeg ran past {FFMPEG_TIMEOUT_MS}ms")));
        }
        if r.too_big {
            return Err(fail(true, "ffmpeg's frame was over the size cap"));
        }
        if t.jail.is_some() && r.code == Some(JAIL_FAILED) {
            return Err(fail(false, describe_failure(&r.stderr)));
        }
        if r.code != Some(0) {
            return Err(fail(true, describe_failure(&r.stderr)));
        }
        if !r.stdout.is_empty() {
            return Ok(r.stdout);
        }
    }
    Err(fail(true, "no video frame could be decoded"))
}

// Only the PNG ffmpeg was asked for reaches a decoder, even inside the image jail.
pub fn poster_from_frame(frame: &[u8]) -> Result<Vec<u8>, String> {
    if decode::format(frame)? != ImageFormat::Png {
        return Err("ffmpeg's frame wasn't a PNG".into());
    }
    let s = decode::still(frame, ImageFormat::Png, false)?;
    let img = pixels::fit(s.img, POSTER_WIDTH, None, true, true);
    let rgb = image::DynamicImage::ImageRgba8(img).into_rgb8();
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, 80).write_image(rgb.as_raw(), rgb.width(), rgb.height(), ExtendedColorType::Rgb8).map_err(decode::err)?;
    Ok(out)
}

pub fn emoji_args() -> Vec<String> {
    let mut a = strs(&["-filter_threads", "1"]);
    a.extend(input_args("info", &format!("{CODEC_WHITELIST},png")));
    a.extend(strs(&["-map", "0:v:0", "-an", "-sn", "-dn", "-map_metadata", "-1", "-t", &MAX_VIDEO_SECONDS.to_string(), "-frames:v", &MAX_ANIMATED_FRAMES.to_string()]));
    a.extend(strs(&["-fps_mode", "cfr", "-fpsmax", "120", "-vf", "scale=w='min(512,iw)':h='min(128,ih)':force_original_aspect_ratio=decrease,setsar=1,format=rgb24"]));
    a.extend(strs(&["-threads", "1", "-c:v", "png", "-f", "image2pipe", "pipe:1"]));
    a
}

// The rate ffmpeg wrote at, in thousandths, from the "60 fps" on its output stream's line.
fn output_rate(stderr: &str) -> Option<u32> {
    let line = stderr.split("Output #0").nth(1)?.lines().find(|l| l.contains("Video: png"))?;
    let n: f64 = line.split(", ").find_map(|p| p.trim().strip_suffix(" fps"))?.parse().ok()?;
    (n > 0.0 && n <= 1000.0).then_some((n * 1000.0).round() as u32)
}

// Four bytes of frame rate, then ffmpeg's PNGs back to back: what `emoji_from_video` reads.
pub fn emoji_frames(input: &Path, t: &Tools) -> Result<Vec<u8>, Fail> {
    let cmd = frame_command(t, &emoji_args(), FFMPEG_MEMORY_BYTES, FFMPEG_TIMEOUT_MS).map_err(|m| fail(false, m))?;
    let r = run(&cmd, input, FFMPEG_TIMEOUT_MS, MAX_FRAME_BYTES - 4).map_err(|e| fail(false, e.to_string()))?;
    let rate = output_rate(&r.stderr);
    let pngs = checked(r, t)?;
    let rate = rate.ok_or_else(|| fail(true, "the video has no frame rate"))?;
    Ok([&rate.to_be_bytes()[..], &pngs].concat())
}

fn split_pngs(mut b: &[u8]) -> Option<Vec<&[u8]>> {
    let mut out = Vec::new();
    while !b.is_empty() {
        let mut at = 8;
        loop {
            let head = b.get(at..at + 8)?;
            at = at.checked_add(12)?.checked_add(u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize)?;
            if &head[4..] == b"IEND" {
                break;
            }
        }
        out.push(b.get(..at)?);
        b = &b[at..];
    }
    Some(out)
}

pub fn emoji_from_video(b: &[u8]) -> Result<Reencoded, String> {
    let bad = "The video's frames could not be read";
    let (rate, pngs) = b.split_first_chunk::<4>().ok_or(bad)?;
    let rate = u64::from(u32::from_be_bytes(*rate)).max(1);
    let pngs = split_pngs(pngs).filter(|p| !p.is_empty() && p.len() <= MAX_ANIMATED_FRAMES).ok_or(bad)?;
    if let [one] = pngs[..] {
        return reencode(one, Use::Emoji);
    }
    // Whole milliseconds from the running time, so 60 a second doesn't drift.
    let at = |i: usize| (i as u64 * 1_000_000 + rate / 2) / rate;
    let mut frames = Vec::with_capacity(pngs.len());
    for (i, png) in pngs.iter().enumerate() {
        if decode::format(png)? != ImageFormat::Png {
            return Err(bad.into());
        }
        let img = pixels::fit(decode::still(png, ImageFormat::Png, false)?.img, 512, Some(128), false, true);
        frames.push((img, (at(i + 1) - at(i)) as u32));
    }
    animated(frames, Use::Emoji)
}

pub struct Transcoded {
    pub video: Vec<u8>,
    pub frame: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

fn finish(video: Vec<u8>, t: &Tools) -> Result<Transcoded, Fail> {
    let dir = jail::TempDir::new("gryt-transcoded-").map_err(|e| fail(false, e.to_string()))?;
    let written = dir.0.join("video.mp4");
    std::fs::write(&written, &video).map_err(|e| fail(false, e.to_string()))?;
    let frame = grab_frame(&written, t).map_err(|f| fail(true, format!("no poster from the transcode: {}", f.reason)))?;
    let (width, height) = ImageReader::with_format(Cursor::new(&frame), ImageFormat::Png).into_dimensions().map_err(|_| fail(true, "the transcode has no picture size"))?;
    Ok(Transcoded { video, frame, width, height })
}

fn checked(r: jail::RunResult, t: &Tools) -> Result<Vec<u8>, Fail> {
    if r.timed_out {
        return Err(fail(true, "the transcode ran out of time"));
    }
    if r.too_big {
        return Err(fail(true, "the transcode came out over the size cap"));
    }
    if t.jail.is_some() && r.code == Some(JAIL_FAILED) {
        return Err(fail(false, "the ffmpeg jail could not start"));
    }
    if r.code != Some(0) || r.stdout.is_empty() {
        return Err(fail(true, "the video could not be decoded"));
    }
    Ok(r.stdout)
}

pub fn transcode_video(input: &Path, banner: bool, t: &Tools) -> Result<Transcoded, Fail> {
    let cmd = frame_command(t, &transcode_args(banner), TRANSCODE_MEMORY_BYTES, TRANSCODE_TIMEOUT_MS).map_err(|m| fail(false, m))?;
    let r = run(&cmd, input, TRANSCODE_TIMEOUT_MS, MAX_FRAME_BYTES).map_err(|e| fail(false, e.to_string()))?;
    let video = checked(r, t)?;
    let mut done = finish(video, t)?;
    (done.width, done.height) = if banner { (960, 492) } else { (256, 256) };
    Ok(done)
}

pub fn transcode_chat_video(input: &Path, t: &Tools, mode: ChatMode, max_output: usize) -> Result<Transcoded, Fail> {
    let mut args = chat_transcode_args(mode);
    if mode == ChatMode::Original {
        let cmd = frame_command(t, &chat_probe_args(), TRANSCODE_MEMORY_BYTES, PROBE_TIMEOUT_MS).map_err(|m| fail(false, m))?;
        let p = run(&cmd, input, PROBE_TIMEOUT_MS, MAX_FRAME_BYTES).map_err(|e| fail(false, e.to_string()))?;
        if t.jail.is_some() && p.code == Some(JAIL_FAILED) {
            return Err(fail(false, "the ffmpeg jail could not start"));
        }
        if p.timed_out || p.code != Some(0) {
            return Err(fail(true, "the video could not be decoded"));
        }
        let (video, audio) = parse_probe(&p.stderr);
        if can_remux(video.as_deref()) {
            args = chat_remux_args(video.as_deref(), audio.as_deref());
        }
    }
    let cmd = frame_command(t, &args, TRANSCODE_MEMORY_BYTES, CHAT_TRANSCODE_TIMEOUT_MS).map_err(|m| fail(false, m))?;
    let r = run(&cmd, input, CHAT_TRANSCODE_TIMEOUT_MS, max_output).map_err(|e| fail(false, e.to_string()))?;
    let video = checked(r, t)?;
    finish(video, t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_emoji_video_keeps_its_own_timing() {
        let line = "Output #0, image2pipe, to 'pipe:1':\n  Stream #0:0(und): Video: png, rgb24, 128x128, 200 kb/s, 59.94 fps, 59.94 tbn\n";
        assert_eq!(output_rate(line), Some(59_940));
        assert_eq!(output_rate("  Stream #0:0: Video: h264, 60 fps"), None);
        let png = |c: u8| {
            let mut out = Vec::new();
            image::RgbImage::from_pixel(64, 64, image::Rgb([c, 30, 30])).write_to(&mut Cursor::new(&mut out), ImageFormat::Png).unwrap();
            out
        };
        let with = |n: u8| [60_000u32.to_be_bytes().to_vec(), (0..n).flat_map(|i| png(i * 40)).collect()].concat();
        let out = emoji_from_video(&with(6)).unwrap();
        assert_eq!((out.mime, out.width, out.height), ("image/webp", 64, 64));
        let delays: Vec<u32> = decode::frames(&out.body, ImageFormat::WebP).unwrap().unwrap().map(|f| f.unwrap().delay_ms).collect();
        assert_eq!(delays, [17, 16, 17, 17, 16, 17]);
        assert_eq!(emoji_from_video(&with(1)).unwrap().mime, "image/avif");
        let cut = with(2);
        assert!(emoji_from_video(&cut[..cut.len() - 5]).is_err() && emoji_from_video(&cut[..4]).is_err());
    }

    #[test]
    fn confines_the_input_before_it_is_opened() {
        for args in [ffmpeg_args(1), transcode_args(true), chat_transcode_args(ChatMode::Small), chat_probe_args(), chat_remux_args(None, None)] {
            let i = args.iter().position(|a| a == "-i").unwrap();
            assert_eq!(args[i + 1], "fd:");
            let before = &args[..i];
            for (flag, want) in [("-fd", "3"), ("-format_whitelist", FORMAT_WHITELIST)] {
                assert_eq!(before[before.iter().position(|a| a == flag).unwrap() + 1], want);
            }
            assert!(before.iter().any(|a| a == "-protocol_whitelist") && before.iter().any(|a| a == "-codec_whitelist"));
        }
    }

    #[test]
    fn probe_lines() {
        let log = "Stream mapping:\n  Stream #0:0 -> #0:0 (h264 (native) -> wrapped_avframe (native))\n  Stream #0:1 -> #0:1 (opus (libopus) -> pcm_s16le (native))\n";
        assert_eq!(parse_probe(log), (Some("h264".into()), Some("opus".into())));
        assert_eq!(parse_probe("Stream #0:0 -> #0:0 (vp9, libvpx"), (None, None));
        assert!(can_remux(Some("av1")) && !can_remux(Some("hevc")) && !can_remux(None));
        let bsf = |video| chat_remux_args(Some(video), None).windows(2).any(|w| w == ["-bsf:v", "filter_units=remove_types=6"]);
        assert!(bsf("h264") && !bsf("vp9") && !bsf("av1"));
    }

    #[test]
    fn failure_text() {
        assert_eq!(describe_failure("[mov @ 0x1] moov atom not found\n[in#0 @ 0x2] Error opening input\nLast message repeated 2 times\n[mov @ 0x3] moov atom not found"), "moov atom not found / Error opening input");
        assert_eq!(describe_failure(""), "ffmpeg failed without saying why");
        assert_eq!(describe_failure("caf\u{e9}"), "caf?");
    }

    #[test]
    fn where_ffmpeg_runs() {
        let t = |ffmpeg, prlimit, refused| Tools { ffmpeg, prlimit, jail: None, host_refused: refused };
        let (f, p) = (Some(PathBuf::from("/bin/ffmpeg")), Some(PathBuf::from("/bin/prlimit")));
        assert_eq!(frame_command(&t(f.clone(), p, false), &strs(&["-x"]), 1234, 5).unwrap(), (PathBuf::from("/bin/prlimit"), strs(&["--as=1234", "--", "/bin/ffmpeg", "-x"])));
        assert!(frame_command(&t(f.clone(), None, true), &[], 1, 1).unwrap_err().contains("GRYT_ALLOW_HOST_FFMPEG"));
        assert_eq!(frame_command(&t(None, None, false), &[], 1, 1).unwrap_err(), "ffmpeg is not installed");
    }

    #[test]
    fn poster_is_320_wide_jpeg() {
        let mut png = Vec::new();
        image::RgbImage::new(640, 360).write_to(&mut Cursor::new(&mut png), ImageFormat::Png).unwrap();
        let jpeg = poster_from_frame(&png).unwrap();
        assert_eq!(image::GenericImageView::dimensions(&image::load_from_memory(&jpeg).unwrap()), (320, 180));
        assert!(poster_from_frame(b"not a picture").is_err());
        let mut gif = Vec::new();
        image::RgbImage::new(64, 36).write_to(&mut Cursor::new(&mut gif), ImageFormat::Gif).unwrap();
        assert_eq!(poster_from_frame(&gif).unwrap_err(), "ffmpeg's frame wasn't a PNG");
    }
}
