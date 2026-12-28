use std::ffi::OsStr;
use std::process::{Command, Stdio};
use std::sync::OnceLock;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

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
}

static DETECTED_H264: OnceLock<GpuBackend> = OnceLock::new();
static DETECTED_HEVC: OnceLock<GpuBackend> = OnceLock::new();

fn encoder_works(ffmpeg_path: &OsStr, encoder: &str) -> bool {
    let mut cmd = Command::new(ffmpeg_path);
    cmd.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-f",
        "lavfi",
        "-i",
        "color=c=black:s=256x256:d=0.1",
        "-frames:v",
        "1",
        "-c:v",
        encoder,
        "-f",
        "null",
        "-",
    ])
    .stdout(Stdio::null())
    .stderr(Stdio::null());

    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    cmd.status().map(|s| s.success()).unwrap_or(false)
}

/// FFmpeg yolu hazir olduktan sonra cagir; sonucu H.264/HEVC icin bir kez onbellege alir.
pub fn detect_gpu_backend<P: AsRef<OsStr>>(ffmpeg_path: P, is_hevc: bool) -> GpuBackend {
    let cache = if is_hevc {
        &DETECTED_HEVC
    } else {
        &DETECTED_H264
    };

    let ff = ffmpeg_path.as_ref();
    *cache.get_or_init(|| {
        let candidates = if is_hevc {
            [
                ("hevc_nvenc", GpuBackend::Nvenc),
                ("hevc_amf", GpuBackend::Amf),
                ("hevc_qsv", GpuBackend::Qsv),
            ]
        } else {
            [
                ("h264_nvenc", GpuBackend::Nvenc),
                ("h264_amf", GpuBackend::Amf),
                ("h264_qsv", GpuBackend::Qsv),
            ]
        };

        for (enc, backend) in candidates {
            if encoder_works(ff, enc) {
                return backend;
            }
        }
        GpuBackend::Cpu
    })
}

/// Kalite modu icin target_kbps: None, hedef boyut/bitrate modu icin Some(kbps) ver.
pub fn build_video_encoder_args(
    backend: GpuBackend,
    is_hevc: bool,
    crf: u8,
    target_kbps: Option<u32>,
) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    let push = |v: &mut Vec<String>, items: &[&str]| {
        v.extend(items.iter().map(|s| (*s).to_string()));
    };

    match (backend, is_hevc) {
        (GpuBackend::Nvenc, hevc) => {
            let codec = if hevc { "hevc_nvenc" } else { "h264_nvenc" };
            push(
                &mut args,
                &["-c:v", codec, "-preset", "p5", "-tune", "hq", "-rc", "vbr"],
            );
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
                let cq = crf.saturating_add(2).min(51);
                args.extend(["-cq".into(), cq.to_string(), "-b:v".into(), "0".into()]);
            }
            push(&mut args, &["-pix_fmt", "yuv420p"]);
        }
        (GpuBackend::Amf, hevc) => {
            let codec = if hevc { "hevc_amf" } else { "h264_amf" };
            push(&mut args, &["-c:v", codec, "-quality", "balanced"]);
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
                let qp = crf.saturating_add(2).min(51);
                args.extend([
                    "-rc".into(),
                    "cqp".into(),
                    "-qp_i".into(),
                    qp.to_string(),
                    "-qp_p".into(),
                    qp.to_string(),
                ]);
            }
            push(&mut args, &["-pix_fmt", "yuv420p"]);
        }
        (GpuBackend::Qsv, hevc) => {
            let codec = if hevc { "hevc_qsv" } else { "h264_qsv" };
            push(&mut args, &["-c:v", codec, "-preset", "medium"]);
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
                let gq = crf.saturating_add(2).min(51);
                args.extend(["-global_quality".into(), gq.to_string()]);
            }
        }
        (GpuBackend::Cpu, hevc) => {
            let codec = if hevc { "libx265" } else { "libx264" };
            push(&mut args, &["-c:v", codec, "-preset", "medium"]);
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
                args.extend(["-crf".into(), crf.to_string()]);
            }
            push(&mut args, &["-pix_fmt", "yuv420p"]);
        }
    }

    if is_hevc {
        push(&mut args, &["-tag:v", "hvc1"]);
    }

    args
}