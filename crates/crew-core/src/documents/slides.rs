//! A PowerPoint file in one plain layout of our own: a title, text with levels, tables, pictures and
//! speaker notes. It reads the same text as the app's slide pages: `---` on its own line between slides.

use std::fmt::Write as _;
use std::sync::Arc;

use super::markdown::{self, Block, Run, Runs, runs};
use super::{content_types, relations, xml, zipped};
use crate::error::{Result, valid};

const NAMESPACES: &str = "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
    xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" \
    xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"";

/// A picture from Files, ready to go in.
#[derive(Clone)]
pub(super) struct Picture {
    pub data: Arc<Vec<u8>>,
    /// `png`, `jpeg` or `gif`.
    pub ending: &'static str,
    pub width: u32,
    pub height: u32,
    pub words: String,
}

/// Where something lies on the slide: left, top, width and height.
type Place = [u64; 4];
const TITLE: Place = [838_200, 365_125, 10_515_600, 1_325_563];
const BODY: Place = [838_200, 1_825_625, 10_515_600, 4_600_000];
/// The most lines of text and table rows on one slide.
const LINES: usize = 14;

struct Paragraph {
    level: usize,
    /// A bullet, a number or neither.
    mark: Option<Option<u32>>,
    runs: Runs,
}

#[derive(Default)]
struct Slide {
    title: Runs,
    text: Vec<Paragraph>,
    tables: Vec<Vec<Vec<String>>>,
    pictures: Vec<Picture>,
    notes: String,
}

/// The text of each slide. Without any `---` line a new slide starts at every main heading.
fn parts(content: &str) -> Vec<String> {
    let mut lines = content.trim_start().lines().peekable();
    if lines.peek().is_some_and(|line| matches!(line.trim_end(), "#!slides" | "#!play")) {
        lines.next();
    }
    let lines: Vec<&str> = lines.collect();
    let divides = |line: &&str| line.trim_end() == "---";
    let marked = lines.iter().any(divides);
    let mut parts = vec![String::new()];
    for line in lines {
        let heading = !marked && (line.starts_with("# ") || line.starts_with("## "));
        if marked && divides(&line) {
            parts.push(String::new());
            continue;
        }
        if heading {
            parts.push(String::new());
        }
        let part = parts.last_mut().expect("a slide");
        part.push_str(line);
        part.push('\n');
    }
    parts.retain(|part| !part.trim().is_empty());
    parts
}

fn size(paragraph: &Paragraph, across: usize) -> usize {
    1 + paragraph.runs.iter().map(|run| run.text.chars().count()).sum::<usize>() / across
}

/// One written slide, and more after it where the text or a table would not fit.
fn fitted(mut slide: Slide) -> Vec<Slide> {
    let across = if slide.pictures.is_empty() { 70 } else { 40 };
    let (text, tables) = (std::mem::take(&mut slide.text), std::mem::take(&mut slide.tables));
    let title = slide.title.clone();
    let next = |title: &Runs| Slide { title: title.clone(), ..Slide::default() };
    let (mut out, mut used) = (vec![slide], 0);
    for paragraph in text {
        let lines = size(&paragraph, across);
        if used > 0 && used + lines > LINES {
            out.push(next(&title));
            used = 0;
        }
        used += lines;
        out.last_mut().expect("a slide").text.push(paragraph);
    }
    for table in tables {
        let Some((head, rows)) = table.split_first() else { continue };
        let chunks: Vec<&[Vec<String>]> = if rows.is_empty() { vec![rows] } else { rows.chunks(LINES - 2).collect() };
        for chunk in chunks {
            if used > 0 && used + chunk.len() + 1 > LINES {
                out.push(next(&title));
                used = 0;
            }
            used += chunk.len() + 1;
            let part = std::iter::once(head).chain(chunk).cloned().collect();
            out.last_mut().expect("a slide").tables.push(part);
        }
    }
    out
}

