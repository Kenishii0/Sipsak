use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(dead_code)]
pub enum VideoEncoder {
    Nvenc,
    Amf,
    Qsv,
    Libx264,
}

#[allow(dead_code)]
impl VideoEncoder {
    pub fn ffmpeg_name(self) -> &'static str {
        match self {
            VideoEncoder::Nvenc => "h264_nvenc",
            VideoEncoder::Amf => "h264_amf",
            VideoEncoder::Qsv => "h264_qsv",
            VideoEncoder::Libx264 => "libx264",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            VideoEncoder::Nvenc => "NVIDIA NVENC (h264_nvenc)",
            VideoEncoder::Amf => "AMD AMF (h264_amf)",
            VideoEncoder::Qsv => "Intel QSV (h264_qsv)",
            VideoEncoder::Libx264 => "CPU (libx264)",
        }
    }

    pub fn from_ffmpeg_name(name: &str) -> Self {
        match name.trim() {
            "h264_nvenc" | "hevc_nvenc" => VideoEncoder::Nvenc,
            "h264_amf" | "hevc_amf" => VideoEncoder::Amf,
            "h264_qsv" | "hevc_qsv" => VideoEncoder::Qsv,
            _ => VideoEncoder::Libx264,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EncoderProbeResult {
    pub preferred: String,
    pub working_encoders: Vec<String>,
    pub ffmpeg_path: String,
    pub ffmpeg_size: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct HwDecodeSupport {
    pub h264: bool,
    pub vp9: bool,
    pub av1: bool,
}

#[derive(Debug, Clone)]
struct HardwareInfo {
    gpu: String,
    encoder: String,
    hwaccel: Option<String>,
    tier: &'static str,
    has_hw_encoder: bool,
    hw_decode: HwDecodeSupport,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HardwareProfile {
    pub gpu: String,
    pub encoder: String,
    pub hwaccel: Option<String>,
    pub tier: String,
    pub has_hw_encoder: bool,
    pub hw_decode: HwDecodeSupport,
    pub has_external_player: bool,
    pub missing_codecs: Vec<String>,
}

static HW_INFO: OnceLock<HardwareInfo> = OnceLock::new();
static ENCODER_PROBE_CACHE: OnceLock<Mutex<Option<EncoderProbeResult>>> = OnceLock::new();

#[allow(dead_code)]
impl HardwareProfile {
    pub fn can_hw_decode(&self, codec: &str) -> bool {
        let c = codec.to_ascii_lowercase();
        if c.starts_with("avc") || c.starts_with("h264") {
            self.hw_decode.h264
        } else if c.starts_with("vp9") || c.starts_with("vp09") {
            self.hw_decode.vp9
        } else if c.starts_with("av01") || c.starts_with("av1") {
            self.hw_decode.av1
        } else {
            false
        }
    }

    pub fn ffmpeg_h264_args(&self, input_codec: &str, cq_or_crf: u8) -> (Vec<String>, Vec<String>) {
        let q = cq_or_crf.clamp(1, 51).to_string();
        let can_hw_dec = self.can_hw_decode(input_codec);

        match self.encoder.as_str() {
            "h264_nvenc" => {
                let in_args = if can_hw_dec {
                    vec!["-hwaccel", "cuda", "-hwaccel_output_format", "cuda"]
                        .into_iter()
                        .map(String::from)
                        .collect()
                } else {
                    Vec::new()
                };
                let out_args = vec![
                    "-c:v".into(),
                    "h264_nvenc".into(),
                    "-preset".into(),
                    "p2".into(),
                    "-rc".into(),
                    "vbr".into(),
                    "-cq".into(),
                    q,
                    "-b:v".into(),
                    "0".into(),
                    "-c:a".into(),
                    "copy".into(),
                ];
                (in_args, out_args)
            }
            "h264_amf" => {
                let in_args = if can_hw_dec {
                    vec!["-hwaccel".into(), "d3d11va".into()]
                } else {
                    Vec::new()
                };
                let out_args = vec![
                    "-c:v".into(),
                    "h264_amf".into(),
                    "-quality".into(),
                    "speed".into(),
                    "-rc".into(),
                    "cqp".into(),
                    "-qp_i".into(),
                    q.clone(),
                    "-qp_p".into(),
                    q,
                    "-c:a".into(),
                    "copy".into(),
                ];
                (in_args, out_args)
            }
            "h264_qsv" => {
                let in_args = if can_hw_dec {
                    vec!["-hwaccel".into(), "qsv".into()]
                } else {
                    Vec::new()
                };
                let out_args = vec![
                    "-c:v".into(),
                    "h264_qsv".into(),
                    "-preset".into(),
                    "veryfast".into(),
                    "-global_quality".into(),
                    q,
                    "-c:a".into(),
                    "copy".into(),
                ];
                (in_args, out_args)
            }
            _ => (
                Vec::new(),
                vec![
                    "-c:v".into(),
                    "libx264".into(),
                    "-preset".into(),
                    "veryfast".into(),
                    "-crf".into(),
                    q,
                    "-pix_fmt".into(),
                    "yuv420p".into(),
                    "-c:a".into(),
                    "copy".into(),
                ],
            ),
        }
    }
}

fn encoder_probe_cache_path() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let base = std::env::var_os("LOCALAPPDATA")
            .or_else(|| std::env::var_os("APPDATA"))?;
        return Some(PathBuf::from(base).join("Sipsak").join("encoder_probe.json"));
    }
    #[cfg(not(target_os = "windows"))]
    {
        let home = std::env::var_os("HOME")?;
        Some(PathBuf::from(home).join(".config").join("sipsak").join("encoder_probe.json"))
    }
}

fn read_probe_disk_cache(ffmpeg_path: &Path, ffmpeg_size: u64) -> Option<EncoderProbeResult> {
    let p = encoder_probe_cache_path()?;
    let raw = fs::read_to_string(p).ok()?;
    let parsed: EncoderProbeResult = serde_json::from_str(&raw).ok()?;
    if parsed.ffmpeg_path != ffmpeg_path.to_string_lossy() || parsed.ffmpeg_size != ffmpeg_size {
        return None;
    }
    if parsed.working_encoders.is_empty() {
        return None;
    }
    Some(parsed)
}

fn write_probe_disk_cache(res: &EncoderProbeResult) {
    if let Some(p) = encoder_probe_cache_path() {
        if let Some(parent) = p.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(res) {
            let _ = fs::write(p, json);
        }
    }
}

fn run_status_with_timeout(cmd: &mut Command, timeout: Duration) -> bool {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let Ok(mut child) = cmd.spawn() else {
        return false;
    };

    let start = Instant::now();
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

fn test_encoder_1s(ffmpeg_path: &Path, enc: VideoEncoder) -> bool {
    let mut cmd = Command::new(ffmpeg_path);
    let pix = if enc == VideoEncoder::Libx264 { "yuv420p" } else { "nv12" };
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
        pix,
    ]);

    match enc {
        VideoEncoder::Nvenc => {
            cmd.args([
                "-c:v", "h264_nvenc", "-preset", "p2", "-rc", "vbr", "-cq", "27", "-b:v", "0",
            ]);
        }
        VideoEncoder::Amf => {
            cmd.args([
                "-c:v", "h264_amf", "-quality", "speed", "-rc", "cqp", "-qp_i", "27", "-qp_p", "27",
            ]);
        }
        VideoEncoder::Qsv => {
            cmd.args([
                "-c:v", "h264_qsv", "-preset", "veryfast", "-global_quality", "27",
            ]);
        }
        VideoEncoder::Libx264 => {
            cmd.args([
                "-c:v", "libx264", "-preset", "veryfast", "-crf", "27",
            ]);
        }
    }

    cmd.args(["-f", "null", "-"]);
    run_status_with_timeout(&mut cmd, Duration::from_secs(8))
}

pub fn probe_working_encoders(ffmpeg_path: &Path, force_retest: bool) -> EncoderProbeResult {
    let lock = ENCODER_PROBE_CACHE.get_or_init(|| Mutex::new(None));
    let ff_size = fs::metadata(ffmpeg_path).map(|m| m.len()).unwrap_or(0);
    let ff_str = ffmpeg_path.to_string_lossy().to_string();

    if !force_retest {
        if let Ok(guard) = lock.lock() {
            if let Some(ref mem) = *guard {
                if mem.ffmpeg_path == ff_str && mem.ffmpeg_size == ff_size {
                    return mem.clone();
                }
            }
        }
        if let Some(disk) = read_probe_disk_cache(ffmpeg_path, ff_size) {
            if let Ok(mut guard) = lock.lock() {
                *guard = Some(disk.clone());
            }
            return disk;
        }
    }

    let mut working: Vec<String> = Vec::new();
    for enc in [VideoEncoder::Nvenc, VideoEncoder::Amf, VideoEncoder::Qsv] {
        if test_encoder_1s(ffmpeg_path, enc) {
            working.push(enc.ffmpeg_name().to_string());
        }
    }
    working.push(VideoEncoder::Libx264.ffmpeg_name().to_string());

    let result = EncoderProbeResult {
        preferred: working[0].clone(),
        working_encoders: working,
        ffmpeg_path: ff_str,
        ffmpeg_size: ff_size,
    };

    write_probe_disk_cache(&result);
    if let Ok(mut guard) = lock.lock() {
        *guard = Some(result.clone());
    }
    result
}

pub fn get_working_encoder_chain(ffmpeg_path: &Path) -> Vec<VideoEncoder> {
    let probe = probe_working_encoders(ffmpeg_path, false);
    let mut chain: Vec<VideoEncoder> = probe
        .working_encoders
        .iter()
        .map(|s| VideoEncoder::from_ffmpeg_name(s))
        .collect();
    if !chain.contains(&VideoEncoder::Libx264) {
        chain.push(VideoEncoder::Libx264);
    }
    chain
}

pub fn build_hardware_profile(ffmpeg_path: &Path, missing_codecs: Vec<String>) -> HardwareProfile {
    let info = HW_INFO.get_or_init(|| probe_hw_info(ffmpeg_path));
    HardwareProfile {
        gpu: info.gpu.clone(),
        encoder: info.encoder.clone(),
        hwaccel: info.hwaccel.clone(),
        tier: info.tier.to_string(),
        has_hw_encoder: info.has_hw_encoder,
        hw_decode: info.hw_decode.clone(),
        has_external_player: detect_external_player(),
        missing_codecs,
    }
}

fn probe_hw_info(ffmpeg_path: &Path) -> HardwareInfo {
    let gpus = detect_gpus();
    let gpu = gpus
        .iter()
        .max_by_key(|name| gpu_priority(name))
        .cloned()
        .unwrap_or_else(|| "Unknown GPU".to_string());

    let (mut tier, hw_decode) = classify_gpu(&gpu);
    let probe = probe_working_encoders(ffmpeg_path, false);
    let encoder = probe.preferred;
    let has_hw_encoder = matches!(encoder.as_str(), "h264_nvenc" | "h264_amf" | "h264_qsv");
    if !has_hw_encoder {
        tier = "cpu";
    }

    let hwaccel = match encoder.as_str() {
        "h264_nvenc" => Some("cuda".to_string()),
        "h264_amf" => Some("d3d11va".to_string()),
        "h264_qsv" => Some("qsv".to_string()),
        _ => None,
    };

    HardwareInfo {
        gpu,
        encoder,
        hwaccel,
        tier,
        has_hw_encoder,
        hw_decode,
    }
}

fn detect_gpus() -> Vec<String> {
    #[cfg(not(target_os = "windows"))]
    {
        return Vec::new();
    }

    #[cfg(target_os = "windows")]
    {
        let mut cmd = Command::new("powershell");
        cmd.args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            "[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); Get-CimInstance Win32_VideoController | Where-Object { $_.Name } | ForEach-Object { $_.Name }",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);

        let Ok(output) = cmd.output() else {
            return Vec::new();
        };
        if !output.status.success() {
            return Vec::new();
        }

        let ignored = [
            "microsoft basic",
            "parsec",
            "virtual display",
            "indirect display",
            "iddsample",
            "spacedesk",
            "citrix",
            "rdp",
            "meta virtual",
            "mirage",
        ];

        String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .filter(|line| {
                let lower = line.to_ascii_lowercase();
                !ignored.iter().any(|bad| lower.contains(bad))
            })
            .map(ToOwned::to_owned)
            .collect()
    }
}

