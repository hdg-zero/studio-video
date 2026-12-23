//! ffmpeg as a process (ADR 0004): one encoder per chunk fed with raw RGBA frames, then the
//! concatenation of the chunks without re-encoding and the soundtrack mux (the TypeScript
//! studio's `encoder.ts`).
//!
//! Chunks are independent MP4 files encoded with identical settings, so they are joined losslessly
//! (`-c copy`) and reused from the cache across renders.

use std::io::{Read as _, Write as _};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::thread::JoinHandle;

use serde::Serialize;

/// The H.264 encoder (`--codec`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Codec {
    /// libx264 (CPU).
    X264,
    /// VAAPI (Intel, AMD).
    Vaapi,
    /// NVENC (NVIDIA).
    Nvenc,
}

impl Codec {
    /// `--codec x264|vaapi|nvenc`.
    pub fn parse(value: Option<&str>) -> Result<Self, String> {
        match value.unwrap_or("x264") {
            "x264" => Ok(Self::X264),
            "vaapi" => Ok(Self::Vaapi),
            "nvenc" => Ok(Self::Nvenc),
            other => Err(format!("--codec must be one of x264, vaapi, nvenc (got \"{other}\")")),
        }
    }

    /// The name used on the command line.
    pub fn name(self) -> &'static str {
        match self {
            Self::X264 => "x264",
            Self::Vaapi => "vaapi",
            Self::Nvenc => "nvenc",
        }
    }
}

/// How the chunks are encoded. Part of the chunk keys: every field changes the output.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EncodeSettings {
    /// Encoder.
    pub codec: Codec,
    /// Frames per second.
    pub fps: u32,
    /// Constant quality: CRF for x264, QP for VAAPI, CQ for NVENC. Lower is better.
    pub quality: u32,
    /// x264 preset (ultrafast … veryslow).
    pub preset: &'static str,
    /// Frame size (device px).
    pub width: u32,
    /// Frame size (device px).
    pub height: u32,
}

/// BT.709 tagging so players show the colours that were rendered. Since FFmpeg 7.1 the primaries
/// and the transfer curve given here are overridden by the (untagged) frames: the filter chains
/// tag the frames too.
const BT709: [&str; 6] = ["-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709"];
/// RGB to limited-range BT.709 4:2:0, in system memory.
const TO_YUV: &str =
    "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p,setparams=color_primaries=bt709:color_trc=bt709";
/// The same as NV12 on the GPU.
const TO_VAAPI: &str = "scale=out_color_matrix=bt709:out_range=tv,format=nv12,\
     setparams=color_primaries=bt709:color_trc=bt709,hwupload";

/// The ffmpeg arguments of one chunk encoder (`threads`: ffmpeg threads, several encoders run at
/// once; `vaapi_device`: the render node).
pub fn encoder_args(s: &EncodeSettings, threads: usize, vaapi_device: &str, output: &Path) -> Vec<String> {
    let mut args: Vec<String> = ["-hide_banner", "-loglevel", "error", "-y"].map(String::from).to_vec();
    if s.codec == Codec::Vaapi {
        args.extend(["-vaapi_device".into(), vaapi_device.to_owned()]);
    }
    args.extend(
        [
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-s",
            &format!("{}x{}", s.width, s.height),
            "-framerate",
            &s.fps.to_string(),
            "-i",
            "-",
        ]
        .map(String::from),
    );
    let quality = s.quality.to_string();
    let codec: Vec<&str> = match s.codec {
        Codec::X264 => vec!["-vf", TO_YUV, "-c:v", "libx264", "-preset", s.preset, "-crf", &quality, "-tune", "film"],
        Codec::Vaapi => {
            vec!["-vf", TO_VAAPI, "-c:v", "h264_vaapi", "-qp", &quality]
        }
        Codec::Nvenc => {
            vec!["-vf", TO_YUV, "-c:v", "h264_nvenc", "-preset", "p5", "-rc", "vbr", "-cq", &quality, "-b:v", "0"]
        }
    };
    args.extend(codec.into_iter().map(String::from));
    if s.codec == Codec::X264 {
        args.extend(["-threads".into(), threads.to_string()]);
    }
    args.extend(BT709.map(String::from));
    args.push(output.to_string_lossy().into_owned());
    args
}

