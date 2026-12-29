use crate::hardware::{get_working_encoder_chain, VideoEncoder};
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuBackend {
    Nvenc,
    Amf,
    Qsv,
    Cpu,
}

impl GpuBackend {
    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            GpuBackend::Nvenc => "NVIDIA NVENC",
            GpuBackend::Amf => "AMD AMF",
            GpuBackend::Qsv => "Intel QSV",
            GpuBackend::Cpu => "CPU",
        }
    }

    #[allow(dead_code)]
    pub fn from_video_encoder(enc: VideoEncoder) -> Self {
        match enc {
            VideoEncoder::Nvenc => GpuBackend::Nvenc,
            VideoEncoder::Amf => GpuBackend::Amf,
            VideoEncoder::Qsv => GpuBackend::Qsv,
            VideoEncoder::Libx264 => GpuBackend::Cpu,
        }
    }
}

static DETECTED_HEVC_CHAIN: OnceLock<Vec<VideoEncoder>> = OnceLock::new();

fn encoder_works_1s(ffmpeg_path: &OsStr, encoder: &str) -> bool {
    let mut cmd = Command::new(ffmpeg_path);
    cmd.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-f",
        "lavfi",
        "-i",
        "testsrc=duration=1:size=320x240:rate=30",
        "-t",
        "1",
        "-frames:v",
        "30",
        "-pix_fmt",
        "nv12",
        "-c:v",
        encoder,
        "-f",
        "null",
        "-",
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::null());

    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let Ok(mut child) = cmd.spawn() else {
        return false;
    };

    let start = Instant::now();
    let timeout = Duration::from_secs(8);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return false;
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

pub fn get_hevc_encoder_chain(ffmpeg_path: &Path) -> Vec<VideoEncoder> {
    DETECTED_HEVC_CHAIN
        .get_or_init(|| {
            let mut chain = Vec::new();
            for (enc, ve) in [
                ("hevc_nvenc", VideoEncoder::Nvenc),
                ("hevc_amf", VideoEncoder::Amf),
                ("hevc_qsv", VideoEncoder::Qsv),
            ] {
                if encoder_works_1s(ffmpeg_path.as_os_str(), enc) {
                    chain.push(ve);
                }
            }
            chain.push(VideoEncoder::Libx264);
            chain
        })
        .clone()
}

pub fn detect_gpu_backend<P: AsRef<OsStr>>(ffmpeg_path: P, is_hevc: bool) -> GpuBackend {
    let ff = Path::new(ffmpeg_path.as_ref());
    let chain = if is_hevc {
        get_hevc_encoder_chain(ff)
    } else {
        get_working_encoder_chain(ff)
    };
    GpuBackend::from_video_encoder(*chain.first().unwrap_or(&VideoEncoder::Libx264))
}

pub fn build_hwaccel_input_args(
    backend: GpuBackend,
    can_hw_decode: bool,
    zero_copy_cuda: bool,
) -> Vec<String> {
    if !can_hw_decode {
        return Vec::new();
    }
    let items: &[&str] = match (backend, zero_copy_cuda) {
        (GpuBackend::Nvenc, true) => &["-hwaccel", "cuda", "-hwaccel_output_format", "cuda"],
        (GpuBackend::Nvenc, false) => &["-hwaccel", "cuda"],
        (GpuBackend::Amf, _) => &["-hwaccel", "d3d11va"],
        (GpuBackend::Qsv, _) => &["-hwaccel", "qsv"],
        (GpuBackend::Cpu, _) => &[],
    };
    items.iter().map(|s| (*s).to_string()).collect()
}

