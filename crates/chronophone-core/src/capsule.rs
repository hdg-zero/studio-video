//! `capsule.json`: the single source of truth for one video.
//!
//! The schema below is a line-by-line transcription of the zod schema of the TypeScript studio;
//! [`parse_capsule`] gives the same normalised capsule and the same error text.

use crate::schema::{
    Ctx, Field, PathSeg, Pattern, Schema, StrCheck, array, block, def, excl, incl, integer, number, opt, req, string,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::LazyLock;

/// Moods, in the order the documentation and the JSON Schema list them.
pub const MOODS: &[&str] =
    &["intro", "calm", "pulse", "build", "explosion", "suspense", "bright", "dark", "minimal", "finale"];

/// Camera motions of an image shot.
pub const MOTIONS: &[&str] = &["zoom-in", "zoom-out", "pan-left", "pan-right", "pan-up", "pan-down", "still"];

/// Segment id reserved for the silent credits segment appended by the timeline.
pub const CREDITS_ID: &str = "credits";

/// Default text-to-speech model.
pub const DEFAULT_TTS_MODEL: &str = "fish-audio/s2.1-pro-free:free";

fn is_hex_color(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 7 && b[0] == b'#' && b[1..].iter().all(u8::is_ascii_hexdigit)
}

/// `^[a-z0-9][a-z0-9_-]*$`.
pub fn is_segment_id(s: &str) -> bool {
    let mut it = s.bytes();
    it.next().is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && it.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_' || c == b'-')
}

/// `^(?!\.)(?!.*\.\.)[^\\:]+$`, with JavaScript's `.` that stops at line terminators.
pub fn is_media_name(s: &str) -> bool {
    let first_line = s.split(['\n', '\r', '\u{2028}', '\u{2029}']).next().unwrap_or("");
    !s.is_empty() && !s.starts_with('.') && !first_line.contains("..") && !s.contains(['\\', ':'])
}

const HEX: Pattern = Pattern { source: "^#[0-9a-fA-F]{6}$", test: is_hex_color };
const SEGMENT_ID: Pattern = Pattern { source: "^[a-z0-9][a-z0-9_-]*$", test: is_segment_id };
const MEDIA_NAME: Pattern = Pattern { source: "^(?!\\.)(?!.*\\.\\.)[^\\\\:]+$", test: is_media_name };

fn hex_color() -> Schema {
    string([StrCheck::Pattern(HEX, "couleur attendue, ex. #01030a")])
}

fn media_file() -> Schema {
    string([
        StrCheck::MinLen(1, Some("nom de fichier attendu")),
        StrCheck::Pattern(MEDIA_NAME, "nom de fichier du dossier media/, ex. tour.jpg"),
    ])
}

fn text() -> Schema {
    string([])
}

fn non_empty() -> Schema {
    string([StrCheck::MinLen(1, None)])
}

fn media_common() -> [Field; 4] {
    [
        def("fit", Schema::Enum(&["cover", "contain"]), "cover"),
        def("dim", number(incl(0.0), incl(1.0)), 0.35),
        def("caption", text(), ""),
        def("credit", text(), ""),
    ]
}

fn shot(tag: &'static str, fields: impl IntoIterator<Item = Field>) -> Schema {
    let mut all = vec![req("type", Schema::Literal(tag))];
    all.extend(fields);
    Schema::Object(all)
}

/// The motifs of a `pattern` shot.
pub const PATTERNS: &[&str] = &["grid", "dots", "lines", "waves", "rings"];

fn visual_spec() -> Schema {
    let unit = || number(incl(0.0), incl(1.0));
    let mut image = vec![
        req("src", media_file()),
        def("motion", Schema::Enum(MOTIONS), "zoom-in"),
        def("focus", Schema::Tuple(vec![unit(), unit()]), json!([0.5, 0.5])),
    ];
    image.extend(media_common());
    let mut video =
        vec![req("src", media_file()), def("start", number(incl(0.0), None), 0), def("loop", Schema::Bool, true)];
    video.extend(media_common());
    Schema::Union {
        key: "type",
        options: vec![
            shot("image", image),
            shot("video", video),
            shot("title", [req("text", non_empty()), def("sub", text(), "")]),
            shot("quote", [req("text", non_empty()), def("author", text(), "")]),
            shot(
                "stat",
                [
                    req("value", number(None, None)),
                    def("decimals", integer(incl(0.0), incl(4.0)), 0),
                    def("prefix", text(), ""),
                    def("suffix", text(), ""),
                    def("label", text(), ""),
                ],
            ),
            shot("list", [req("items", array(non_empty(), Some(1), Some(7))), def("numbered", Schema::Bool, false)]),
            shot(
                "chart",
                [
                    def("kind", Schema::Enum(&["bar", "line"]), "bar"),
                    req(
                        "data",
                        array(
                            Schema::Object(vec![def("label", text(), ""), req("value", number(None, None))]),
                            Some(1),
                            Some(12),
                        ),
                    ),
                    def("unit", text(), ""),
                    def("title", text(), ""),
                ],
            ),
            shot(
                "gradient",
                [
                    opt("colors", array(hex_color(), Some(2), Some(4))),
                    def("angle", number(None, None), 135),
                    def("motion", Schema::Enum(&["drift", "pulse", "still"]), "drift"),
                ],
            ),
            shot(
                "pattern",
                [
                    def("pattern", Schema::Enum(PATTERNS), "grid"),
                    opt("color", hex_color()),
                    opt("background", hex_color()),
                    def("speed", number(incl(0.0), incl(4.0)), 1),
                ],
            ),
            shot(
                "dates",
                [req(
                    "events",
                    array(Schema::Object(vec![req("date", non_empty()), def("text", text(), "")]), Some(1), Some(6)),
                )],
            ),
        ],
    }
}

fn segment_spec() -> Schema {
    Schema::Object(vec![
        req(
            "id",
            string([
                StrCheck::Pattern(SEGMENT_ID, "minuscules, chiffres, - et _ uniquement (ex. mon-segment)"),
                StrCheck::Refine(|id| id != CREDITS_ID, "« credits » est réservé au générique"),
            ]),
        ),
        def("mood", Schema::Enum(MOODS), "calm"),
        def("label", text(), ""),
        def("key", text(), ""),
        req("text", non_empty()),
        opt("visual", visual_spec()),
    ])
}

fn capsule_spec() -> Schema {
    let pos_int = || integer(excl(0.0), None);
    let min0 = || number(incl(0.0), None);
    Schema::Object(vec![
        opt("$schema", text()),
        req("title", non_empty()),
        def("kicker", text(), ""),
        def("credits", text(), ""),
        def("closingLine", text(), ""),
        def("language", text(), "fr"),
        block(
            "format",
            Schema::Object(vec![
                def("width", pos_int(), 1920),
                def("height", pos_int(), 1080),
                def("fps", integer(incl(1.0), incl(120.0)), 30),
                def("pixelRatio", number(excl(0.0), None), 1.5),
                def("container", Schema::Enum(&["mp4", "mkv"]), "mp4"),
            ]),
        ),
        block(
            "look",
            Schema::Object(vec![
                def("background", hex_color(), "#01030a"),
                def("accent", hex_color(), "#ffb35c"),
                def("fogDensity", min0(), 0.015),
                def("bloom", min0(), 0.9),
                def("exposure", number(excl(0.0), None), 1.1),
                def("msaa", integer(incl(0.0), incl(8.0)), 4),
            ]),
        ),
        block(
            "voice",
            Schema::Object(vec![
                def("model", text(), DEFAULT_TTS_MODEL),
                opt("voice", text()),
                def("concurrency", integer(incl(1.0), incl(16.0)), 3),
                def("credit", text(), ""),
            ]),
        ),
        block(
            "timing",
            Schema::Object(vec![
                def("introLead", min0(), 3.2),
                def("lead", min0(), 0.9),
                def("tail", min0(), 1.1),
                def("outroTail", min0(), 1.8),
                def("credits", min0(), 6),
                def("readingSpeed", number(excl(0.0), None), 15),
                def("dips", Schema::Bool, true),
                def("clock", Schema::Enum(&["video", "segment"]), "video"),
            ]),
        ),
        block(
            "music",
            Schema::Object(vec![
                def("enabled", Schema::Bool, true),
                def("root", integer(incl(24.0), incl(84.0)), 50),
                def("major", Schema::Bool, false),
                def("gain", number(incl(0.0), incl(2.0)), 0.55),
                def("duck", number(incl(0.0), incl(1.0)), 0.55),
                def("seed", integer(None, None), 7),
            ]),
        ),
        block(
            "subtitles",
            Schema::Object(vec![
                def("style", Schema::Enum(&["auto", "line", "words"]), "auto"),
                def("burn", Schema::Bool, true),
                def("srt", Schema::Bool, false),
                def("track", Schema::Bool, false),
            ]),
        ),
        req("segments", array(segment_spec(), Some(1), None)),
    ])
}

/// The capsule schema, built once.
pub static CAPSULE_SCHEMA: LazyLock<Schema> = LazyLock::new(capsule_spec);

/// The object-level refinement: unique ids, even width and height (yuv420p).
fn refine(c: &Value, ctx: &mut Ctx) {
    let mut seen = std::collections::HashSet::new();
    for (i, s) in c["segments"].as_array().into_iter().flatten().enumerate() {
        let id = s["id"].as_str().unwrap_or_default();
        if !seen.insert(id.to_owned()) {
            ctx.issue(
                &[PathSeg::Key("segments"), PathSeg::Index(i), PathSeg::Key("id")],
                format!("identifiant « {id} » en double"),
                false,
            );
        }
    }
    let odd = |k: &str| c["format"][k].as_f64().is_some_and(|x| x % 2.0 != 0.0);
    if odd("width") || odd("height") {
        ctx.issue(&[PathSeg::Key("format")], "largeur et hauteur doivent être paires (yuv420p)", false);
    }
}

/// Validates raw capsule JSON and returns the normalised value (defaults filled in, unknown keys
/// dropped), or the list of problems.
pub fn normalize(data: &Value) -> Result<Value, Vec<crate::schema::Issue>> {
    let mut ctx = Ctx::default();
    let out = CAPSULE_SCHEMA.parse(Some(data), &mut ctx);
    if let Some(v) = &out
        && !ctx.aborted()
    {
        refine(v, &mut ctx);
    }
    match out {
        Some(v) if ctx.issues.is_empty() => Ok(v),
        _ => Err(ctx.issues),
    }
}

/// An invalid capsule, with the studio's message: `<source> invalide :` then one line per problem.
#[derive(Debug, thiserror::Error)]
#[error("{source_name} invalide :\n{}", lines.join("\n"))]
pub struct CapsuleError {
    /// Where the capsule came from (usually its path).
    pub source_name: String,
    /// `  - path: message` lines.
    pub lines: Vec<String>,
}

/// Parses and validates a capsule.
pub fn parse_capsule(data: &Value, source: &str) -> Result<Capsule, CapsuleError> {
    let v = normalize(data).map_err(|issues| CapsuleError {
        source_name: source.to_owned(),
        lines: issues.iter().map(|i| format!("  - {}: {}", i.path_text(), i.message)).collect(),
    })?;
    // the normalised value matches the typed model by construction (see the tests)
    Ok(serde_json::from_value(v).expect("normalised capsule fits the typed model"))
}

/// The JSON Schema written by `chronophone schema`, laid out like zod's `toJSONSchema`.
pub fn json_schema() -> Value {
    let mut m = serde_json::Map::new();
    m.insert("$schema".into(), "https://json-schema.org/draft/2020-12/schema".into());
    m.extend(CAPSULE_SCHEMA.json_schema());
    Value::Object(m)
}

// ---------------------------------------------------------------------------------------------
// Typed model. Field order is the schema's: serialising gives `JSON.stringify(capsule)`.

/// A validated capsule.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Capsule {
    /// Editor schema reference.
    #[serde(rename = "$schema", default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    /// Title.
    pub title: String,
    /// Small line above the title.
    pub kicker: String,
    /// Credits (HTML; `<b>` for the heading line).
    pub credits: String,
    /// Closing line.
    pub closing_line: String,
    /// Language of the narration.
    pub language: String,
    /// Output format.
    pub format: FormatSpec,
    /// Look.
    pub look: LookSpec,
    /// Voice.
    pub voice: VoiceSpec,
    /// Timing.
    pub timing: TimingSpec,
    /// Music.
    pub music: MusicSpec,
    /// Subtitles.
    pub subtitles: SubtitlesSpec,
    /// Segments, in order.
    pub segments: Vec<SegmentSpec>,
}