fn slide(part: &str, picture: &mut dyn FnMut(&str, &str) -> Option<Picture>) -> Slide {
    let mut slide = Slide::default();
    let plain = |runs: Runs| Paragraph { level: 0, mark: None, runs };
    for block in markdown::blocks(part) {
        match block {
            Block::Heading(_, words) if slide.title.is_empty() && slide.text.is_empty() => slide.title = words,
            Block::Heading(_, mut words) => {
                words.iter_mut().for_each(|run| run.bold = true);
                slide.text.push(plain(words));
            }
            Block::Text(lines) => slide.text.extend(lines.into_iter().map(plain)),
            Block::Item { level, number, runs } => {
                slide.text.push(Paragraph { level, mark: Some(number), runs });
            }
            Block::Quote(mut words) => {
                words.iter_mut().for_each(|run| run.italic = true);
                slide.text.push(plain(words));
            }
            Block::Code(lines) => {
                let code = |text| plain(vec![Run { text, code: true, ..Run::default() }]);
                slide.text.extend(lines.into_iter().map(code));
            }
            Block::Notes(text) => {
                if !slide.notes.is_empty() {
                    slide.notes.push('\n');
                }
                slide.notes += &text;
            }
            Block::Table(rows) => slide.tables.push(rows),
            Block::Picture { words, address } => match picture(&address, &words) {
                Some(found) => slide.pictures.push(found),
                None => slide.text.push(plain(runs(&format!("Picture: {words}")))),
            },
            Block::Rule => {}
        }
    }
    slide
}

fn frame(tag: &str, [x, y, width, height]: Place) -> String {
    format!("<{tag}:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{width}\" cy=\"{height}\"/></{tag}:xfrm>")
}

fn run(run: &Run, size: u32) -> String {
    let bold = if run.bold { " b=\"1\"" } else { "" };
    let italic = if run.italic { " i=\"1\"" } else { "" };
    let face = if run.code { "<a:latin typeface=\"Menlo\"/>" } else { "" };
    format!("<a:r><a:rPr lang=\"en-US\" sz=\"{size}\"{bold}{italic} dirty=\"0\">{face}</a:rPr><a:t>{}</a:t></a:r>", xml(&run.text))
}

fn line(paragraph: &Paragraph, size: u32) -> String {
    let level = paragraph.level.min(4);
    let shift = 457_200 * level;
    let marks = match paragraph.mark {
        None => format!("<a:pPr marL=\"{shift}\" lvl=\"{level}\" indent=\"0\"><a:buNone/></a:pPr>"),
        Some(number) => {
            let mark = number.map_or("<a:buFont typeface=\"Arial\"/><a:buChar char=\"•\"/>".to_string(), |n| {
                format!("<a:buFont typeface=\"+mj-lt\"/><a:buAutoNum type=\"arabicPeriod\" startAt=\"{}\"/>", n.clamp(1, 32_767))
            });
            format!("<a:pPr marL=\"{}\" lvl=\"{level}\" indent=\"-342900\">{mark}</a:pPr>", shift + 342_900)
        }
    };
    format!("<a:p>{marks}{}</a:p>", paragraph.runs.iter().map(|part| run(part, size)).collect::<String>())
}

/// A placeholder shape. `holder` names which one of the layout it fills.
fn shape(id: usize, holder: &str, place: Option<Place>, paragraphs: &str) -> String {
    let place = place.map_or(String::new(), |place| frame("a", place));
    let body = if paragraphs.is_empty() { "<a:p><a:endParaRPr lang=\"en-US\"/></a:p>" } else { paragraphs };
    format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"Text {id}\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr>\
         <p:nvPr><p:ph {holder}/></p:nvPr></p:nvSpPr><p:spPr>{place}</p:spPr><p:txBody><a:bodyPr><a:normAutofit/>\
         </a:bodyPr><a:lstStyle/>{body}</p:txBody></p:sp>"
    )
}

fn table(id: usize, rows: &[Vec<String>], [x, y, width, height]: Place) -> String {
    let columns = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
    let size = if rows.len() <= 8 { 1600 } else { 1200 };
    let column = width / columns as u64;
    let high = (height / rows.len().max(1) as u64).min(370_840);
    let edge = |side: &str| {
        format!("<a:{side} w=\"9525\"><a:solidFill><a:srgbClr val=\"BFBFBF\"/></a:solidFill></a:{side}>")
    };
    let edges: String = ["lnL", "lnR", "lnT", "lnB"].map(edge).concat();
    let mut body = format!("<a:gridCol w=\"{column}\"/>").repeat(columns);
    body = format!("<a:tblPr firstRow=\"1\"/><a:tblGrid>{body}</a:tblGrid>");
    for (index, row) in rows.iter().enumerate() {
        let _ = write!(body, "<a:tr h=\"{high}\">");
        for at in 0..columns {
            let mut words = runs(row.get(at).map_or("", String::as_str));
            words.iter_mut().for_each(|part| part.bold |= index == 0);
            let words: String = words.iter().map(|part| run(part, size)).collect();
            let fill = if index == 0 { "E7E6E6" } else { "FFFFFF" };
            let _ = write!(
                body,
                "<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p>{words}</a:p></a:txBody><a:tcPr>{edges}\
                 <a:solidFill><a:srgbClr val=\"{fill}\"/></a:solidFill></a:tcPr></a:tc>"
            );
        }
        body += "</a:tr>";
    }
    let place = frame("p", [x, y, column * columns as u64, high * rows.len() as u64]);
    format!(
        "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"{id}\" name=\"Table {id}\"/><p:cNvGraphicFramePr>\
         <a:graphicFrameLocks noGrp=\"1\"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr>{place}<a:graphic>\
         <a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/table\"><a:tbl>{body}</a:tbl>\
         </a:graphicData></a:graphic></p:graphicFrame>"
    )
}

