//! Titles and captions of a Premiere project, which `craft-prproj`'s shared timeline model has no place for.
//!
//! The reader gives a title's text and a caption's text and times. How a title looks is read here, from the same
//! document: each text layer is a component with a Source Text parameter. In projects that store it as JSON that says
//! the font, size, colours and alignment, also of single characters; in others only the text can be read, and the
//! layer gets YeluFilm's default look. The layout comes from what people published about their own projects, so
//! everything here is optional: what can't be read is left at the default and never fails the import.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read as _;

use base64::Engine as _;
use craft_prproj::Document;
use filmcraft_geom::Vec2;
use filmcraft_project as film;
use filmcraft_project::graphic_design::{CharStyle, apply_char_style};
use filmcraft_project::{EffectInstance, ParamValue};
use filmcraft_time::Tick;
use roxmltree::Node;
use serde_json::Value;

/// One title's most layers, and one Source Text's most encoded bytes (as `craft-prproj` has it).
const MAX_LAYERS: usize = 200;
const MAX_ENCODED: usize = 1024 * 1024;
/// More style changes than this in one parameter of one text are left out.
const MAX_CHANGES: usize = 2000;
/// Text size of a title whose size is unknown, as a share of the frame height.
const DEFAULT_SIZE: f64 = 100.0 / 1080.0;
/// How `craft-prproj` starts the notes about what is carried here after all.
const SETTLED: [&str; 2] = ["graphic clips are carried as placeholders", "caption track "];

/// One text layer as the project stores it.
#[derive(Debug, Default, PartialEq)]
struct Layer {
    text: String,
    name: String,
    /// `mTextParam`, when the text is stored as JSON.
    style: Option<Value>,
    /// Where the text starts, as a share of the frame.
    position: Option<(f64, f64)>,
}

/// The titles of a document by the key their clips carry through the shared model.
pub(crate) struct Titles(HashMap<String, Vec<Layer>>);

fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.has_tag_name(name))
}
fn descendant<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.descendants().find(|c| c.has_tag_name(name))
}
fn text<'a>(n: Node<'a, '_>, name: &str) -> &'a str {
    descendant(n, name).and_then(|n| n.text()).unwrap_or_default().trim()
}

impl Titles {
    /// Read the layers of every title of `document`, and give those clips a key in place of their text.
    pub(crate) fn take(bytes: &[u8], document: &mut Document) -> Self {
        let mut wanted: HashMap<String, Option<String>> = HashMap::new();
        for item in document.sequences.iter_mut().flat_map(|s| &mut s.tracks).filter(|t| t.kind != "caption").flat_map(|t| &mut t.items) {
            if item.graphic || item.text.is_some() {
                wanted.insert(item.object_id.clone(), item.text.replace(item.object_id.clone()));
            }
        }
        if wanted.is_empty() {
            return Self(HashMap::new());
        }
        let mut found = layers(bytes, &wanted.keys().map(String::as_str).collect()).unwrap_or_default();
        for (id, plain) in wanted {
            let layers = found.entry(id).or_default();
            // the reader knows more ways to store a text than the look can be read from
            if let Some(plain) = plain.filter(|t| !t.trim().is_empty() && layers.iter().all(|l| l.text.trim().is_empty())) {
                let position = layers.first().and_then(|l| l.position);
                *layers = vec![Layer { text: plain, position, ..Layer::default() }];
            }
            layers.retain(|l| !l.text.trim().is_empty());
        }
        Self(found)
    }