/// Output format.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FormatSpec {
    /// Width in pixels.
    pub width: u64,
    /// Height in pixels.
    pub height: u64,
    /// Frames per second.
    pub fps: u32,
    /// Output pixels per CSS pixel.
    pub pixel_ratio: f64,
    /// File format of the video (left out of the normalised capsule when MP4, the format of
    /// version 1, so that a capsule without it reads and writes as before).
    #[serde(default, skip_serializing_if = "Container::is_mp4")]
    pub container: Container,
}

/// File format of the rendered video.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Container {
    /// MP4 (H.264, AAC; subtitle track in `mov_text`).
    #[default]
    Mp4,
    /// Matroska (subtitle track in SubRip).
    Mkv,
}

impl Container {
    /// The file extension, without the dot.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Mkv => "mkv",
        }
    }

    #[expect(clippy::trivially_copy_pass_by_ref, reason = "serde's skip_serializing_if signature")]
    const fn is_mp4(&self) -> bool {
        matches!(self, Self::Mp4)
    }
}

/// Look of the 3D scene.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LookSpec {
    /// Background colour.
    pub background: String,
    /// Accent colour.
    pub accent: String,
    /// Fog density.
    pub fog_density: f64,
    /// Bloom strength.
    pub bloom: f64,
    /// Tone-mapping exposure.
    pub exposure: f64,
    /// MSAA samples.
    pub msaa: u32,
}