pub fn build_video_encoder_args_ex(
    backend: GpuBackend,
    is_hevc: bool,
    crf: u8,
    target_kbps: Option<u32>,
    zero_copy_cuda: bool,
) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    let q = crf.clamp(1, 51);
    let push = |v: &mut Vec<String>, items: &[&str]| {
        v.extend(items.iter().map(|s| (*s).to_string()));
    };

    match (backend, is_hevc) {
        (GpuBackend::Nvenc, hevc) => {
            let codec = if hevc { "hevc_nvenc" } else { "h264_nvenc" };
            push(&mut args, &["-c:v", codec, "-preset", "p2", "-rc", "vbr"]);
            if let Some(kbps) = target_kbps {
                let maxrate = (kbps as f64 * 1.3).round() as u32;
                let bufsize = kbps.saturating_mul(2);
                args.extend([
                    "-b:v".into(),
                    format!("{}k", kbps),
                    "-maxrate".into(),
                    format!("{}k", maxrate),
                    "-bufsize".into(),
                    format!("{}k", bufsize),
                ]);
            } else {
                args.extend(["-cq".into(), q.to_string(), "-b:v".into(), "0".into()]);
            }
            if !zero_copy_cuda {
                push(&mut args, &["-pix_fmt", "yuv420p"]);
            }
        }
        (GpuBackend::Amf, hevc) => {
            let codec = if hevc { "hevc_amf" } else { "h264_amf" };
            push(&mut args, &["-c:v", codec, "-quality", "speed"]);
            if let Some(kbps) = target_kbps {
                let maxrate = (kbps as f64 * 1.3).round() as u32;
                let bufsize = kbps.saturating_mul(2);
                args.extend([
                    "-rc".into(),
                    "vbr_peak".into(),
                    "-b:v".into(),
                    format!("{}k", kbps),
                    "-maxrate".into(),
                    format!("{}k", maxrate),
                    "-bufsize".into(),
                    format!("{}k", bufsize),
                ]);
            } else {
                args.extend([
                    "-rc".into(),
                    "cqp".into(),
                    "-qp_i".into(),
                    q.to_string(),
                    "-qp_p".into(),
                    q.to_string(),
                ]);
            }
            push(&mut args, &["-pix_fmt", "yuv420p"]);
        }
        (GpuBackend::Qsv, hevc) => {
            let codec = if hevc { "hevc_qsv" } else { "h264_qsv" };
            push(&mut args, &["-c:v", codec, "-preset", "veryfast"]);
            if let Some(kbps) = target_kbps {
                let maxrate = (kbps as f64 * 1.3).round() as u32;
                let bufsize = kbps.saturating_mul(2);
                args.extend([
                    "-b:v".into(),
                    format!("{}k", kbps),
                    "-maxrate".into(),
                    format!("{}k", maxrate),
                    "-bufsize".into(),
                    format!("{}k", bufsize),
                ]);
            } else {
                args.extend(["-global_quality".into(), q.to_string()]);
            }
        }
        (GpuBackend::Cpu, hevc) => {
            let codec = if hevc { "libx265" } else { "libx264" };
            push(&mut args, &["-c:v", codec, "-preset", "veryfast"]);
            if let Some(kbps) = target_kbps {
                let maxrate = (kbps as f64 * 1.3).round() as u32;
                let bufsize = kbps.saturating_mul(2);
                args.extend([
                    "-b:v".into(),
                    format!("{}k", kbps),
                    "-maxrate".into(),
                    format!("{}k", maxrate),
                    "-bufsize".into(),
                    format!("{}k", bufsize),
                ]);
            } else {
                args.extend(["-crf".into(), q.to_string()]);
            }
            push(&mut args, &["-pix_fmt", "yuv420p"]);
        }
    }

    if is_hevc {
        push(&mut args, &["-tag:v", "hvc1"]);
    }

    args
}