    /// Turn the placeholders of titles in `project` into titles, and add the document's captions.
    /// `clips` are the clips with a key.
    pub(crate) fn place(&self, project: &mut film::Project, clips: &HashMap<film::ClipId, String>, report: &mut crate::Report) {
        let (mut styled, mut plain, mut empty) = (0, 0, 0);
        let mut sources: HashSet<film::ItemId> = HashSet::new();
        for item in project.items.values_mut() {
            let Some(seq) = item.as_sequence_mut() else { continue };
            let (w, h) = (f64::from(seq.settings.width), f64::from(seq.settings.height));
            for clip in seq.video_tracks.iter_mut().flat_map(|t| &mut t.items) {
                let Some(layers) = clips.get(&clip.id).and_then(|key| self.0.get(key)) else { continue };
                sources.insert(clip.item);
                for layer in layers {
                    clip.effects.push(layer.effect(w, h));
                    *(if layer.style.is_some() { &mut styled } else { &mut plain }) += 1;
                }
                empty += u32::from(layers.is_empty());
                film::graphic::ensure_layer_uids(&mut clip.effects);
            }
        }
        for id in sources {
            if let Some(item) = project.items.get_mut(&id)
                && let film::ItemKind::AdjustmentLayer { width, height, rate, .. } = item.kind
            {
                item.kind = film::ItemKind::Graphic { width, height, rate };
            }
        }
        if styled + plain > 0 {
            report.info(format!("{} title layer(s) are now YeluFilm titles; check their place and look", styled + plain));
        }
        if plain > 0 {
            report.warn(format!("{plain} title layer(s) came across with their text only: font, size and colour could not be read"));
        }
        report.push_n(crate::Level::Warning, "a graphic without readable text came across empty: its shapes are not read", empty);
    }
}

/// Whether the title and caption code settles what a note of the shared reader is about.
pub(crate) fn settled(message: &str) -> bool {
    SETTLED.iter().any(|s| message.starts_with(s)) && (message.contains("carried"))
}

/// Add the caption tracks of `document` to its sequences. `sequence` finds one by the document's id.
pub(crate) fn captions(document: &Document, project: &mut film::Project, sequence: impl Fn(&str) -> Option<film::ItemId>, report: &mut crate::Report) {
    let mut unread = 0u32;
    for s in &document.sequences {
        let Some(id) = sequence(&s.object_uid) else { continue };
        let mut tracks: Vec<_> = s.tracks.iter().filter(|t| t.kind == "caption").collect();
        tracks.sort_by_key(|t| t.index);
        for (n, source) in tracks.into_iter().enumerate() {
            let mut items: Vec<_> = source.items.iter().filter(|i| i.end > i.start && i.start >= Tick::ZERO).collect();
            items.sort_by_key(|i| i.start);
            let name = source.name.clone().unwrap_or_else(|| format!("C{}", n + 1));
            let mut track = film::CaptionTrack::new(film::TrackId(project.alloc_id()), name, film::CaptionFormat::Subtitle);
            (track.enabled, track.locked) = (!source.muted, source.locked);
            let mut free = Tick::ZERO;
            for item in items {
                let Some(text) = item.text.as_deref().map(str::trim).filter(|t| !t.is_empty()) else {
                    unread += 1;
                    continue;
                };
                // captions of one track never overlap
                let start = item.start.max(free);
                if start >= item.end {
                    report.warn("a caption that lies under another one was left out");
                    continue;
                }
                free = item.end;
                track.captions.push(film::Caption {
                    id: film::ClipId(project.alloc_id()),
                    start,
                    duration: item.end - start,
                    text: text.into(),
                    speaker: None,
                    cue_id: None,
                    settings: String::new(),
                    words: Vec::new(),
                });
            }
            if !track.captions.is_empty()
                && let Some(seq) = project.items.get_mut(&id).and_then(|i| i.as_sequence_mut())
            {
                seq.caption_tracks.push(track);
            }
        }
    }
    report.push_n(crate::Level::Warning, "a caption's text could not be read; the caption was left out", unread);
}