/// Narration voice.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VoiceSpec {
    /// OpenRouter text-to-speech model.
    pub model: String,
    /// Fixed speaker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<String>,
    /// Parallel requests.
    pub concurrency: u32,
    /// Credit line for the voice.
    pub credit: String,
}

/// Timing, in seconds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TimingSpec {
    /// Picture before the first voice.
    pub intro_lead: f64,
    /// Picture before each voice.
    pub lead: f64,
    /// Picture after each voice.
    pub tail: f64,
    /// Picture after the last voice.
    pub outro_tail: f64,
    /// Credits length; 0 disables them.
    pub credits: f64,
    /// Characters per second used to estimate durations without a voice.
    pub reading_speed: f64,
    /// Black dips: the opening fade-in and the dip between segments; `false` keeps only the
    /// credits fade.
    /// Left out of the normalised capsule when on (version 1's behaviour).
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub dips: bool,
    /// The clock of the scenes' slow motions (`f.t`, the capsule's setup).
    /// Left out of the normalised capsule at its default (version 1's behaviour).
    #[serde(default, skip_serializing_if = "Clock::is_video")]
    pub clock: Clock,
}

/// What the scenes' global time counts from (`timing.clock`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Clock {
    /// The start of the video: slow motions go on from one segment to the next, and a segment that
    /// moves in time is drawn again.
    #[default]
    Video,
    /// The start of each segment: a segment's pictures do not depend on what comes before it.
    Segment,
}