#[allow(dead_code)]
pub fn build_video_encoder_args(
    backend: GpuBackend,
    is_hevc: bool,
    crf: u8,
    target_kbps: Option<u32>,
) -> Vec<String> {
    build_video_encoder_args_ex(backend, is_hevc, crf, target_kbps, false)
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct MediaProbe {
    pub width: u32,
    pub height: u32,
    pub duration_sec: f64,
    pub file_size_bytes: u64,
    pub video_bitrate_bps: Option<u64>,
    pub pix_fmt: String,
    pub is_10bit_or_non420: bool,
    pub audio_codec: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct CompressProgress {
    pub pct: f64,
    pub eta_sec: Option<u64>,
    pub speed: String,
    pub encoder: String,
    pub encoder_key: String,
    pub stage: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct CompressOutcome {
    pub used_encoder: String,
    pub used_encoder_key: String,
    pub kept_original: bool,
    pub input_bytes: u64,
    pub output_bytes: u64,
    pub message: String,
}

impl CompressOutcome {
    #[allow(dead_code)]
    pub fn backend(&self) -> GpuBackend {
        GpuBackend::from_video_encoder(VideoEncoder::from_ffmpeg_name(&self.used_encoder_key))
    }
}

#[allow(dead_code)]
pub struct CancelHandle {
    pub cancelled: AtomicBool,
    pub active_pid: AtomicU32,
}

impl Default for CancelHandle {
    fn default() -> Self {
        Self {
            cancelled: AtomicBool::new(false),
            active_pid: AtomicU32::new(0),
        }
    }
}

#[allow(dead_code)]
impl CancelHandle {
    pub fn reset(&self) {
        self.cancelled.store(false, Ordering::SeqCst);
        self.active_pid.store(0, Ordering::SeqCst);
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        let pid = self.active_pid.load(Ordering::SeqCst);
        if pid != 0 {
            #[cfg(target_os = "windows")]
            {
                let _ = Command::new("taskkill")
                    .args(["/PID", &pid.to_string(), "/F", "/T"])
                    .creation_flags(CREATE_NO_WINDOW)
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
            #[cfg(not(target_os = "windows"))]
            {
                let _ = Command::new("kill")
                    .args(["-KILL", &pid.to_string()])
                    .status();
            }
        }
    }
}

fn fallback_probe(input: &Path) -> MediaProbe {
    let file_size_bytes = fs::metadata(input).map(|m| m.len()).unwrap_or(0);
    MediaProbe {
        width: 0,
        height: 0,
        duration_sec: 0.0,
        file_size_bytes,
        video_bitrate_bps: None,
        pix_fmt: "unknown".into(),
        is_10bit_or_non420: true,
        audio_codec: Some("unknown".into()),
    }
}

pub fn probe_media(ffprobe_bin: &Path, input: &Path) -> MediaProbe {
    let probe_exe = if ffprobe_bin.exists() {
        ffprobe_bin
    } else {
        Path::new("ffprobe")
    };

    let mut cmd = Command::new(probe_exe);
    cmd.args([
        "-v",
        "error",
        "-show_entries",
        "format=duration,size,bit_rate:stream=codec_type,codec_name,width,height,pix_fmt,bit_rate",
        "-of",
        "json",
    ])
    .arg(input)
    .stdout(Stdio::piped())
    .stderr(Stdio::null());

    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let Ok(out) = cmd.output() else {
        return fallback_probe(input);
    };
    if !out.status.success() {
        return fallback_probe(input);
    }
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&out.stdout) else {
        return fallback_probe(input);
    };

    let streams = v["streams"].as_array().cloned().unwrap_or_default();
    let Some(v_stream) = streams
        .iter()
        .find(|s| s["codec_type"].as_str() == Some("video"))
    else {
        return fallback_probe(input);
    };
    let a_stream = streams
        .iter()
        .find(|s| s["codec_type"].as_str() == Some("audio"));

    let width = v_stream["width"].as_u64().unwrap_or(0) as u32;
    let height = v_stream["height"].as_u64().unwrap_or(0) as u32;
    let pix_fmt = v_stream["pix_fmt"]
        .as_str()
        .unwrap_or("yuv420p")
        .to_ascii_lowercase();
    let is_10bit_or_non420 = pix_fmt.contains("10")
        || pix_fmt.contains("p010")
        || pix_fmt.contains("12")
        || !matches!(pix_fmt.as_str(), "yuv420p" | "nv12");

    let audio_codec = match a_stream {
        Some(s) => s["codec_name"]
            .as_str()
            .map(|c| c.to_ascii_lowercase())
            .or_else(|| Some("unknown".into())),
        None => Some("none".into()),
    };

    let duration_sec = v["format"]["duration"]
        .as_str()
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);

    let file_size_bytes = fs::metadata(input)
        .map(|m| m.len())
        .or_else(|_| {
            v["format"]["size"]
                .as_str()
                .and_then(|s| s.parse::<u64>().ok())
                .ok_or(())
        })
        .unwrap_or(0);

    let audio_bps = a_stream
        .and_then(|s| s["bit_rate"].as_str())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(if audio_codec.as_deref() == Some("none") {
            0
        } else {
            160_000
        });

    let stream_vbps = v_stream["bit_rate"]
        .as_str()
        .and_then(|s| s.parse::<u64>().ok());
    let fmt_bps = v["format"]["bit_rate"]
        .as_str()
        .and_then(|s| s.parse::<u64>().ok())
        .or_else(|| {
            if duration_sec > 0.5 && file_size_bytes > 0 {
                Some(((file_size_bytes as f64 * 8.0) / duration_sec) as u64)
            } else {
                None
            }
        });

    let video_bitrate_bps = stream_vbps.or_else(|| fmt_bps.map(|b| b.saturating_sub(audio_bps)));

    MediaProbe {
        width,
        height,
        duration_sec,
        file_size_bytes,
        video_bitrate_bps,
        pix_fmt,
        is_10bit_or_non420,
        audio_codec,
    }
}

fn round_even(val: f64) -> u32 {
    let n = val.round().max(2.0) as u32;
    (n / 2) * 2
}

pub fn compute_even_target_1080(width: u32, height: u32) -> (u32, u32) {
    if width == 0 || height == 0 {
        return (0, 0);
    }
    if height > width {
        (1080, round_even(height as f64 * 1080.0 / width as f64))
    } else {
        (round_even(width as f64 * 1080.0 / height as f64), 1080)
    }
}

fn parse_hms_to_sec(raw: &str) -> Option<f64> {
    let mut parts = raw.trim().split(':');
    let h: f64 = parts.next()?.parse().ok()?;
    let m: f64 = parts.next()?.parse().ok()?;
    let s: f64 = parts.next()?.parse().ok()?;
    if h >= 0.0 && m >= 0.0 && s >= 0.0 {
        Some(h * 3600.0 + m * 60.0 + s)
    } else {
        None
    }
}

fn encoder_key_and_label(enc: VideoEncoder, use_h265: bool) -> (&'static str, &'static str) {
    match (enc, use_h265) {
        (VideoEncoder::Nvenc, false) => ("h264_nvenc", "NVIDIA NVENC (h264_nvenc)"),
        (VideoEncoder::Nvenc, true) => ("hevc_nvenc", "NVIDIA NVENC (hevc_nvenc)"),
        (VideoEncoder::Amf, false) => ("h264_amf", "AMD AMF (h264_amf)"),
        (VideoEncoder::Amf, true) => ("hevc_amf", "AMD AMF (hevc_amf)"),
        (VideoEncoder::Qsv, false) => ("h264_qsv", "Intel QSV (h264_qsv)"),
        (VideoEncoder::Qsv, true) => ("hevc_qsv", "Intel QSV (hevc_qsv)"),
        (VideoEncoder::Libx264, false) => ("libx264", "CPU (libx264)"),
        (VideoEncoder::Libx264, true) => ("libx265", "CPU (libx265)"),
    }
}

pub fn build_smart_compress_args(
    input: &Path,
    output: &Path,
    probe: &MediaProbe,
    enc: VideoEncoder,
    use_h265: bool,
    use_hw_pipeline: bool,
    downscale_to_1080: bool,
    crf: u8,
) -> Vec<String> {
    let mut args = vec![
        "-y".into(),
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-progress".into(),
        "pipe:1".into(),
        "-nostats".into(),
    ];

    let even_dims = probe.width > 0
        && probe.height > 0
        && probe.width % 2 == 0
        && probe.height % 2 == 0;
    let short_side = probe.width.min(probe.height);
    let need_scale = downscale_to_1080 && short_side > 1080;
    let (tw, th) = if need_scale {
        compute_even_target_1080(probe.width, probe.height)
    } else {
        (probe.width, probe.height)
    };

    let hw_frames_in_gpu = use_hw_pipeline
        && even_dims
        && matches!(enc, VideoEncoder::Nvenc | VideoEncoder::Qsv);

    if use_hw_pipeline {
        match enc {
            VideoEncoder::Nvenc if hw_frames_in_gpu => {
                args.extend([
                    "-hwaccel".into(),
                    "cuda".into(),
                    "-hwaccel_output_format".into(),
                    "cuda".into(),
                ]);
            }
            VideoEncoder::Nvenc => args.extend(["-hwaccel".into(), "cuda".into()]),
            VideoEncoder::Amf => args.extend(["-hwaccel".into(), "d3d11va".into()]),
            VideoEncoder::Qsv if hw_frames_in_gpu => {
                args.extend([
                    "-hwaccel".into(),
                    "qsv".into(),
                    "-hwaccel_output_format".into(),
                    "qsv".into(),
                ]);
            }
            VideoEncoder::Qsv => args.extend(["-hwaccel".into(), "qsv".into()]),
            VideoEncoder::Libx264 => {}
        }
    }

    args.extend(["-i".into(), input.to_string_lossy().to_string()]);
    args.extend(["-map".into(), "0:v:0".into(), "-map".into(), "0:a:0?".into()]);

    if hw_frames_in_gpu && enc == VideoEncoder::Nvenc {
        if need_scale && tw > 0 && th > 0 {
            args.extend(["-vf".into(), format!("scale_cuda=w={tw}:h={th}:format=nv12")]);
        } else if probe.is_10bit_or_non420 {
            args.extend(["-vf".into(), "scale_cuda=format=nv12".into()]);
        }
    } else if hw_frames_in_gpu && enc == VideoEncoder::Qsv {
        if need_scale && tw > 0 && th > 0 {
            args.extend(["-vf".into(), format!("scale_qsv=w={tw}:h={th}:format=nv12")]);
        } else if probe.is_10bit_or_non420 {
            args.extend(["-vf".into(), "scale_qsv=format=nv12".into()]);
        }
    } else {
        let mut filters: Vec<String> = Vec::new();
        if need_scale && tw > 0 && th > 0 {
            filters.push(format!("scale={tw}:{th}"));
        } else if !even_dims {
            filters.push("scale=trunc(iw/2)*2:trunc(ih/2)*2".into());
        }
        if probe.is_10bit_or_non420 || enc == VideoEncoder::Libx264 {
            filters.push("format=yuv420p".into());
        }
        if !filters.is_empty() {
            args.extend(["-vf".into(), filters.join(",")]);
        }
        args.extend(["-pix_fmt".into(), "yuv420p".into()]);
    }

    // Source video bitrate ~60% ceiling
    let cap_kbps: Option<u64> = probe
        .video_bitrate_bps
        .map(|bps| ((bps as f64 * 0.60) / 1000.0).round() as u64)
        .filter(|&k| k >= 120);

    let q_str = crf.clamp(1, 51).to_string();
    let (codec_name, _) = encoder_key_and_label(enc, use_h265);

    match enc {
        VideoEncoder::Nvenc => {
            args.extend([
                "-c:v".into(),
                codec_name.into(),
                "-preset".into(),
                "p2".into(),
                "-rc".into(),
                "vbr".into(),
                "-cq".into(),
                q_str,
                "-b:v".into(),
                "0".into(),
            ]);
            if let Some(cap) = cap_kbps {
                args.extend([
                    "-maxrate".into(),
                    format!("{cap}k"),
                    "-bufsize".into(),
                    format!("{}k", cap.saturating_mul(2)),
                ]);
            }
        }
        VideoEncoder::Amf => {
            if let Some(cap) = cap_kbps {
                // CQP ignores maxrate on AMF; switch to VBR Peak to honor 60% cap
                let target = (cap as f64 * 0.85).round().max(100.0) as u64;
                args.extend([
                    "-c:v".into(),
                    codec_name.into(),
                    "-quality".into(),
                    "speed".into(),
                    "-rc".into(),
                    "vbr_peak".into(),
                    "-b:v".into(),
                    format!("{target}k"),
                    "-maxrate".into(),
                    format!("{cap}k"),
                    "-bufsize".into(),
                    format!("{}k", cap.saturating_mul(2)),
                ]);
            } else {
                args.extend([
                    "-c:v".into(),
                    codec_name.into(),
                    "-quality".into(),
                    "speed".into(),
                    "-rc".into(),
                    "cqp".into(),
                    "-qp_i".into(),
                    q_str.clone(),
                    "-qp_p".into(),
                    q_str,
                ]);
            }
        }
        VideoEncoder::Qsv => {
            if let Some(cap) = cap_kbps {
                let target = (cap as f64 * 0.85).round().max(100.0) as u64;
                args.extend([
                    "-c:v".into(),
                    codec_name.into(),
                    "-preset".into(),
                    "veryfast".into(),
                    "-b:v".into(),
                    format!("{target}k"),
                    "-maxrate".into(),
                    format!("{cap}k"),
                    "-bufsize".into(),
                    format!("{}k", cap.saturating_mul(2)),
                ]);
            } else {
                args.extend([
                    "-c:v".into(),
                    codec_name.into(),
                    "-preset".into(),
                    "veryfast".into(),
                    "-global_quality".into(),
                    q_str,
                ]);
            }
        }
        VideoEncoder::Libx264 => {
            args.extend([
                "-c:v".into(),
                codec_name.into(),
                "-preset".into(),
                "veryfast".into(),
                "-crf".into(),
                q_str,
            ]);
            if use_h265 {
                args.extend(["-x265-params".into(), "log-level=error".into()]);
            }
            if let Some(cap) = cap_kbps {
                args.extend([
                    "-maxrate".into(),
                    format!("{cap}k"),
                    "-bufsize".into(),
                    format!("{}k", cap.saturating_mul(2)),
                ]);
            }
        }
    }

    if use_h265 {
        args.extend(["-tag:v".into(), "hvc1".into()]);
    }

    match probe.audio_codec.as_deref() {
        Some("aac") => args.extend(["-c:a".into(), "copy".into()]),
        Some("none") => args.push("-an".into()),
        _ => args.extend(["-c:a".into(), "aac".into(), "-b:a".into(), "160k".into()]),
    }

    args.extend(["-movflags".into(), "+faststart".into()]);
    args.push(output.to_string_lossy().to_string());
    args
}

#[allow(dead_code, clippy::too_many_arguments)]
pub fn run_smart_compress_to_temp<F>(
    ffmpeg_bin: &Path,
    ffprobe_bin: &Path,
    input: &Path,
    tmp_out: &Path,
    crf: u8,
    use_h265: bool,
    downscale_to_1080: bool,
    cancel: Arc<CancelHandle>,
    mut on_progress: F,
) -> Result<CompressOutcome, String>
where
    F: FnMut(CompressProgress),
{
    let probe = probe_media(ffprobe_bin, input);
    let chain = if use_h265 {
        get_hevc_encoder_chain(ffmpeg_bin)
    } else {
        get_working_encoder_chain(ffmpeg_bin)
    };

    let mut last_err = String::from("Uygun kodlayici bulunamadi.");
    let mut used_encoder: Option<VideoEncoder> = None;

    'outer: for enc in chain {
        let (enc_key, enc_label) = encoder_key_and_label(enc, use_h265);
        let hw_attempts: &[bool] = if enc == VideoEncoder::Libx264 {
            &[false]
        } else {
            &[true, false]
        };

        for &use_hw in hw_attempts {
            if cancel.cancelled.load(Ordering::SeqCst) {
                let _ = fs::remove_file(tmp_out);
                return Err("\u{0130}ptal edildi.".into());
            }

            let _ = fs::remove_file(tmp_out);
            let args = build_smart_compress_args(
                input,
                tmp_out,
                &probe,
                enc,
                use_h265,
                use_hw,
                downscale_to_1080,
                crf,
            );

            let mut cmd = Command::new(ffmpeg_bin);
            cmd.args(&args)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            #[cfg(target_os = "windows")]
            cmd.creation_flags(CREATE_NO_WINDOW);

            let mut child = match cmd.spawn() {
                Ok(c) => c,
                Err(e) => {
                    last_err = format!("{enc_key}: baslatilamadi ({e})");
                    continue;
                }
            };

            cancel.active_pid.store(child.id(), Ordering::SeqCst);
            if cancel.cancelled.load(Ordering::SeqCst) {
                cancel.cancel();
                let _ = child.wait();
                cancel.active_pid.store(0, Ordering::SeqCst);
                let _ = fs::remove_file(tmp_out);
                return Err("\u{0130}ptal edildi.".into());
            }

            let stderr_handle = child.stderr.take().map(|mut stderr| {
                std::thread::spawn(move || {
                    let mut ring = Vec::<u8>::with_capacity(8192);
                    let mut chunk = [0u8; 4096];
                    while let Ok(n) = stderr.read(&mut chunk) {
                        if n == 0 {
                            break;
                        }
                        ring.extend_from_slice(&chunk[..n]);
                        if ring.len() > 8192 {
                            let drop_len = ring.len() - 8192;
                            ring.drain(0..drop_len);
                        }
                    }
                    String::from_utf8_lossy(&ring).trim().to_string()
                })
            });

            let started = Instant::now();
            let mut last_emit = Instant::now() - Duration::from_secs(1);
            let mut cur_speed = String::from("-");
            let mut done_sec_latest: Option<f64> = None;

            on_progress(CompressProgress {
                pct: 0.0,
                eta_sec: None,
                speed: cur_speed.clone(),
                encoder: enc_label.to_string(),
                encoder_key: enc_key.to_string(),
                stage: if use_hw {
                    "Donan\u{0131}m h\u{0131}zland\u{0131}rmal\u{0131} s\u{0131}k\u{0131}\u{015f}t\u{0131}r\u{0131}l\u{0131}yor".into()
                } else {
                    "S\u{0131}k\u{0131}\u{015f}t\u{0131}r\u{0131}l\u{0131}yor".into()
                },
            });

            if let Some(stdout) = child.stdout.take() {
                let reader = BufReader::new(stdout);
                for line in reader.lines().map_while(Result::ok) {
                    if cancel.cancelled.load(Ordering::SeqCst) {
                        cancel.cancel();
                        break;
                    }
                    if let Some(val) = line.strip_prefix("speed=") {
                        cur_speed = val.trim().to_string();
                    } else if let Some(us_raw) = line
                        .strip_prefix("out_time_us=")
                        .or_else(|| line.strip_prefix("out_time_ms="))
                    {
                        if let Ok(us) = us_raw.trim().parse::<i64>() {
                            if us >= 0 {
                                done_sec_latest = Some(us as f64 / 1_000_000.0);
                            }
                        }
                    } else if let Some(t_raw) = line.strip_prefix("out_time=") {
                        if let Some(sec) = parse_hms_to_sec(t_raw) {
                            done_sec_latest = Some(sec);
                        }
                    } else if line.starts_with("progress=")
                        && (last_emit.elapsed() >= Duration::from_millis(220)
                            || line.trim() == "progress=end")
                    {
                        last_emit = Instant::now();
                        let (pct, eta_sec) = if let (Some(done_sec), true) =
                            (done_sec_latest, probe.duration_sec > 0.1)
                        {
                            let frac = (done_sec / probe.duration_sec).clamp(0.0, 0.999);
                            let elapsed = started.elapsed().as_secs_f64();
                            let eta = if frac > 0.01 && elapsed > 0.5 {
                                Some(((elapsed * (1.0 - frac)) / frac).round() as u64)
                            } else {
                                None
                            };
                            (frac * 100.0, eta)
                        } else {
                            (0.0, None)
                        };

                        on_progress(CompressProgress {
                            pct,
                            eta_sec,
                            speed: cur_speed.clone(),
                            encoder: enc_label.to_string(),
                            encoder_key: enc_key.to_string(),
                            stage: if use_hw {
                                "Donan\u{0131}m h\u{0131}zland\u{0131}rmal\u{0131} s\u{0131}k\u{0131}\u{015f}t\u{0131}r\u{0131}l\u{0131}yor".into()
                            } else {
                                "S\u{0131}k\u{0131}\u{015f}t\u{0131}r\u{0131}l\u{0131}yor".into()
                            },
                        });
                    }
                }
            }

            let status = child.wait();
            cancel.active_pid.store(0, Ordering::SeqCst);
            let err_tail = stderr_handle
                .and_then(|h| h.join().ok())
                .unwrap_or_default();

            if cancel.cancelled.load(Ordering::SeqCst) {
                let _ = fs::remove_file(tmp_out);
                return Err("\u{0130}ptal edildi.".into());
            }

            match status {
                Ok(s) if s.success() && tmp_out.exists() => {
                    used_encoder = Some(enc);
                    break 'outer;
                }
                Ok(s) => {
                    last_err = format!("{enc_key} (hw={use_hw}) hata {:?}: {err_tail}", s.code());
                }
                Err(e) => {
                    last_err = format!("{enc_key} beklenirken hata: {e}");
                }
            }
        }
    }

    let enc = match used_encoder {
        Some(e) => e,
        None => {
            let _ = fs::remove_file(tmp_out);
            return Err(format!(
                "T\u{00fc}m kodlay\u{0131}c\u{0131}lar ba\u{015f}ar\u{0131}s\u{0131}z: {last_err}"
            ));
        }
    };

    let (enc_key, enc_label) = encoder_key_and_label(enc, use_h265);
    let out_bytes = fs::metadata(tmp_out).map(|m| m.len()).unwrap_or(0);
    if out_bytes == 0 || (probe.file_size_bytes > 0 && out_bytes >= probe.file_size_bytes) {
        let _ = fs::remove_file(tmp_out);
        on_progress(CompressProgress {
            pct: 100.0,
            eta_sec: Some(0),
            speed: "-".into(),
            encoder: enc_label.to_string(),
            encoder_key: enc_key.to_string(),
            stage: "Orijinal dosya korundu".into(),
        });
        return Ok(CompressOutcome {
            used_encoder: enc_label.to_string(),
            used_encoder_key: enc_key.to_string(),
            kept_original: true,
            input_bytes: probe.file_size_bytes,
            output_bytes: probe.file_size_bytes,
            message: "S\u{0131}k\u{0131}\u{015f}t\u{0131}r\u{0131}lm\u{0131}\u{015f} \u{00e7}\u{0131}kt\u{0131} kaynaktan k\u{00fc}\u{00e7}\u{00fc}k olmad\u{0131}\u{011f}\u{0131} i\u{00e7}in orijinal dosya korundu.".into(),
        });
    }

    on_progress(CompressProgress {
        pct: 100.0,
        eta_sec: Some(0),
        speed: "-".into(),
        encoder: enc_label.to_string(),
        encoder_key: enc_key.to_string(),
        stage: "Tamamland\u{0131}".into(),
    });

    Ok(CompressOutcome {
        used_encoder: enc_label.to_string(),
        used_encoder_key: enc_key.to_string(),
        kept_original: false,
        input_bytes: probe.file_size_bytes,
        output_bytes: out_bytes,
        message: "S\u{0131}k\u{0131}\u{015f}t\u{0131}rma tamamland\u{0131}.".into(),
    })
}