/// The text layers of the timeline items `wanted`, by their ObjectID, in the order they are stored.
fn layers(bytes: &[u8], wanted: &HashSet<&str>) -> Option<HashMap<String, Vec<Layer>>> {
    // `craft-prproj` read these bytes before, so their size and shape are within its limits
    let mut expanded = String::new();
    let xml = if bytes.starts_with(&[0x1f, 0x8b]) {
        flate2::read::MultiGzDecoder::new(bytes).take(craft_prproj::MAX_DOCUMENT_BYTES as u64).read_to_string(&mut expanded).ok()?;
        &expanded
    } else {
        std::str::from_utf8(bytes).ok()?
    };
    let doc = roxmltree::Document::parse(xml).ok()?;
    let root = doc.root_element();
    let ids: HashMap<&str, Node<'_, '_>> = root.children().filter_map(|n| Some((n.attribute("ObjectID")?, n))).collect();
    // a payload is stored once; other elements with its hash are empty
    let mut payloads: HashMap<&str, &str> = HashMap::new();
    for n in root.descendants().filter(|n| n.has_tag_name("StartKeyframeValue")) {
        if let Some((hash, text)) = n.attribute("BinaryHash").zip(n.text().filter(|t| !t.trim().is_empty())) {
            payloads.entry(hash).or_insert(text);
        }
    }
    let refer = |n: Node<'_, '_>| n.attribute("ObjectRef").and_then(|id| ids.get(id)).copied();
    let mut out = HashMap::new();
    for id in wanted {
        let Some(item) = ids.get(id) else { continue };
        let chain = descendant(*item, "ComponentOwner").and_then(|o| child(o, "Components")).and_then(refer);
        let components = chain.into_iter().flat_map(|c| c.descendants()).filter(|n| n.has_tag_name("Component")).filter_map(refer);
        let layers = components.take(MAX_LAYERS).filter_map(|component| {
            let kind = [text(component, "MatchName"), text(component, "FilterMatchName")];
            if !kind.iter().any(|k| matches!(*k, "AE.ADBE Text" | "ADBE Text")) || text(component, "Bypass") == "true" {
                return None;
            }
            let params: Vec<_> = component.descendants().filter(|n| n.has_tag_name("Param")).filter_map(refer).collect();
            let source = params.iter().find(|p| text(**p, "ParameterID") == "1").and_then(|p| descendant(*p, "StartKeyframeValue"));
            let stored = source.and_then(|n| n.text().filter(|t| !t.trim().is_empty()).or_else(|| payloads.get(n.attribute("BinaryHash")?).copied()));
            let mut layer = stored.and_then(decode).unwrap_or_default();
            layer.name = text(component, "InstanceName").chars().take(200).collect();
            // Position comes before the only other point, Anchor Point
            layer.position = params.iter().find_map(|p| point(*p));
            Some(layer)
        });
        out.insert((*id).to_owned(), layers.collect());
    }
    Some(out)
}

/// A parameter's point, as shares of the frame. A keyframe record is `time,x:y,…`.
fn point(param: Node<'_, '_>) -> Option<(f64, f64)> {
    let (x, y) = text(param, "StartKeyframe").split(',').nth(1)?.split_once(':')?;
    let (x, y): (f64, f64) = (x.trim().parse().ok()?, y.trim().parse().ok()?);
    ((-10.0..=10.0).contains(&x) && (-10.0..=10.0).contains(&y)).then_some((x, y))
}