impl Clock {
    #[expect(clippy::trivially_copy_pass_by_ref, reason = "serde's skip_serializing_if signature")]
    const fn is_video(&self) -> bool {
        matches!(self, Self::Video)
    }
}

/// Generated music.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MusicSpec {
    /// Whether music is generated.
    pub enabled: bool,
    /// MIDI root of the key.
    pub root: u32,
    /// Major key.
    pub major: bool,
    /// Gain.
    pub gain: f64,
    /// Ducking under the voice.
    pub duck: f64,
    /// Random seed.
    pub seed: i64,
}

/// Subtitle style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SubtitleStyle {
    /// `words` when portrait, else `line`.
    Auto,
    /// One sentence at a time.
    Line,
    /// A few big words at a time.
    Words,
}

/// Subtitles.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubtitlesSpec {
    /// Style.
    pub style: SubtitleStyle,
    /// Drawn into the picture. The three switches are left out of the normalised capsule at
    /// their defaults (burnt in, nothing else: version 1's behaviour).
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub burn: bool,
    /// Also written as a SubRip file next to the video.
    #[serde(default, skip_serializing_if = "is_false")]
    pub srt: bool,
    /// Also carried as a subtitle track of the video file (shown or hidden by the player).
    #[serde(default, skip_serializing_if = "is_false")]
    pub track: bool,
}

