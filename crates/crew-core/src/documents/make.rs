//! The "make a file" tool. An agent gives a kind, a title and the content, and the file lands in the
//! person's Files, private to them. It only writes: nothing in it opens, runs or leaves the Mac.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;

use agent_engine::Risk;
use image::{ImageFormat, ImageReader};
use serde_json::{Value, json};

use super::markdown::{self, Block};
use super::slides::{self, Picture};
use super::{Sheet, word, workbook};
use crate::extract::{Purpose, inspect};
use crate::library::{self, Audience};
use crate::module::{Tool, ToolContext, ToolOutput};
use crate::{Error, Result, agent_tools, tables, valid};

/// Characters of content in one file, as for a saved page.
const MOST: usize = 50_000;
const MOST_PICTURES: usize = 40;
const MOST_PICTURE_BYTES: usize = 60_000_000;

const ABOUT: &str = "Make a real file for the person when they ask for a Word file, a spreadsheet, slides or a PDF. \
It is saved in their Files and shown in your reply. Content is Markdown.
word and pdf: headings, paragraphs, lists, tables.
spreadsheet: a Markdown table (several tables make several sheets, each named by the heading above it) or CSV. \
The first row names the columns. Write dates as YYYY-MM-DD. A cell that starts with = calculates, with \
+ - * / ( ), comparisons, SUM, AVERAGE, MIN, MAX, COUNT, ROUND and IF.
slides: a PowerPoint file. Put --- on its own line between slides. On each slide: # Title, then - points \
(indent two spaces for a lower level), a table, a picture as ![words](mercury:file/ID) with an id from \
list_files, and what to say in a ```notes block.
To show slides that play inside Mercury instead, use save_page and start the text with #!slides or #!play.";

pub(crate) fn tool() -> Tool {
    let schema = json!({"type": "object", "required": ["kind", "title", "content"], "properties": {
        "kind": {"type": "string", "enum": ["word", "spreadsheet", "slides", "pdf"]},
        "title": {"type": "string", "description": "Title, also used as the file name"},
        "content": {"type": "string", "description": "The whole content, in Markdown or CSV"},
    }});
    let mut tool = Tool::new("make_file", "Make a file", Risk::Write, ABOUT, schema, run);
    // Only Mercury's own words come back.
    tool.outside = false;
    tool
}

/// The title without the file ending, where one was typed with it.
fn heading(mut title: String, ending: &str) -> String {
    let at = title.len().saturating_sub(ending.len() + 1);
    let typed = title.get(at..).is_some_and(|end| end.eq_ignore_ascii_case(&format!(".{ending}")));
    if at > 0 && typed {
        title.truncate(at);
    }
    title
}

/// The title as a file name with this ending.
fn file_name(title: &str, ending: &str) -> String {
    let clean: String = title.chars().map(|c| if matches!(c, '/' | '\\' | ':') || c.is_control() { ' ' } else { c }).collect();
    let clean: String = clean.trim().trim_matches('.').chars().take(160).collect();
    let clean = clean.trim();
    let suffix = format!(".{ending}");
    match clean {
        "" => format!("Document{suffix}"),
        name => format!("{name}{suffix}"),
    }
}

/// Every table of the content as a sheet, or the content read as CSV.
fn sheets(title: &str, content: &str) -> Vec<Sheet> {
    let mut heading = String::new();
    let mut found = vec![];
    for block in markdown::blocks(content) {
        match block {
            Block::Heading(_, runs) => heading = runs.iter().map(|run| run.text.as_str()).collect(),
            Block::Table(rows) => {
                // A formula keeps every mark: `*` multiplies, it does not slant.
                let value = |cell: &String| if cell.starts_with('=') { cell.clone() } else { markdown::words(cell) };
                let rows = rows.iter().map(|row| row.iter().map(value).collect()).collect();
                let name = if heading.is_empty() { title.to_string() } else { std::mem::take(&mut heading) };
                found.push(Sheet { name, rows, heading: true, widths: vec![] });
            }
            _ => {}
        }
    }
    if found.is_empty() {
        // CSV often comes fenced as a code block. The fence is no row of the sheet.
        let text = match markdown::blocks(content).as_slice() {
            [Block::Code(lines)] => lines.join("\n"),
            _ => content.into(),
        };
        let mut rows = tables::cells(text.trim());
        rows.iter_mut().flatten().for_each(|cell| *cell = cell.trim().to_string());
        if !rows.is_empty() {
            found.push(Sheet { name: title.into(), rows, heading: true, widths: vec![] });
        }
    }
    found
}

/// A picture in a form PowerPoint shows. `None` when the data is no picture that can be read.
fn picture(data: Vec<u8>, words: &str) -> Option<Picture> {
    let reader = ImageReader::new(Cursor::new(&data)).with_guessed_format().ok()?;
    let format = reader.format();
    let (data, ending, width, height) = match format {
        Some(ImageFormat::Png | ImageFormat::Jpeg) => {
            let (width, height) = reader.into_dimensions().ok()?;
            let ending = if format == Some(ImageFormat::Png) { "png" } else { "jpeg" };
            (data, ending, width, height)
        }
        Some(ImageFormat::WebP) => {
            let image = reader.decode().ok()?;
            let mut png = Cursor::new(vec![]);
            image.write_to(&mut png, ImageFormat::Png).ok()?;
            (png.into_inner(), "png", image.width(), image.height())
        }
        _ => match data.as_slice() {
            [b'G', b'I', b'F', b'8', _, _, w0, w1, h0, h1, ..] => {
                let (width, height) = (u16::from_le_bytes([*w0, *w1]), u16::from_le_bytes([*h0, *h1]));
                (data, "gif", width.into(), height.into())
            }
            _ => return None,
        },
    };
    Some(Picture { data: Arc::new(data), ending, width, height, words: words.into() })
}

async fn run(ctx: ToolContext, input: Value) -> Result<ToolOutput> {
    let field = |key: &str| input[key].as_str().map(str::trim).unwrap_or("").to_string();
    let (kind, title, content) = (field("kind"), field("title"), field("content"));
    valid(!title.is_empty() && title.chars().count() <= 200, "Give a title of up to 200 characters.")?;
    valid(!content.is_empty(), "content must be a text and not empty.")?;
    valid(content.chars().count() <= MOST, "Use a shorter document for this action.")?;
    let ending = match kind.as_str() {
        "word" => "docx",
        "spreadsheet" => "xlsx",
        "slides" => "pptx",
        "pdf" => "pdf",
        _ => return Err(Error::new(422, "kind must be word, spreadsheet, slides or pdf.")),
    };
    let title = heading(title, ending);
    ctx.edit(move |ctx, job, scope| {
        let mut left_out = vec![];
        let (data, made) = match kind.as_str() {
            "word" => (word::rich(&title, &markdown::blocks(&content))?, String::new()),
            "pdf" => (super::pdf(&title, &markdown::plain(&markdown::blocks(&content)))?, String::new()),
            "spreadsheet" => {
                let (data, words) = workbook(&sheets(&title, &content))?;
                if words > 0 {
                    left_out.push(format!(
                        "{words} cell(s) starting with = are not formulas this app knows, or depend on themselves. \
                         They are in the file as text."
                    ));
                }
                (data, String::new())
            }
            "slides" => {
                // A picture used again is read and stored once. So many and so much go into one file.
                let mut kept: HashMap<String, Option<Picture>> = HashMap::new();
                let (mut pictures, mut bytes) = (0, 0);
                let mut used = job.get("evidence").as_object().cloned().unwrap_or_default();
                let mut missing = 0;
                let (data, count) = slides::deck(&title, &content, &mut |address, words| {
                    // Only pictures from Files that this run may read. Nothing is fetched.
                    let found = address.strip_prefix("mercury:file/").and_then(|id| {
                        let read = || {
                            let file = ctx.get(id, "artifact").ok()?;
                            agent_tools::readable(ctx, &file, &scope.agent, scope.room.as_ref()).ok()?.then_some(())?;
                            let shown = picture(library::content(ctx, &file.id).ok()?, "")?;
                            let size = shown.data.len();
                            (pictures < MOST_PICTURES && bytes + size <= MOST_PICTURE_BYTES).then_some(())?;
                            (pictures, bytes) = (pictures + 1, bytes + size);
                            used.insert(file.id.clone(), file.version.into());
                            Some(shown)
                        };
                        let shown = kept.entry(id.to_string()).or_insert_with(read).clone()?;
                        Some(Picture { words: words.into(), ..shown })
                    });
                    missing += usize::from(found.is_none());
                    found
                })?;
                if missing > 0 {
                    left_out.push(format!(
                        "{missing} picture(s) could not be put in. Only pictures in Files work, up to {MOST_PICTURES} \
                         pictures and {} MB in one file.",
                        MOST_PICTURE_BYTES / 1_000_000
                    ));
                }
                job.set("evidence", used);
                ctx.save(job)?;
                (data, format!(" It has {count} slide(s)."))
            }
            // Every other kind was refused above.
            _ => return Err(Error::new(422, "kind must be word, spreadsheet, slides or pdf.")),
        };
        let name = file_name(&title, ending);
        let details = inspect(&name, &data, Purpose::Library)?;
        let private = Audience { scope: "private".into(), agent: scope.agent.id.clone(), ..Audience::default() };
        let more = json!({"maker": scope.agent.id, "job": job.id, "thread": job.text("thread")});
        let item = library::store_upload(ctx, &private, &name, &data, &details, more)?;
        // The reply shows the last thing made. Every file is also listed, so none is lost from it.
        job.push("made", item.id.as_str());
        ctx.save(job)?;
        let mut text = format!("Made {name} and saved it in the person's Files.{made}");
        for note in left_out {
            text = text + " " + &note;
        }
        Ok(ToolOutput { text, artifacts: vec![item.id], ..ToolOutput::default() })
    })
    .await
}