/// One ffmpeg process fed with frames on its standard input.
pub struct FrameEncoder {
    child: Child,
    stdin: Option<ChildStdin>,
    stderr: Option<JoinHandle<String>>,
}

impl FrameEncoder {
    /// Starts `ffmpeg args`.
    pub fn spawn(args: &[String]) -> Result<Self, String> {
        let mut child = Command::new("ffmpeg")
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("ffmpeg introuvable ({e})"))?;
        let stdin = child.stdin.take();
        let mut pipe = child.stderr.take().expect("piped");
        let stderr = std::thread::spawn(move || {
            let mut s = String::new();
            let _ = pipe.read_to_string(&mut s);
            s
        });
        Ok(Self { child, stdin, stderr: Some(stderr) })
    }

    /// Writes one frame (blocks while ffmpeg is busy: back-pressure).
    pub fn write(&mut self, frame: &[u8]) -> Result<(), String> {
        let Some(stdin) = self.stdin.as_mut() else { return Err("encodeur fermé".into()) };
        if stdin.write_all(frame).is_ok() {
            return Ok(());
        }
        // ffmpeg stopped: its own message says why
        self.stdin = None;
        Err(self.wait().err().unwrap_or_else(|| "ffmpeg s'est arrêté".into()))
    }

    /// Closes the input and waits for the file.
    pub fn finish(mut self) -> Result<(), String> {
        self.stdin = None;
        self.wait()
    }

    fn wait(&mut self) -> Result<(), String> {
        let status = self.child.wait().map_err(|e| format!("ffmpeg: {e}"))?;
        let stderr = self.stderr.take().and_then(|h| h.join().ok()).unwrap_or_default();
        if status.success() {
            Ok(())
        } else {
            Err(format!(
                "ffmpeg failed ({}): {}",
                status.code().map_or("signal".into(), |c| c.to_string()),
                stderr.trim()
            ))
        }
    }

    /// Stops ffmpeg at once.
    pub fn abort(self) {
        drop(self);
    }
}

impl Drop for FrameEncoder {
    fn drop(&mut self) {
        // after `finish` the process is already reaped and this does nothing
        self.stdin = None;
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Runs ffmpeg or ffprobe to completion; returns its standard output.
pub fn run(program: &str, args: &[String]) -> Result<String, String> {
    let out = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("{program} introuvable ({e})"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(format!("{program} a échoué ({}) : {}", out.status, String::from_utf8_lossy(&out.stderr).trim()))
    }
}

/// A section of a soundtrack file.
#[derive(Debug, Clone)]
pub struct AudioSlice<'a> {
    /// The file.
    pub file: &'a Path,
    /// Start (s).
    pub offset: f64,
    /// Length (s).
    pub duration: f64,
}

/// A subtitle track to mux: a SubRip file and the ISO 639-2 code of its language, if known.
#[derive(Debug, Clone)]
pub struct SubtitleTrack<'a> {
    /// The `.srt` file.
    pub file: &'a Path,
    /// `fra`, `eng`…
    pub language: Option<&'static str>,
}

/// The ISO 639-2 code of a BCP 47 tag's language (`fr-CA` → `fra`), for the common ones.
pub fn iso639_2(tag: &str) -> Option<&'static str> {
    let lang = tag.split(['-', '_']).next()?.to_ascii_lowercase();
    Some(match lang.as_str() {
        "fr" => "fra",
        "en" => "eng",
        "es" => "spa",
        "de" => "deu",
        "it" => "ita",
        "pt" => "por",
        "nl" => "nld",
        "ca" => "cat",
        "oc" => "oci",
        "br" => "bre",
        "eu" => "eus",
        "ar" => "ara",
        "zh" => "zho",
        "ja" => "jpn",
        "ru" => "rus",
        _ => return None,
    })
}