/// The picture as large as fits in `place`, in its own shape, in the middle.
fn picture(id: usize, link: usize, found: &Picture, [x, y, width, height]: Place) -> String {
    let (wide, high) = (u64::from(found.width.max(1)), u64::from(found.height.max(1)));
    let (across, down) = if width * high <= height * wide {
        (width, width * high / wide)
    } else {
        (height * wide / high, height)
    };
    let place = frame("a", [x + (width - across) / 2, y + (height - down) / 2, across, down]);
    format!(
        "<p:pic><p:nvPicPr><p:cNvPr id=\"{id}\" name=\"Picture {id}\" descr=\"{}\"/><p:cNvPicPr>\
         <a:picLocks noChangeAspect=\"1\"/></p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill>\
         <a:blip r:embed=\"rId{link}\"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>{place}\
         <a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr></p:pic>",
        xml(&found.words)
    )
}

fn canvas(tag: &str, shapes: &str, after: &str) -> Vec<u8> {
    // The master says what the slides are drawn on. Some viewers show grey without it.
    let paper = if tag == "sldMaster" {
        "<p:bg><p:bgPr><a:solidFill><a:schemeClr val=\"bg1\"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>"
    } else {
        ""
    };
    format!(
        "<p:{tag} {NAMESPACES}><p:cSld>{paper}<p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/>\
         <p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{shapes}</p:spTree></p:cSld>{after}</p:{tag}>"
    )
    .into_bytes()
}

/// Everything on one slide. Pictures take `rId2` onwards.
fn drawn(slide: &Slide) -> Vec<u8> {
    let heading: String = slide.title.iter().map(|part| run(part, 3200)).collect();
    let mut shapes = shape(2, "type=\"title\"", Some(TITLE), &format!("<a:p>{heading}</a:p>"));
    let [x, y, width, height] = BODY;
    let words = !slide.text.is_empty() || !slide.tables.is_empty();
    let beside = words && !slide.pictures.is_empty();
    let width_of_words = if beside { 6_000_000 } else { width };
    let across = if beside { 40 } else { 70 };
    let lines: usize = slide.text.iter().map(|paragraph| size(paragraph, across)).sum();
    let rows: usize = slide.tables.iter().map(Vec::len).sum();
    let share = |part: usize| height * part as u64 / (lines + rows).max(1) as u64;
    let letters = match lines + rows {
        0..=8 => 2400,
        9..=11 => 2000,
        _ => 1600,
    };
    let (mut id, mut top) = (3, y);
    if !slide.text.is_empty() {
        let text: String = slide.text.iter().map(|paragraph| line(paragraph, letters)).collect();
        shapes += &shape(id, "idx=\"1\"", Some([x, top, width_of_words, share(lines)]), &text);
        (id, top) = (id + 1, top + share(lines));
    }
    for rows in &slide.tables {
        shapes += &table(id, rows, [x, top, width_of_words, share(rows.len())]);
        (id, top) = (id + 1, top + share(rows.len()));
    }
    let (left, wide) = if beside { (x + 6_200_000, width - 6_200_000) } else { (x, width) };
    let each = height / slide.pictures.len().max(1) as u64;
    for (index, found) in slide.pictures.iter().enumerate() {
        shapes += &picture(id + index, index + 2, found, [left, y + each * index as u64, wide, each]);
    }
    canvas("sld", &shapes, "<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>")
}

const COLOURS: &str = "<p:clrMap bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" \
    accent2=\"accent2\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" \
    hlink=\"hlink\" folHlink=\"folHlink\"/>";

