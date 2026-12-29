use serde::Serialize;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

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
    tier: &'static str, // "modern" | "mid" | "legacy" | "cpu"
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

#[allow(dead_code)]
impl HardwareProfile {
    /// Giriş codec'i donanım üzerinden çözülebiliyor mu?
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

    /// FFmpeg argümanlarını (input_args, output_args) olarak döndürür.
    /// input_args mutlaka `-i <dosya>` öncesine, output_args sonrasına eklenir.
    /// Not: 10-bit (p010le) kaynaklarda veya CPU filtresi (scale/crop) kullanırken
    /// `-hwaccel_output_format cuda` kısmını atlamak veya `scale_cuda=format=nv12` gerekir.
    pub fn ffmpeg_h264_args(&self, input_codec: &str, cq_or_crf: u8) -> (Vec<String>, Vec<String>) {
        let q = cq_or_crf.to_string();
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
                    "p4".into(), // maksimum hız için "p1" veya "p2"
                    "-multipass".into(),
                    "disabled".into(),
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
            "h264_mf" => (
                Vec::new(),
                vec!["-c:v".into(), "h264_mf".into(), "-c:a".into(), "copy".into()],
            ),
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

/// Dışarıdan çağrılan ana fonksiyon. İlk çağrıda donanımı ölçüp cache'ler.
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
    let encoder = detect_h264_encoder(ffmpeg_path, &gpus);

    // Not: h264_mf donanım sürücüsü yoksa yazılımsal MFT'ye düşebildiği için
    // burada yalnızca kesin donanım kodlayıcıları true sayılır.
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
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

fn test_encoder(ffmpeg_path: &Path, encoder: &str, pix_fmt: &str) -> bool {
    let mut cmd = Command::new(ffmpeg_path);
    cmd.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-f",
        "lavfi",
        "-i",
        // 256x256: NVENC/AMF/QSV minimum çözünürlük sınırlarını aşmak için güvenli boyut
        "color=c=black:s=256x256:d=0.1",
        "-frames:v",
        "1",
        "-pix_fmt",
        pix_fmt,
        "-c:v",
        encoder,
        "-f",
        "null",
        "-",
    ]);
    run_status_with_timeout(&mut cmd, Duration::from_secs(5))
}

fn detect_h264_encoder(ffmpeg_path: &Path, gpus: &[String]) -> String {
    let joined = gpus.join(" ").to_ascii_lowercase();
    let mut candidates: Vec<(&str, &str)> = Vec::new();

    if joined.contains("nvidia") || joined.contains("geforce") || joined.contains("quadro") {
        candidates.push(("h264_nvenc", "nv12"));
    }
    if joined.contains("amd") || joined.contains("radeon") {
        candidates.push(("h264_amf", "nv12"));
    }
    if joined.contains("intel") {
        candidates.push(("h264_qsv", "nv12"));
    }

    // GPU adı alınamadıysa üç donanım kodlayıcısını da sırayla dene
    if candidates.is_empty() {
        candidates.extend([
            ("h264_nvenc", "nv12"),
            ("h264_amf", "nv12"),
            ("h264_qsv", "nv12"),
        ]);
    }

    candidates.push(("h264_mf", "nv12"));

    for (enc, pix_fmt) in candidates {
        if test_encoder(ffmpeg_path, enc, pix_fmt) {
            return enc.to_string();
        }
    }

    "libx264".to_string()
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

    // NVIDIA
    if l.contains("nvidia") || l.contains("geforce") {
        if let Some(n) = extract_model_number(&l, "rtx") {
            if n >= 3000 {
                return ("modern", HwDecodeSupport { h264: true, vp9: true, av1: true });
            }
            return ("mid", HwDecodeSupport { h264: true, vp9: true, av1: false });
        }
        if let Some(n) = extract_model_number(&l, "gtx") {
            // GTX 16xx, GTX 10xx ve GTX 950/960 (GM206): VP9 var, AV1 yok
            if n >= 1000 || matches!(n, 950 | 960) {
                return ("mid", HwDecodeSupport { h264: true, vp9: true, av1: false });
            }
            // GTX 750 Ti, GTX 970/980 vb.
            return ("legacy", HwDecodeSupport { h264: true, vp9: false, av1: false });
        }
        if extract_model_number(&l, "gt") == Some(1030) {
            return ("mid", HwDecodeSupport { h264: true, vp9: true, av1: false });
        }
        return ("legacy", HwDecodeSupport { h264: true, vp9: false, av1: false });
    }

    // AMD
    if l.contains("amd") || l.contains("radeon") {
        if let Some(n) = extract_model_number(&l, "rx") {
            // RX 6400 / 6500 XT: VCN kırpılmış, AV1 decode yok
            if matches!(n, 6400 | 6500) {
                return ("mid", HwDecodeSupport { h264: true, vp9: true, av1: false });
            }
            if n >= 6000 {
                return ("modern", HwDecodeSupport { h264: true, vp9: true, av1: true });
            }
            if n >= 5000 {
                return ("mid", HwDecodeSupport { h264: true, vp9: true, av1: false });
            }
            // RX 400 / RX 500 (ör. RX 580)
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

    // Intel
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