/// The arguments of [`concat_and_mux`]; the container follows `output`'s extension (`.mkv`:
/// Matroska, else MP4).
pub fn mux_args(
    list_file: &Path,
    audio: Option<&AudioSlice<'_>>,
    subtitles: Option<&SubtitleTrack<'_>>,
    output: &Path,
) -> Vec<String> {
    let s = |x: &str| x.to_owned();
    let mkv = output.extension().is_some_and(|e| e.eq_ignore_ascii_case("mkv"));
    let mut args: Vec<String> =
        ["-hide_banner", "-loglevel", "error", "-y", "-f", "concat", "-safe", "0", "-i"].map(String::from).to_vec();
    args.push(list_file.to_string_lossy().into_owned());
    let mut maps = vec![s("-map"), s("0:v")];
    if let Some(a) = audio {
        if a.offset > 0.0 {
            args.extend([s("-ss"), format!("{:.3}", a.offset), s("-t"), format!("{:.3}", a.duration)]);
        }
        args.extend([s("-i"), a.file.to_string_lossy().into_owned()]);
        maps.extend([s("-map"), s("1:a")]);
    }
    if let Some(t) = subtitles {
        args.extend([s("-i"), t.file.to_string_lossy().into_owned()]);
        let index = if audio.is_some() { 2 } else { 1 };
        maps.extend([s("-map"), format!("{index}:s")]);
    }
    args.extend(maps);
    args.extend([s("-c:v"), s("copy")]);
    if audio.is_some() {
        args.extend(["-c:a", "aac", "-b:a", "192k", "-shortest"].map(String::from));
    }
    if let Some(t) = subtitles {
        // Matroska keeps SubRip as is; MP4 players read mov_text
        args.extend([s("-c:s"), s(if mkv { "srt" } else { "mov_text" })]);
        if let Some(l) = t.language {
            args.extend([s("-metadata:s:s:0"), format!("language={l}")]);
        }
    }
    if !mkv {
        args.extend([s("-movflags"), s("+faststart")]);
    }
    args.push(output.to_string_lossy().into_owned());
    args
}

/// Joins chunks without re-encoding and muxes the soundtrack (AAC 192k) and the subtitle track,
/// if there are.
pub fn concat_and_mux(
    list_file: &Path,
    audio: Option<&AudioSlice<'_>>,
    subtitles: Option<&SubtitleTrack<'_>>,
    output: &Path,
) -> Result<(), String> {
    run("ffmpeg", &mux_args(list_file, audio, subtitles, output)).map(|_| ())
}

/// What `ffprobe` says of a video.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProbeInfo {
    /// Seconds.
    pub duration: f64,
    /// Bytes.
    pub size: u64,
    /// Video width.
    pub width: u32,
    /// Video height.
    pub height: u32,
    /// An audio stream.
    #[serde(rename = "hasAudio")]
    pub has_audio: bool,
}

/// Probes `file`.
pub fn probe(file: &Path) -> Result<ProbeInfo, String> {
    let out = run(
        "ffprobe",
        &[
            "-v".into(),
            "error".into(),
            "-show_entries".into(),
            "stream=codec_type,width,height:format=duration,size".into(),
            "-of".into(),
            "json".into(),
            file.to_string_lossy().into_owned(),
        ],
    )?;
    let j: serde_json::Value = serde_json::from_str(&out).map_err(|e| format!("ffprobe: {e}"))?;
    let streams = j["streams"].as_array().cloned().unwrap_or_default();
    let video = streams.iter().find(|s| s["codec_type"] == "video");
    let number = |v: &serde_json::Value| v.as_str().and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
    Ok(ProbeInfo {
        duration: number(&j["format"]["duration"]),
        size: number(&j["format"]["size"]) as u64,
        width: video.and_then(|v| v["width"].as_u64()).unwrap_or(0) as u32,
        height: video.and_then(|v| v["height"].as_u64()).unwrap_or(0) as u32,
        has_audio: streams.iter().any(|s| s["codec_type"] == "audio"),
    })
}