fn theme() -> String {
    let colour = |name: &str, value: &str| format!("<a:{name}><a:srgbClr val=\"{value}\"/></a:{name}>");
    let colours: String = [
        ("dk1", "1F1F1F"),
        ("lt1", "FFFFFF"),
        ("dk2", "33343B"),
        ("lt2", "F2F2F2"),
        ("accent1", "3D5A80"),
        ("accent2", "EE6C4D"),
        ("accent3", "7A9E7E"),
        ("accent4", "C9A227"),
        ("accent5", "6D597A"),
        ("accent6", "4F8A8B"),
        ("hlink", "1D5FA6"),
        ("folHlink", "6D597A"),
    ]
    .iter()
    .map(|(name, value)| colour(name, value))
    .collect();
    let font = "<a:latin typeface=\"Helvetica\"/><a:ea typeface=\"\"/><a:cs typeface=\"\"/>";
    let fill = "<a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill>".repeat(3);
    let edge = "<a:ln w=\"9525\"><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill></a:ln>".repeat(3);
    let effect = "<a:effectStyle><a:effectLst/></a:effectStyle>".repeat(3);
    format!(
        "<a:theme xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" name=\"Plain\"><a:themeElements>\
         <a:clrScheme name=\"Plain\">{colours}</a:clrScheme><a:fontScheme name=\"Plain\"><a:majorFont>{font}</a:majorFont>\
         <a:minorFont>{font}</a:minorFont></a:fontScheme><a:fmtScheme name=\"Plain\"><a:fillStyleLst>{fill}\
         </a:fillStyleLst><a:lnStyleLst>{edge}</a:lnStyleLst><a:effectStyleLst>{effect}</a:effectStyleLst>\
         <a:bgFillStyleLst>{fill}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>"
    )
}

/// The two places every slide fills, as the master and the layout hold them.
fn holders() -> String {
    shape(2, "type=\"title\"", Some(TITLE), "") + &shape(3, "type=\"body\" idx=\"1\"", Some(BODY), "")
}

fn master() -> Vec<u8> {
    let style = |size: u32| {
        format!(
            "<a:lvl1pPr><a:defRPr sz=\"{size}\"><a:solidFill><a:schemeClr val=\"tx1\"/></a:solidFill>\
             <a:latin typeface=\"+mn-lt\"/></a:defRPr></a:lvl1pPr>"
        )
    };
    let after = format!(
        "{COLOURS}<p:sldLayoutIdLst><p:sldLayoutId id=\"2147483649\" r:id=\"rId1\"/></p:sldLayoutIdLst>\
         <p:txStyles><p:titleStyle>{}</p:titleStyle><p:bodyStyle>{}</p:bodyStyle><p:otherStyle>{}</p:otherStyle>\
         </p:txStyles>",
        style(3200),
        style(2000),
        style(1800)
    );
    canvas("sldMaster", &holders(), &after)
}