/// A Source Text that is stored as a byte count and UTF-16 JSON.
fn decode(encoded: &str) -> Option<Layer> {
    if encoded.len() > MAX_ENCODED {
        return None;
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(encoded.split_whitespace().collect::<String>()).ok()?;
    let units: Vec<u16> = bytes.get(8..)?.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
    let json = String::from_utf16_lossy(&units);
    let mut value: Value = serde_json::Deserializer::from_str(json.trim_end_matches('\0')).into_iter().next()?.ok()?;
    let style = value.get_mut("mTextParam")?.take();
    let text = style.pointer("/mStyleSheet/mText")?.as_str()?.replace("\r\n", "\n").replace('\r', "\n");
    Some(Layer { text, style: Some(style), ..Layer::default() })
}

/// `0xRRGGBB`, opaque.
fn color(v: &Value) -> Option<[f32; 4]> {
    let v = v.as_u64()?;
    let part = |shift: u32| (v >> shift & 0xff) as f32 / 255.0;
    Some([part(16), part(8), part(0), 1.0])
}

/// Family and style from a font's PostScript name: "OpenSans-SemiBold" is Open Sans, SemiBold.
fn font(name: &str) -> (String, String) {
    let (family, style) = name.split_once('-').unwrap_or((name, "Regular"));
    let bare = |s: &str| ["PSMT", "MT", "PS"].iter().find_map(|end| s.strip_suffix(end)).filter(|s| !s.is_empty()).unwrap_or(s).to_owned();
    let mut spaced = String::new();
    let mut before = ' ';
    for c in bare(family).chars().take(200) {
        if c.is_uppercase() && before.is_lowercase() {
            spaced.push(' ');
        }
        spaced.push(c);
        before = c;
    }
    let style = bare(style);
    (spaced, if style.is_empty() { "Regular".into() } else { style.chars().take(200).collect() })
}

impl Layer {
    /// The layer in a frame of `w` by `h` pixels.
    fn effect(&self, w: f64, h: f64) -> EffectInstance {
        let (x, y) = self.position.unwrap_or((0.5, 0.5));
        let mut e = film::graphic::new_text_layer(&self.text, Vec2::new(x * w, y * h), (DEFAULT_SIZE * h).max(1.0));
        let mut set = |id: &str, value: ParamValue| {
            if let Some(p) = e.params.get_mut(id) {
                p.value = value;
            }
        };
        set("name", ParamValue::Text(self.name.clone()));
        let Some(style) = &self.style else {
            // without the stored alignment, a title without a place stands in the middle
            if self.position.is_none() {
                set("align", ParamValue::Choice(1));
            }
            return e;
        };
        let sheet = &style["mStyleSheet"];
        // the value at the start of the text; a later change is for the characters from there on
        let first = |id: &str| sheet[id]["mParamValues"].as_array().and_then(|v| v.first()).map(|v| &v[1]);
        let number = |v: Option<&Value>, lo: f64, hi: f64| v.and_then(Value::as_f64).filter(|v| (lo..=hi).contains(v)).map(ParamValue::Float);
        let flag = |v: Option<&Value>| v.and_then(Value::as_bool).map(ParamValue::Bool);
        let paint = |v: Option<&Value>| v.and_then(color).map(ParamValue::Color);
        let face = first("mFontName").and_then(Value::as_str).filter(|n| !n.is_empty()).map(font);
        let values = [
            ("font", face.as_ref().map(|f| ParamValue::Text(f.0.clone()))),
            ("font_style", face.as_ref().map(|f| ParamValue::Text(f.1.clone()))),
            ("size", number(first("mFontSize"), 1.0, 2000.0)),
            ("tracking", number(first("mTracking"), -1000.0, 10_000.0)),
            ("baseline_shift", number(first("mBaselineShift"), -5000.0, 5000.0)),
            ("leading", number(style.get("mLeading"), -5000.0, 5000.0)),
            ("faux_bold", flag(first("mFauxBold"))),
            ("faux_italic", flag(first("mFauxItalic"))),
            ("fill", flag(first("mFillVisible"))),
            ("fill_color", paint(first("mFillColor"))),
            ("stroke", flag(first("mStrokeVisible"))),
            ("stroke_color", paint(first("mStrokeColor"))),
            ("stroke_width", number(first("mStrokeWidth"), 0.0, 1000.0)),
            ("shadow", flag(style.get("mShadowVisible"))),
            ("shadow_color", paint(style.get("mShadowColor"))),
            ("shadow_opacity", number(style.get("mShadowOpacity"), 0.0, 100.0)),
            ("shadow_angle", number(style.get("mShadowAngle"), -36_000.0, 36_000.0)),
            ("shadow_distance", number(style.get("mShadowOffset"), 0.0, 1000.0)),
            ("shadow_size", number(style.get("mShadowSize"), 0.0, 1000.0)),
            ("shadow_blur", number(style.get("mShadowBlur"), 0.0, 1000.0)),
        ];
        for (id, value) in values {
            if let Some(value) = value {
                set(id, value);
            }
        }
        let runs = self.runs(sheet);
        if !runs.is_empty() {
            e.layer.get_or_insert_with(Default::default).runs = runs;
        }
        e
    }

    /// Colours, sizes and fonts that change within the text. Each change is stored with the character it starts at.
    fn runs(&self, sheet: &Value) -> Vec<film::graphic_design::StyleRun> {
        let n = self.text.chars().count();
        let mut changes: BTreeMap<usize, CharStyle> = BTreeMap::new();
        let mut read = |id: &str, put: fn(&mut CharStyle, &Value)| {
            let values = sheet[id]["mParamValues"].as_array().map_or(&[][..], Vec::as_slice);
            if values.len() < 2 || values.len() > MAX_CHANGES {
                return;
            }
            for change in values {
                if let Some(at) = change[0].as_u64().and_then(|at| usize::try_from(at).ok()).filter(|at| *at < n) {
                    put(changes.entry(at).or_default(), &change[1]);
                }
            }
        };
        read("mFillColor", |s, v| s.fill = color(v));
        read("mFontSize", |s, v| s.size = v.as_f64().filter(|v| (1.0..=2000.0).contains(v)).map(|v| v as f32));
        read("mFontName", |s, v| {
            if let Some((family, style)) = v.as_str().filter(|v| !v.is_empty()).map(font) {
                (s.font, s.font_style) = (Some(family), Some(style));
            }
        });
        // each holds until the next one says otherwise
        let mut now = CharStyle::default();
        let mut runs = Vec::new();
        for (at, change) in changes {
            now = now.merged(&change);
            runs = apply_char_style(&runs, n, at, n, &now);
        }
        runs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Source Text as projects store it: a byte count and UTF-16 JSON, in base64.
    fn source_text(json: &str) -> String {
        let body: Vec<u8> = json.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut bytes = (body.len() as u64).to_le_bytes().to_vec();
        bytes.extend(body);
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    const JSON: &str = r#"{"mTextParam":{"mAlignment":0,"mShadowVisible":true,"mShadowBlur":12,"mStyleSheet":{
        "mFillColor":{"mParamValues":[[0,16777215],[6,16711680],[11,16777215]]},"mFontName":{"mParamValues":[[0,"OpenSans-SemiBold"]]},
        "mFontSize":{"mParamValues":[[0,140]]},"mText":"Hallo wereld!\rDag"}},"mVersion":1}"#;

    fn project(source: &str) -> String {
        format!(
            r#"<PremiereData>
<Sequence ObjectUID="s"><Name>Film</Name><TrackGroups><TrackGroup><Second ObjectRef="vg"/></TrackGroup><TrackGroup><Second ObjectRef="cg"/></TrackGroup></TrackGroups></Sequence>
<VideoTrackGroup ObjectID="vg"><TrackGroup><FrameRate>10160640000</FrameRate><Tracks><Track ObjectURef="vt"/></Tracks></TrackGroup><FrameRect>0,0,1000,500</FrameRect></VideoTrackGroup>
<CaptionTrackGroup ObjectID="cg"><TrackGroup><Tracks><Track ObjectURef="ct"/></Tracks></TrackGroup></CaptionTrackGroup>
<VideoClipTrack ObjectUID="vt"><ClipTrack><Track><Index>0</Index></Track><ClipItems><TrackItems><TrackItem ObjectRef="v"/></TrackItems></ClipItems></ClipTrack></VideoClipTrack>
<CaptionTrack ObjectUID="ct"><ClipTrack><Track><Index>0</Index></Track><ClipItems><TrackItems><TrackItem ObjectRef="c2"/><TrackItem ObjectRef="c1"/></TrackItems></ClipItems></ClipTrack></CaptionTrack>
<VideoClipTrackItem ObjectID="v"><ClipTrackItem><ComponentOwner><Components ObjectRef="chain"/></ComponentOwner><TrackItem><Start>0</Start><End>508032000000</End></TrackItem><SubClip ObjectRef="sv"/></ClipTrackItem></VideoClipTrackItem>
<SubClip ObjectID="sv"><Name>Titel</Name><Clip ObjectRef="vc"/></SubClip>
<VideoClip ObjectID="vc"><InPoint>0</InPoint><OutPoint>508032000000</OutPoint></VideoClip>
<VideoComponentChain ObjectID="chain"><Components><Component Index="0" ObjectRef="t"/></Components></VideoComponentChain>
<VideoFilterComponent ObjectID="t"><Component><InstanceName>Groet</InstanceName><Params><Param Index="0" ObjectRef="p1"/><Param Index="1" ObjectRef="p2"/><Param Index="2" ObjectRef="p3"/></Params></Component><MatchName>AE.ADBE Text</MatchName></VideoFilterComponent>
<ArbVideoComponentParam ObjectID="p1"><ParameterID>1</ParameterID><StartKeyframeValue Encoding="base64">{source}</StartKeyframeValue></ArbVideoComponentParam>
<PointComponentParam ObjectID="p2"><ParameterID>5</ParameterID><StartKeyframe>-91445760000000000,0.1:0.8,0,0,0,0,0,0</StartKeyframe></PointComponentParam>
<PointComponentParam ObjectID="p3"><ParameterID>9</ParameterID><StartKeyframe>-91445760000000000,0:0,0,0,0,0,0,0</StartKeyframe></PointComponentParam>
<CaptionTrackItem ObjectID="c1"><TrackItem><Start>0</Start><End>254016000000</End></TrackItem><BlockVectorItem ObjectRef="b1"/></CaptionTrackItem>
<CaptionTrackItem ObjectID="c2"><TrackItem><Start>127008000000</Start><End>508032000000</End></TrackItem><BlockVectorItem ObjectRef="b2"/></CaptionTrackItem>
<BlockVectorItem ObjectID="b1"><FormattedTextData>{}</FormattedTextData></BlockVectorItem>
<BlockVectorItem ObjectID="b2"><FormattedTextData>{}</FormattedTextData></BlockVectorItem>
</PremiereData>"#,
            source_text(&JSON.replace("Hallo wereld!", "Eerste")),
            source_text(&JSON.replace("Hallo wereld!", "Tweede")),
        )
    }

    fn import(xml: &str) -> (film::Project, film::Sequence, crate::Report) {
        let (imported, report) = crate::import(xml.as_bytes(), crate::Format::Prproj, None).unwrap();
        let seq = imported.project.sequence(imported.sequences[0]).unwrap().clone();
        (imported.project, seq, report)
    }

    #[test]
    fn a_premiere_title_and_its_captions_come_across() {
        let (project, seq, report) = import(&project(&source_text(JSON)));
        let clip = &seq.video_tracks[0].items[0];
        assert!(matches!(project.item(clip.item).unwrap().kind, film::ItemKind::Graphic { width: 1000, height: 500, .. }));
        let layers: Vec<_> = clip.effects.iter().filter(|e| film::graphic::is_layer(e)).collect();
        let [layer] = layers[..] else { panic!("{layers:?}") };
        let value = |id: &str| layer.param(id).unwrap().value.clone();
        assert_eq!(value("text"), ParamValue::Text("Hallo wereld!\nDag".into()));
        assert_eq!((value("font"), value("font_style")), (ParamValue::Text("Open Sans".into()), ParamValue::Text("SemiBold".into())));
        assert_eq!((value("size"), value("position")), (ParamValue::Float(140.0), ParamValue::Vec2(Vec2::new(100.0, 400.0))));
        assert_eq!((value("shadow"), value("shadow_blur")), (ParamValue::Bool(true), ParamValue::Float(12.0)));
        // one word has another colour
        let runs = &layer.layer.as_ref().unwrap().runs;
        let fill = |i| film::graphic_design::char_style_at(runs, i).fill;
        assert_eq!((fill(0), fill(6), fill(12)), (Some([1.0; 4]), Some([1.0, 0.0, 0.0, 1.0]), Some([1.0; 4])));

        let captions = &seq.caption_tracks[0];
        assert_eq!(captions.captions.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["Eerste\nDag", "Tweede\nDag"]);
        captions.check().unwrap();
        assert!(report.entries.iter().all(|e| !e.message.contains("carried")), "{report:?}");
    }

    #[test]
    fn a_title_whose_look_cannot_be_read_keeps_its_text_or_is_reported() {
        let mut stored = vec![1, 2, 3, 4, 5, 6, 7, 8, 11, 0, 0, 0];
        stored.extend(b"Alleen text\0");
        let (_, seq, report) = import(&project(&base64::engine::general_purpose::STANDARD.encode(stored)));
        let effects = &seq.video_tracks[0].items[0].effects;
        assert!(effects.iter().any(|e| e.param("text").is_some_and(|p| p.value == ParamValue::Text("Alleen text".into()))), "{effects:?}");
        assert!(report.has_warnings());
        for broken in ["", "AAAA", "%%%"] {
            let (_, seq, report) = import(&project(broken));
            assert_eq!(seq.video_tracks[0].items.len(), 1, "the clip keeps its place");
            assert!(report.has_warnings());
        }
        // values out of range or of another kind are left at the default
        let odd = JSON.replace("140", "1e300").replace("16711680", "\"red\"").replace("[6,", "[99999999999,");
        let (_, seq, _) = import(&project(&source_text(&odd)));
        assert!(seq.video_tracks[0].items[0].effects.iter().any(film::graphic::is_layer));
    }
}