fn extract_model_number(text: &str, prefix: &str) -> Option<u32> {
    let mut offset = 0;
    while let Some(rel) = text[offset..].find(prefix) {
        let idx = offset + rel;
        let prev_ok = idx == 0 || !text[..idx].ends_with(|c: char| c.is_ascii_alphanumeric());
        let after = &text[idx + prefix.len()..];
        let next_ok = after
            .chars()
            .next()
            .map(|c| c.is_ascii_whitespace() || c.is_ascii_digit() || c == '-')
            .unwrap_or(false);

        if prev_ok && next_ok {
            let digits: String = after
                .chars()
                .skip_while(|c| c.is_ascii_whitespace() || *c == '-')
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if let Ok(num) = digits.parse::<u32>() {
                return Some(num);
            }
        }
        offset = idx + prefix.len();
    }
    None
}

fn gpu_priority(name: &str) -> u8 {
    let l = name.to_ascii_lowercase();
    if l.contains("nvidia") {
        if l.contains("rtx") || l.contains("gtx") || l.contains("quadro") || l.contains("tesla") {
            return 4;
        }
        return 3;
    }
    if (l.contains("amd") || l.contains("radeon")) && extract_model_number(&l, "rx").is_some() {
        return 4;
    }
    if l.contains("intel") && l.contains("arc") {
        return 4;
    }
    if l.contains("amd") || l.contains("radeon") {
        return 2;
    }
    if l.contains("intel") {
        return 1;
    }
    0
}

