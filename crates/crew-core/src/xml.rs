//! A small XML tree for files from outside. Entities never expand, and size and depth are limited.

use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

use crate::error::{Error, Result, valid};

const MAX_NODES: usize = 3_000_000;
const MAX_DEPTH: usize = 256;

/// An element, or a piece of text when `name` is empty.
struct Item {
    /// Without its prefix.
    name: Box<str>,
    /// Names keep their prefix. Namespace declarations are left out.
    attributes: Vec<(Box<str>, Box<str>)>,
    text: String,
    /// One past the last item inside this one.
    end: usize,
}

/// Every item in reading order, so what an element holds is the run of items behind it.
pub struct Document(Vec<Item>);

#[derive(Clone, Copy)]
pub struct Node<'a> {
    all: &'a [Item],
    index: usize,
}

fn unreadable<E>(_: E) -> Error {
    Error::new(422, "This document can’t be read.")
}

fn element(tag: &BytesStart) -> Result<Item> {
    let mut attributes = vec![];
    for attribute in tag.attributes() {
        let attribute = attribute.map_err(unreadable)?;
        let name = attribute.key.as_ref();
        if name != "xmlns" && !name.starts_with("xmlns:") {
            let value = attribute.normalized_value(XmlVersion::Implicit1_0).map_err(unreadable)?;
            attributes.push((name.into(), value.as_ref().into()));
        }
    }
    Ok(Item { name: tag.local_name().as_ref().into(), attributes, text: String::new(), end: 0 })
}

impl Document {
    pub fn parse(source: &str) -> Result<Self> {
        let mut reader = Reader::from_str(source);
        let (mut items, mut open) = (Vec::<Item>::new(), Vec::<usize>::new());
        // Text and references arrive in pieces that belong together.
        let mut joined = false;
        loop {
            valid(items.len() < MAX_NODES && open.len() <= MAX_DEPTH, "This document is too large.")?;
            let next = items.len();
            let piece = match reader.read_event().map_err(unreadable)? {
                Event::Eof => break,
                // Entities can only be declared here.
                Event::DocType(_) => return Err(unreadable(())),
                Event::Start(tag) => {
                    valid(!open.is_empty() || items.is_empty(), "This document can’t be read.")?;
                    items.push(element(&tag)?);
                    open.push(next);
                    joined = false;
                    continue;
                }
                Event::Empty(tag) => {
                    valid(!open.is_empty() || items.is_empty(), "This document can’t be read.")?;
                    items.push(Item { end: next + 1, ..element(&tag)? });
                    joined = false;
                    continue;
                }
                Event::End(_) => {
                    let start = open.pop().ok_or_else(|| unreadable(()))?;
                    items[start].end = next;
                    joined = false;
                    continue;
                }
                Event::Text(text) => text.xml_content(XmlVersion::Implicit1_0).into_owned(),
                Event::CData(text) => text.xml_content(XmlVersion::Implicit1_0).into_owned(),
                Event::GeneralRef(name) => match name.resolve_char_ref().map_err(unreadable)? {
                    Some(c) => c.to_string(),
                    None => {
                        let name = name.xml_content(XmlVersion::Implicit1_0);
                        let known = quick_xml::escape::resolve_xml_entity(&name);
                        known.ok_or_else(|| unreadable(()))?.to_string()
                    }
                },
                _ => continue,
            };
            if open.is_empty() {
                valid(piece.trim().is_empty(), "This document can’t be read.")?;
            } else if joined {
                items[next - 1].text += &piece;
            } else {
                items.push(Item { name: "".into(), attributes: vec![], text: piece, end: next + 1 });
                joined = true;
            }
        }
        valid(open.is_empty() && !items.is_empty(), "This document can’t be read.")?;
        Ok(Self(items))
    }

    pub fn root(&self) -> Node<'_> {
        Node { all: &self.0, index: 0 }
    }
}

impl<'a> Node<'a> {
    fn item(self) -> &'a Item {
        &self.all[self.index]
    }

    pub fn is_text(self) -> bool {
        self.item().name.is_empty()
    }

    pub fn name(self) -> &'a str {
        &self.item().name
    }

    pub fn attributes(self) -> impl Iterator<Item = (&'a str, &'a str)> {
        self.item().attributes.iter().map(|(name, value)| (&**name, &**value))
    }

    /// An attribute by its full name, with the prefix if it has one.
    pub fn attribute(self, name: &str) -> Option<&'a str> {
        self.attributes().find(|(known, _)| *known == name).map(|(_, value)| value)
    }

    /// The text of a text item, or the text an element starts with.
    pub fn text(self) -> &'a str {
        if self.is_text() {
            return &self.item().text;
        }
        self.all.get(self.index + 1).filter(|_| self.index + 1 < self.item().end).map_or("", |first| &first.text)
    }

    /// This item and everything inside it, in reading order.
    pub fn descendants(self) -> impl Iterator<Item = Node<'a>> {
        (self.index..self.item().end).map(move |index| Node { index, ..self })
    }

    /// The elements with one of these names, without looking inside a match. Nested copies would
    /// repeat the same text once per level.
    pub fn outermost(self, names: &'static [&'static str]) -> impl Iterator<Item = Node<'a>> {
        let mut index = self.index;
        std::iter::from_fn(move || {
            while index < self.item().end {
                let node = Node { index, ..self };
                if names.contains(&node.name()) {
                    index = node.item().end;
                    return Some(node);
                }
                index += 1;
            }
            None
        })
    }

    /// The elements directly inside this one.
    pub fn children(self) -> impl Iterator<Item = Node<'a>> {
        let end = self.item().end;
        let node = move |index| (index < end).then_some(Node { index, ..self });
        let first = if self.is_text() { None } else { node(self.index + 1) };
        std::iter::successors(first, move |last| node(last.item().end)).filter(|node| !node.is_text())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tree_keeps_order_names_and_joined_text() {
        let source = r#"<?xml version="1.0"?><w:a xmlns:w="x" r:id="7" id="8"><!-- no --><b>1 &lt; &#50;<![CDATA[ & 3]]></b>mid<c><b/>end</c></w:a>"#;
        let document = Document::parse(source).unwrap();
        let root = document.root();
        assert_eq!((root.name(), root.attribute("r:id"), root.attribute("id")), ("a", Some("7"), Some("8")));
        assert_eq!(root.attributes().count(), 2);
        assert_eq!(root.children().map(Node::name).collect::<Vec<_>>(), ["b", "c"]);
        assert_eq!(root.children().next().unwrap().text(), "1 < 2 & 3");
        assert_eq!(root.descendants().filter(|n| n.is_text()).map(Node::text).collect::<Vec<_>>(), ["1 < 2 & 3", "mid", "end"]);
        assert_eq!(root.children().nth(1).unwrap().text(), "");
        assert_eq!(root.descendants().filter(|n| n.name() == "b").count(), 2);
    }

    #[test]
    fn hostile_and_broken_files_are_refused() {
        let deep = "<a>".repeat(MAX_DEPTH + 2);
        for source in ["", "text", "<a>", "<a></b>", "</a>", "<a/><b/>", "<a>&x;</a>", "<!DOCTYPE a><a/>", &deep] {
            assert_eq!(Document::parse(source).err().map(|error| error.status), Some(422), "{}", &source[..source.len().min(20)]);
        }
    }
}
