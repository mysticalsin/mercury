//! A person's own folders for pages. They are only an order: they never change who can see a page.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::fields::{Edit, Id, Line, Text, Version, parse};
use crate::{Action, Ctx, Entry, Module, Result, valid};

const KIND: &str = "pageFolder";
const MOST: usize = 200;

fn own(ctx: &Ctx) -> Result<Vec<Entry>> {
    Ok(ctx.all(KIND)?.into_iter().filter(|folder| folder.owner == ctx.actor).collect())
}

/// `""` is the top level. Anything else must be one of the person's folders.
fn known(ctx: &Ctx, parent: &str) -> Result<()> {
    if !parent.is_empty() {
        ctx.own(parent, KIND)?;
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Create {
    name: Text<1, 80>,
    #[serde(default)]
    parent: Line,
}

fn create(ctx: &Ctx, p: Create) -> Result<Entry> {
    known(ctx, &p.parent)?;
    valid(own(ctx)?.len() < MOST, "Delete a folder before you add another.")?;
    let fields = json!({"name": &*p.name, "parent": &*p.parent, "pages": []});
    ctx.create(KIND, fields, "private")
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Rename {
    id: Id,
    version: Version,
    name: Text<1, 80>,
}

fn rename(ctx: &Ctx, p: Rename) -> Result<Entry> {
    let mut folder = ctx.own_at(&p.id, KIND, p.version.0)?;
    folder.set("name", &*p.name);
    ctx.save(&mut folder)?;
    Ok(folder)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Move {
    id: Id,
    version: Version,
    #[serde(default)]
    parent: Line,
}

fn moved(ctx: &Ctx, p: Move) -> Result<Entry> {
    let mut folder = ctx.own_at(&p.id, KIND, p.version.0)?;
    known(ctx, &p.parent)?;
    let all = own(ctx)?;
    let mut above = p.parent.to_string();
    for _ in 0..=all.len() {
        if above.is_empty() {
            break;
        }
        valid(above != folder.id, "A folder cannot go inside itself.")?;
        above = all.iter().find(|other| other.id == above).map_or("", |other| other.text("parent")).into();
    }
    folder.set("parent", &*p.parent);
    ctx.save(&mut folder)?;
    Ok(folder)
}

/// What was inside moves up one level. Pages themselves are never removed.
fn delete(ctx: &Ctx, p: Edit) -> Result<()> {
    let folder = ctx.own_at(&p.id, KIND, p.version.0)?;
    let parent = folder.text("parent").to_string();
    for mut other in own(ctx)? {
        if other.text("parent") == folder.id {
            other.set("parent", parent.as_str());
            ctx.save(&mut other)?;
        } else if other.id == parent {
            let mut pages = other.strings("pages");
            pages.extend(folder.strings("pages"));
            other.set("pages", pages);
            ctx.save(&mut other)?;
        }
    }
    ctx.delete(&folder)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Put {
    page: Id,
    #[serde(default)]
    folder: Line,
}

fn put(ctx: &Ctx, p: Put) -> Result<()> {
    let page = ctx.get(&p.page, "artifact")?;
    valid(page.text("type") == "Pages", "Only pages go into folders.")?;
    known(ctx, &p.folder)?;
    for mut folder in own(ctx)? {
        let mut pages = folder.strings("pages");
        let before = pages.len();
        pages.retain(|id| *id != page.id);
        let here = folder.id == *p.folder;
        if here {
            pages.push(page.id.clone());
        }
        if here || pages.len() != before {
            folder.set("pages", pages);
            ctx.save(&mut folder)?;
        }
    }
    Ok(())
}

pub static MODULE: Module = Module {
    name: "page_folders",
    actions: &[
        Action { name: "pagefolder.create", run: |c, v| Ok(create(c, parse(v)?)?.view()) },
        Action { name: "pagefolder.rename", run: |c, v| Ok(rename(c, parse(v)?)?.view()) },
        Action { name: "pagefolder.move", run: |c, v| Ok(moved(c, parse(v)?)?.view()) },
        Action { name: "pagefolder.delete", run: |c, v| delete(c, parse(v)?).map(|()| Value::Null) },
        Action { name: "pagefolder.put", run: |c, v| put(c, parse(v)?).map(|()| Value::Null) },
    ],
    ..Module::NONE
};