const fn yes() -> bool {
    true
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde's skip_serializing_if signature")]
const fn is_true(b: &bool) -> bool {
    *b
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde's skip_serializing_if signature")]
const fn is_false(b: &bool) -> bool {
    !*b
}

/// One narrated segment (no `deny_unknown_fields`: the timeline flattens it).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SegmentSpec {
    /// Identifier, also the scene file name.
    pub id: String,
    /// Mood (music and scene energy).
    pub mood: String,
    /// Chapter tag.
    pub label: String,
    /// Headline (HTML).
    pub key: String,
    /// What the voice says.
    pub text: String,
    /// Ready-made shot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visual: Option<VisualSpec>,
}

/// A ready-made shot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
pub enum VisualSpec {
    /// Still image with a camera motion.
    Image {
        /// File in `media/`.
        src: String,
        /// Camera motion.
        motion: String,
        /// Focus point in [0, 1]².
        focus: [f64; 2],
        /// `cover` or `contain`.
        fit: String,
        /// Darkening.
        dim: f64,
        /// Caption.
        caption: String,
        /// Credit.
        credit: String,
    },
    /// Video clip.
    Video {
        /// File in `media/`.
        src: String,
        /// Seconds skipped at the start.
        start: f64,
        /// Loop the clip.
        #[serde(rename = "loop")]
        looped: bool,
        /// `cover` or `contain`.
        fit: String,
        /// Darkening.
        dim: f64,
        /// Caption.
        caption: String,
        /// Credit.
        credit: String,
    },
    /// Title card.
    Title {
        /// Text.
        text: String,
        /// Subtitle.
        sub: String,
    },
    /// Quote.
    Quote {
        /// Text.
        text: String,
        /// Author.
        author: String,
    },
    /// Figure.
    Stat {
        /// Value.
        value: f64,
        /// Decimals shown.
        decimals: u32,
        /// Prefix.
        prefix: String,
        /// Suffix.
        suffix: String,
        /// Label.
        label: String,
    },
    /// Bullet list.
    List {
        /// Items.
        items: Vec<String>,
        /// Numbered.
        numbered: bool,
    },
    /// Chart.
    Chart {
        /// `bar` or `line`.
        kind: String,
        /// Data points.
        data: Vec<ChartPoint>,
        /// Unit.
        unit: String,
        /// Title.
        title: String,
    },
    /// Colours only: a gradient that drifts or breathes (no text).
    Gradient {
        /// 2 to 4 colours; the project's background and accent otherwise.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        colors: Option<Vec<String>>,
        /// Direction in degrees (CSS: 0 upwards, 90 to the right).
        angle: f64,
        /// `drift`, `pulse` or `still`.
        motion: String,
    },
    /// A moving motif (no text): grid, dots, lines, waves or rings.
    Pattern {
        /// One of [`PATTERNS`].
        pattern: String,
        /// Motif colour; the accent otherwise.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<String>,
        /// Background colour; the project's otherwise.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        background: Option<String>,
        /// Speed (0: still).
        speed: f64,
    },
    /// Timeline of dates.
    Dates {
        /// Events.
        events: Vec<DateEvent>,
    },
}

/// A chart point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartPoint {
    /// Label.
    pub label: String,
    /// Value.
    pub value: f64,
}

/// A dated event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DateEvent {
    /// Date text.
    pub date: String,
    /// Description.
    pub text: String,
}

/// 1080x1920 at pixel ratio 1.5: the 720x1280 CSS layout the vertical styles are written for.
pub const VERTICAL_FORMAT: (u64, u64, f64) = (1080, 1920, 1.5);

/// Timing overrides of short videos: `(key, value)` in the TypeScript order.
pub const SHORT_TIMING: [(&str, f64); 5] =
    [("introLead", 1.2), ("lead", 0.4), ("tail", 0.5), ("outroTail", 1.2), ("credits", 2.5)];

impl FormatSpec {
    /// Taller than wide.
    pub fn is_portrait(&self) -> bool {
        self.height > self.width
    }

    /// CSS layout size: `Math.round(size / pixelRatio)`.
    pub fn layout(&self) -> (f64, f64) {
        (
            crate::js::math_round(self.width as f64 / self.pixel_ratio),
            crate::js::math_round(self.height as f64 / self.pixel_ratio),
        )
    }
}

impl Capsule {
    /// The subtitle style the engine draws, with `auto` resolved from the orientation.
    pub fn subtitle_style(&self) -> SubtitleStyle {
        match self.subtitles.style {
            SubtitleStyle::Auto if self.format.is_portrait() => SubtitleStyle::Words,
            SubtitleStyle::Auto => SubtitleStyle::Line,
            s => s,
        }
    }

    /// `JSON.stringify(capsule)`-compatible value.
    pub fn to_value(&self) -> Value {
        serde_json::to_value(self).expect("a capsule always serialises")
    }
}