/// The H.264 encoders this ffmpeg offers.
pub fn available_encoders() -> Result<Vec<Codec>, String> {
    let out = run("ffmpeg", &["-hide_banner".into(), "-encoders".into()])?;
    let has = |name: &str| out.split_whitespace().any(|w| w == name);
    Ok([("libx264", Codec::X264), ("h264_vaapi", Codec::Vaapi), ("h264_nvenc", Codec::Nvenc)]
        .into_iter()
        .filter(|(n, _)| has(n))
        .map(|(_, c)| c)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mux_arguments() {
        let audio = AudioSlice { file: Path::new("mix.wav"), offset: 0.0, duration: 10.0 };
        let track = SubtitleTrack { file: Path::new("t.srt"), language: iso639_2("fr-FR") };
        // without subtitles: the same command as before
        assert_eq!(
            mux_args(Path::new("l.txt"), Some(&audio), None, Path::new("o.mp4")).join(" "),
            "-hide_banner -loglevel error -y -f concat -safe 0 -i l.txt -i mix.wav -map 0:v -map 1:a -c:v copy \
             -c:a aac -b:a 192k -shortest -movflags +faststart o.mp4"
        );
        assert_eq!(
            mux_args(Path::new("l.txt"), Some(&audio), Some(&track), Path::new("o.mkv")).join(" "),
            "-hide_banner -loglevel error -y -f concat -safe 0 -i l.txt -i mix.wav -i t.srt -map 0:v -map 1:a \
             -map 2:s -c:v copy -c:a aac -b:a 192k -shortest -c:s srt -metadata:s:s:0 language=fra o.mkv"
        );
        assert!(mux_args(Path::new("l"), None, Some(&track), Path::new("o.mp4")).join(" ").contains("-map 1:s"));
        assert_eq!(iso639_2("xx"), None);
    }

    #[test]
    fn subtitle_tracks_in_mp4_and_mkv() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let chunk = dir.join("c.mp4");
        let make =
            ["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc=size=64x64:rate=10:duration=1"]
                .map(String::from)
                .into_iter()
                .chain(["-pix_fmt", "yuv420p", "-c:v", "libx264"].map(String::from))
                .chain([chunk.to_string_lossy().into_owned()])
                .collect::<Vec<_>>();
        run("ffmpeg", &make).unwrap();
        let list = dir.join("l.txt");
        std::fs::write(&list, format!("file '{}'", chunk.display())).unwrap();
        let srt = dir.join("t.srt");
        std::fs::write(&srt, "1\n00:00:00,000 --> 00:00:00,800\nBonjour.\n\n").unwrap();
        let track = SubtitleTrack { file: &srt, language: Some("fra") };
        for (name, codec) in [("o.mp4", "mov_text"), ("o.mkv", "subrip")] {
            let out = dir.join(name);
            concat_and_mux(&list, None, Some(&track), &out).unwrap();
            let probe = run(
                "ffprobe",
                &[
                    "-v",
                    "error",
                    "-select_streams",
                    "s",
                    "-show_entries",
                    "stream=codec_name:stream_tags=language",
                    "-of",
                    "csv=p=0",
                ]
                .map(String::from)
                .into_iter()
                .chain([out.to_string_lossy().into_owned()])
                .collect::<Vec<_>>(),
            )
            .unwrap();
            assert_eq!(probe.trim(), format!("{codec},fra"), "{name}");
        }
    }

    #[test]
    fn x264_arguments() {
        let s =
            EncodeSettings { codec: Codec::X264, fps: 30, quality: 16, preset: "medium", width: 1920, height: 1080 };
        let args = encoder_args(&s, 4, "/dev/dri/renderD128", Path::new("out.mp4")).join(" ");
        assert_eq!(
            args,
            "-hide_banner -loglevel error -y -f rawvideo -pix_fmt rgba -s 1920x1080 -framerate 30 -i - \
             -vf scale=out_color_matrix=bt709:out_range=tv,format=yuv420p,setparams=color_primaries=bt709:color_trc=bt709 \
             -c:v libx264 -preset medium -crf 16 \
             -tune film -threads 4 -color_primaries bt709 -color_trc bt709 -colorspace bt709 out.mp4"
        );
        let v = encoder_args(&EncodeSettings { codec: Codec::Vaapi, ..s }, 4, "/dev/dri/renderD129", Path::new("o"));
        assert_eq!(&v[4..6], ["-vaapi_device", "/dev/dri/renderD129"]);
        assert!(v.contains(
            &"scale=out_color_matrix=bt709:out_range=tv,format=nv12,setparams=color_primaries=bt709:color_trc=bt709,hwupload"
                .to_owned()
        ));
        assert!(Codec::parse(Some("h265")).is_err());
    }
}