fn classify_gpu(name: &str) -> (&'static str, HwDecodeSupport) {
    let l = name.to_ascii_lowercase();

    if l.contains("nvidia") || l.contains("geforce") {
        if let Some(n) = extract_model_number(&l, "rtx") {
            if n >= 3000 {
                return ("modern", HwDecodeSupport { h264: true, vp9: true, av1: true });
            }
            return ("mid", HwDecodeSupport { h264: true, vp9: true, av1: false });
        }
        if let Some(n) = extract_model_number(&l, "gtx") {
            if n >= 1000 || matches!(n, 950 | 960) {
                return ("mid", HwDecodeSupport { h264: true, vp9: true, av1: false });
            }
            return ("legacy", HwDecodeSupport { h264: true, vp9: false, av1: false });
        }
        if extract_model_number(&l, "gt") == Some(1030) {
            return ("mid", HwDecodeSupport { h264: true, vp9: true, av1: false });
        }
        return ("legacy", HwDecodeSupport { h264: true, vp9: false, av1: false });
    }

    if l.contains("amd") || l.contains("radeon") {
        if let Some(n) = extract_model_number(&l, "rx") {
            if matches!(n, 6400 | 6500) {
                return ("mid", HwDecodeSupport { h264: true, vp9: true, av1: false });
            }
            if n >= 6000 {
                return ("modern", HwDecodeSupport { h264: true, vp9: true, av1: true });
            }
            if n >= 5000 {
                return ("mid", HwDecodeSupport { h264: true, vp9: true, av1: false });
            }
            return ("legacy", HwDecodeSupport { h264: true, vp9: false, av1: false });
        }
        if ["660m", "680m", "740m", "760m", "780m", "880m", "890m"]
            .iter()
            .any(|m| l.contains(m))
        {
            return ("modern", HwDecodeSupport { h264: true, vp9: true, av1: true });
        }
        if l.contains("vega") {
            return ("mid", HwDecodeSupport { h264: true, vp9: true, av1: false });
        }
        return ("legacy", HwDecodeSupport { h264: true, vp9: false, av1: false });
    }

    if l.contains("intel") {
        if l.contains("arc") || l.contains("iris xe") {
            return ("modern", HwDecodeSupport { h264: true, vp9: true, av1: true });
        }
        if let Some(n) = extract_model_number(&l, "uhd graphics") {
            if n >= 700 {
                return ("modern", HwDecodeSupport { h264: true, vp9: true, av1: true });
            }
            return ("mid", HwDecodeSupport { h264: true, vp9: true, av1: false });
        }
        if let Some(n) = extract_model_number(&l, "hd graphics") {
            if (600..1000).contains(&n) {
                return ("mid", HwDecodeSupport { h264: true, vp9: true, av1: false });
            }
            return ("legacy", HwDecodeSupport { h264: true, vp9: false, av1: false });
        }
        return ("mid", HwDecodeSupport { h264: true, vp9: true, av1: false });
    }

    ("cpu", HwDecodeSupport { h264: false, vp9: false, av1: false })
}

fn detect_external_player() -> bool {
    let paths = [
        r"C:\Program Files\VideoLAN\VLC\vlc.exe",
        r"C:\Program Files (x86)\VideoLAN\VLC\vlc.exe",
        r"C:\Program Files\MPC-HC\mpc-hc64.exe",
        r"C:\Program Files (x86)\MPC-HC\mpc-hc.exe",
        r"C:\Program Files\DAUM\PotPlayer\PotPlayerMini64.exe",
        r"C:\Program Files (x86)\DAUM\PotPlayer\PotPlayerMini.exe",
        r"C:\Program Files\mpv\mpv.exe",
    ];
    if paths.iter().any(|p| Path::new(p).exists()) {
        return true;
    }

    for bin in ["mpv", "vlc"] {
        let mut cmd = Command::new("where");
        cmd.arg(bin);
        if run_status_with_timeout(&mut cmd, Duration::from_secs(2)) {
            return true;
        }
    }
    false
}