/// The file, and how many slides it has.
pub(super) fn deck(
    title: &str,
    content: &str,
    picture: &mut dyn FnMut(&str, &str) -> Option<Picture>,
) -> Result<(Vec<u8>, usize)> {
    let mut slides = vec![];
    for (index, part) in parts(content).iter().enumerate() {
        let mut written = slide(part, picture);
        if index == 0 && written.title.is_empty() {
            written.title = vec![Run { text: title.into(), ..Run::default() }];
        }
        slides.extend(fitted(written));
        valid(slides.len() <= 150, "Use up to 150 slides.")?;
    }
    valid(!slides.is_empty(), "Write at least one slide.")?;
    let kind = |name: &str| format!("presentationml.{name}");
    let mut types = vec![
        ("ppt/presentation.xml".into(), kind("presentation.main")),
        ("ppt/slideMasters/slideMaster1.xml".into(), kind("slideMaster")),
        ("ppt/slideLayouts/slideLayout1.xml".into(), kind("slideLayout")),
        ("ppt/theme/theme1.xml".into(), "theme".into()),
    ];
    let mut links =
        vec![("slideMaster", "slideMasters/slideMaster1.xml".into()), ("theme", "theme/theme1.xml".into())];
    let (mut parts, mut list) = (vec![], String::new());
    // Each picture's bytes once, however many slides point at them.
    let mut media: Vec<(&Arc<Vec<u8>>, String)> = vec![];
    let noted = slides.iter().any(|slide| !slide.notes.is_empty());
    for (index, slide) in slides.iter().enumerate() {
        let number = index + 1;
        let path = format!("ppt/slides/slide{number}.xml");
        let mut own = vec![("slideLayout", "../slideLayouts/slideLayout1.xml".into())];
        for found in &slide.pictures {
            let known = media.iter().find(|(data, _)| Arc::ptr_eq(data, &found.data)).map(|(_, name)| name.clone());
            let name = known.unwrap_or_else(|| {
                let name = format!("image{}.{}", media.len() + 1, found.ending);
                media.push((&found.data, name.clone()));
                parts.push((format!("ppt/media/{name}"), found.data.to_vec()));
                name
            });
            own.push(("image", format!("../media/{name}")));
        }
        if !slide.notes.is_empty() {
            own.push(("notesSlide", format!("../notesSlides/notesSlide{number}.xml")));
            let lines: Vec<String> = slide
                .notes
                .lines()
                .map(|text| line(&Paragraph { level: 0, mark: None, runs: runs(text) }, 1200))
                .collect();
            let notes = format!("ppt/notesSlides/notesSlide{number}.xml");
            let shapes = shape(2, "type=\"body\" idx=\"1\"", None, &lines.concat());
            parts.push((notes.clone(), canvas("notes", &shapes, "<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>")));
            parts.push(relations(
                &format!("ppt/notesSlides/_rels/notesSlide{number}.xml.rels"),
                &[
                    ("notesMaster", "../notesMasters/notesMaster1.xml".into()),
                    ("slide", format!("../slides/slide{number}.xml")),
                ],
            ));
            types.push((notes, kind("notesSlide")));
        }
        parts.push((path.clone(), drawn(slide)));
        parts.push(relations(&format!("ppt/slides/_rels/slide{number}.xml.rels"), &own));
        types.push((path, kind("slide")));
        links.push(("slide", format!("slides/slide{number}.xml")));
        let _ = write!(list, "<p:sldId id=\"{}\" r:id=\"rId{}\"/>", 255 + number, links.len());
    }
    let mut notes_list = String::new();
    if noted {
        links.push(("notesMaster", "notesMasters/notesMaster1.xml".into()));
        notes_list = format!("<p:notesMasterIdLst><p:notesMasterId r:id=\"rId{}\"/></p:notesMasterIdLst>", links.len());
        types.push(("ppt/notesMasters/notesMaster1.xml".into(), kind("notesMaster")));
        types.push(("ppt/theme/theme2.xml".into(), "theme".into()));
        let page = shape(2, "type=\"body\" idx=\"1\"", Some([685_800, 4_400_550, 5_486_400, 3_600_450]), "");
        parts.push(("ppt/notesMasters/notesMaster1.xml".into(), canvas("notesMaster", &page, COLOURS)));
        parts.push(relations(
            "ppt/notesMasters/_rels/notesMaster1.xml.rels",
            &[("theme", "../theme/theme2.xml".into())],
        ));
        parts.push(("ppt/theme/theme2.xml".into(), theme().into_bytes()));
    }
    let presentation = format!(
        "<p:presentation {NAMESPACES}><p:sldMasterIdLst><p:sldMasterId id=\"2147483648\" r:id=\"rId1\"/>\
         </p:sldMasterIdLst>{notes_list}<p:sldIdLst>{list}</p:sldIdLst><p:sldSz cx=\"12192000\" cy=\"6858000\"/>\
         <p:notesSz cx=\"6858000\" cy=\"9144000\"/></p:presentation>"
    );
    let layout = canvas("sldLayout", &holders(), "<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>");
    let defaults = [("png", "image/png"), ("jpeg", "image/jpeg"), ("gif", "image/gif")];
    parts.extend([
        content_types(&defaults, &types),
        relations("_rels/.rels", &[("officeDocument", "ppt/presentation.xml".into())]),
        relations("ppt/_rels/presentation.xml.rels", &links),
        ("ppt/presentation.xml".into(), presentation.into_bytes()),
        ("ppt/slideMasters/slideMaster1.xml".into(), master()),
        relations(
            "ppt/slideMasters/_rels/slideMaster1.xml.rels",
            &[
                ("slideLayout", "../slideLayouts/slideLayout1.xml".into()),
                ("theme", "../theme/theme1.xml".into()),
            ],
        ),
        ("ppt/slideLayouts/slideLayout1.xml".into(), layout),
        relations(
            "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
            &[("slideMaster", "../slideMasters/slideMaster1.xml".into())],
        ),
        ("ppt/theme/theme1.xml".into(), theme().into_bytes()),
    ]);
    Ok((zipped(parts)?, slides.len()))
}
