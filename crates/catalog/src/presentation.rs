//! What the catalogue shows of a plugin before it is installed: its README and
//! the pictures in it, taken from the reviewed commit.
//!
//! All of it was written by a stranger. The app never receives a page to show,
//! only the few kinds of [`TextBlock`] and [`TextSpan`] below: no HTML, no style,
//! no script, and no picture that would come from another site.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

use bakingcore_api::names::InnerPath;
use base64::{Engine, prelude::BASE64_STANDARD};
use imagesize::ImageType;
use percent_encoding::percent_decode_str;
use pulldown_cmark::{Event, Options, Parser, Tag};
use serde::{Deserialize, Serialize};
use url::Url;

/// Extension of the files that hold a presentation, after the name of the
/// package.
pub const EXTENSION: &str = "readme.json";
/// The largest file accepted, with its pictures written in Base64.
pub const MAX_SIZE: u64 = 10 * 1024 * 1024;
const MAX_TEXT: usize = 64 * 1024;
const MAX_PICTURES: usize = 12;
const MAX_PICTURE: usize = 2 * 1024 * 1024;
const MAX_ALL_PICTURES: usize = 6 * 1024 * 1024;
/// A small file can hold a picture that fills the memory once it is shown.
const MAX_SIDE: usize = 8192;
const MAX_PIXELS: usize = 20_000_000;
/// Lists in quotes in lists... Beyond this, everything is at the same level.
const MAX_DEPTH: usize = 12;

#[derive(Debug, thiserror::Error)]
pub enum PresentationError {
    #[error("the presentation is damaged: {0}")]
    Json(#[from] serde_json::Error),
    #[error("the README is too long: {} KiB at most", MAX_TEXT / 1024)]
    TooLong,
    #[error("the pictures are too large or too many")]
    TooLarge,
    #[error("the picture {0}: {1}")]
    Picture(String, &'static str),
}

/// As it is published. Empty when the plugin has no README.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Presentation {
    /// In Markdown, as the author wrote it.
    text: String,
    /// In Base64, by path in the folder of the plugin.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pictures: BTreeMap<String, String>,
}

/// Where the reviewed code is, for the links to its other files.
#[derive(Debug, Clone, Copy)]
pub struct Place<'a> {
    pub repository: &'a str,
    pub commit: &'a str,
    pub folder: Option<&'a str>,
}

/// A README, ready to be shown.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Readme {
    pub blocks: Vec<TextBlock>,
    /// By the name that the text gives them, as `data:` addresses.
    pub pictures: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum TextBlock {
    Heading {
        level: u8,
        content: Vec<TextSpan>,
    },
    Paragraph {
        content: Vec<TextSpan>,
    },
    Code {
        text: String,
    },
    Quote {
        blocks: Vec<TextBlock>,
    },
    List {
        /// The first number, if the items have one.
        start: Option<u32>,
        items: Vec<Vec<TextBlock>>,
    },
    Table {
        head: Vec<Vec<TextSpan>>,
        rows: Vec<Vec<Vec<TextSpan>>>,
    },
    Rule,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum TextSpan {
    Text {
        text: String,
    },
    Code {
        text: String,
    },
    Strong {
        content: Vec<TextSpan>,
    },
    Emphasis {
        content: Vec<TextSpan>,
    },
    Struck {
        content: Vec<TextSpan>,
    },
    /// The address went through [`web_address`].
    Link {
        address: String,
        content: Vec<TextSpan>,
    },
    /// Only its text can be shown if it is not among the pictures.
    Picture {
        name: String,
        text: String,
    },
    LineBreak,
}

impl Presentation {
    /// Takes the README of a plugin and its pictures. Also tells what will not be
    /// shown, and why.
    pub fn from_folder(folder: &Path) -> (Self, Vec<String>) {
        let mut notes = Vec::new();
        let Some(text) = readme(folder, &mut notes) else {
            return (Self::default(), notes);
        };
        let mut pictures = BTreeMap::new();
        let mut size = 0;
        let mut has_html = false;
        let mut seen = BTreeSet::new();
        for event in parse(&text) {
            let address = match event {
                Event::Start(Tag::Image { dest_url, .. }) => dest_url,
                Event::Start(Tag::HtmlBlock) | Event::InlineHtml(_) => {
                    has_html = true;
                    continue;
                }
                _ => continue,
            };
            if !seen.insert(address.to_string()) {
                continue;
            }
            let taken = inner_path(&address)
                .ok_or("only those in the folder of the plugin are shown")
                .and_then(|path| Ok((read_picture(folder, &path)?, path)));
            match taken {
                Ok((bytes, path)) => {
                    if pictures.contains_key(path.as_str()) {
                        continue;
                    }
                    if pictures.len() == MAX_PICTURES || size + bytes.len() > MAX_ALL_PICTURES {
                        notes.push(format!(
                            "the catalogue will not show the picture {address}: \
                             {MAX_PICTURES} pictures and {} MiB at most",
                            MAX_ALL_PICTURES / 1024 / 1024
                        ));
                        continue;
                    }
                    size += bytes.len();
                    pictures.insert(path.to_string(), BASE64_STANDARD.encode(bytes));
                }
                Err(why) => notes.push(format!(
                    "the catalogue will not show the picture {address}: {why}"
                )),
            }
        }
        if has_html {
            notes.push("the catalogue will not show the HTML of the README".into());
        }
        (Self { text, pictures }, notes)
    }

    /// Refuses what [`from_folder`](Self::from_folder) cannot have made.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, PresentationError> {
        let presentation: Self = serde_json::from_slice(bytes)?;
        if presentation.text.len() > MAX_TEXT {
            return Err(PresentationError::TooLong);
        }
        presentation.decoded()?;
        Ok(presentation)
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>, PresentationError> {
        Ok(serde_json::to_vec(self)?)
    }

    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty()
    }

    /// What the app can show.
    pub fn read(&self, place: Place) -> Result<Readme, PresentationError> {
        let pictures = self.decoded()?.into_iter().map(|(name, kind)| {
            let address = format!("data:{kind};base64,{}", self.pictures[name]);
            (name.to_owned(), address)
        });
        Ok(Readme {
            blocks: blocks(&self.text, place),
            pictures: pictures.collect(),
        })
    }

    /// The type of each picture, from its content.
    fn decoded(&self) -> Result<Vec<(&str, &'static str)>, PresentationError> {
        if self.pictures.len() > MAX_PICTURES {
            return Err(PresentationError::TooLarge);
        }
        let mut size = 0;
        let mut kinds = Vec::new();
        for (name, text) in &self.pictures {
            let wrong = |why| PresentationError::Picture(name.clone(), why);
            let bytes = BASE64_STANDARD
                .decode(text)
                .map_err(|_| wrong("it is not in Base64"))?;
            size += bytes.len();
            if size > MAX_ALL_PICTURES {
                return Err(PresentationError::TooLarge);
            }
            kinds.push((name.as_str(), picture_kind(&bytes).map_err(wrong)?));
        }
        Ok(kinds)
    }
}

/// An address that the browser can be asked to open, written without what makes
/// it look like another. `None` if it is not one of the web.
pub fn web_address(text: &str) -> Option<String> {
    let url = Url::parse(text).ok()?;
    // In `https://github.com@evil.example`, the site is the second one.
    let plain = url.username().is_empty() && url.password().is_none();
    (matches!(url.scheme(), "http" | "https") && url.has_host() && plain).then(|| url.into())
}

fn readme(folder: &Path, notes: &mut Vec<String>) -> Option<String> {
    let mut names: Vec<_> = fs::read_dir(folder)
        .ok()?
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.eq_ignore_ascii_case("README.md"))
        .collect();
    names.sort();
    let Some(name) = names.first() else {
        notes.push("there is no README.md, which the catalogue would show".into());
        return None;
    };
    let mut refuse = |why: &str| {
        notes.push(format!("the catalogue will not show {name}: {why}"));
        None
    };
    let Ok(bytes) = read_inside(folder, name, MAX_TEXT) else {
        return refuse(&PresentationError::TooLong.to_string());
    };
    let Ok(text) = String::from_utf8(bytes) else {
        return refuse("it is not in UTF-8");
    };
    Some(text.trim_start_matches('\u{feff}').to_owned())
}

/// Reads a file of the plugin, and never what a link would lead to outside.
fn read_inside(folder: &Path, path: &str, limit: usize) -> Result<Vec<u8>, &'static str> {
    const ABSENT: &str = "it does not exist";
    let root = folder.canonicalize().map_err(|_| ABSENT)?;
    let path = root.join(path).canonicalize().map_err(|_| ABSENT)?;
    if !path.starts_with(&root) {
        return Err("it is outside the folder of the plugin");
    }
    let metadata = fs::metadata(&path).map_err(|_| ABSENT)?;
    if !metadata.is_file() {
        return Err("it is not a file");
    }
    if metadata.len() > limit as u64 {
        return Err("the file is too large");
    }
    fs::read(path).map_err(|_| "it cannot be read")
}

fn read_picture(folder: &Path, path: &InnerPath) -> Result<Vec<u8>, &'static str> {
    let bytes = read_inside(folder, path.as_str(), MAX_PICTURE)?;
    picture_kind(&bytes)?;
    Ok(bytes)
}

/// Its type, which its content decides and not its name. SVG is refused: it is a
/// document, which can hold much more than a picture.
fn picture_kind(bytes: &[u8]) -> Result<&'static str, &'static str> {
    if bytes.len() > MAX_PICTURE {
        return Err("the file is too large");
    }
    let kind = match imagesize::image_type(bytes) {
        Ok(ImageType::Png) => "image/png",
        Ok(ImageType::Jpeg) => "image/jpeg",
        Ok(ImageType::Webp) => "image/webp",
        Ok(ImageType::Gif) => "image/gif",
        _ => return Err("only PNG, JPEG, WebP and GIF are shown"),
    };
    let size = imagesize::blob_size(bytes).map_err(|_| "the file is damaged")?;
    if size.width.max(size.height) > MAX_SIDE || size.width * size.height > MAX_PIXELS {
        return Err("it has too many pixels");
    }
    Ok(kind)
}

/// The file that a README means, if it is one of the plugin.
fn inner_path(address: &str) -> Option<InnerPath> {
    let end = address.find(['?', '#']).unwrap_or(address.len());
    let path = percent_decode_str(&address[..end]).decode_utf8().ok()?;
    path.strip_prefix("./").unwrap_or(&path).parse().ok()
}

fn parse(text: &str) -> Parser<'_> {
    Parser::new_ext(
        text,
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_GFM,
    )
}

/// Characters that do not show, and can make a text read as another.
fn is_deceptive(character: char) -> bool {
    character.is_control() && !matches!(character, '\n' | '\r' | '\t')
        || matches!(character, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn clean(text: &str) -> String {
    text.chars().filter(|c| !is_deceptive(*c)).collect()
}

fn link(address: &str, place: Place) -> Option<String> {
    if let Some(address) = web_address(address) {
        return Some(address);
    }
    // Another file of the plugin, as it was reviewed.
    let path = inner_path(address)?;
    let mut url = Url::parse(&web_address(place.repository)?).ok()?;
    url.path_segments_mut()
        .ok()?
        .pop_if_empty()
        .extend(["blob", place.commit])
        .extend(
            place
                .folder
                .into_iter()
                .flat_map(|folder| folder.split('/')),
        )
        .extend(path.as_str().split('/'));
    Some(url.into())
}

/// An element whose end was not reached yet.
struct Open<'a> {
    /// `None` when it only leaves its content to what holds it.
    tag: Option<Tag<'a>>,
    blocks: Vec<TextBlock>,
    spans: Vec<TextSpan>,
    items: Vec<Vec<TextBlock>>,
    cells: Vec<Vec<TextSpan>>,
    head: Vec<Vec<TextSpan>>,
    rows: Vec<Vec<Vec<TextSpan>>>,
}

impl<'a> Open<'a> {
    fn new(tag: Option<Tag<'a>>) -> Self {
        Self {
            tag,
            blocks: Vec::new(),
            spans: Vec::new(),
            items: Vec::new(),
            cells: Vec::new(),
            head: Vec::new(),
            rows: Vec::new(),
        }
    }

    fn block(&mut self, block: TextBlock) {
        self.end_paragraph();
        self.blocks.push(block);
    }

    /// The text of a short list is not in a paragraph.
    fn end_paragraph(&mut self) {
        let content = std::mem::take(&mut self.spans);
        if !content.is_empty() {
            self.blocks.push(TextBlock::Paragraph { content });
        }
    }

    fn into_blocks(mut self) -> Vec<TextBlock> {
        self.end_paragraph();
        self.blocks
    }

    fn text(&mut self, added: &str) {
        let added = clean(added);
        if let Some(TextSpan::Text { text }) = self.spans.last_mut() {
            text.push_str(&added);
        } else if !added.is_empty() {
            self.spans.push(TextSpan::Text { text: added });
        }
    }

    /// Gives what it holds to `parent`.
    fn close(mut self, parent: &mut Open, place: Place) {
        let content = std::mem::take(&mut self.spans);
        match self.tag.take() {
            Some(Tag::Paragraph) => {
                if !content.is_empty() {
                    parent.block(TextBlock::Paragraph { content });
                }
            }
            Some(Tag::Heading { level, .. }) => {
                let level = level as u8;
                parent.block(TextBlock::Heading { level, content });
            }
            Some(Tag::CodeBlock(_)) => {
                let text = plain(&content).trim_end().to_owned();
                parent.block(TextBlock::Code { text });
            }
            Some(Tag::BlockQuote(_)) => {
                self.spans = content;
                let blocks = self.into_blocks();
                parent.block(TextBlock::Quote { blocks });
            }
            Some(Tag::List(start)) => {
                let start = start.map(|number| u32::try_from(number).unwrap_or(1));
                let items = self.items;
                parent.block(TextBlock::List { start, items });
            }
            Some(Tag::Item) => {
                self.spans = content;
                parent.items.push(self.into_blocks());
            }
            Some(Tag::Table(_)) => parent.block(TextBlock::Table {
                head: self.head,
                rows: self.rows,
            }),
            Some(Tag::TableHead) => parent.head = self.cells,
            Some(Tag::TableRow) => parent.rows.push(self.cells),
            Some(Tag::TableCell) => parent.cells.push(content),
            Some(Tag::Strong) => parent.spans.push(TextSpan::Strong { content }),
            Some(Tag::Emphasis) => parent.spans.push(TextSpan::Emphasis { content }),
            Some(Tag::Strikethrough) => parent.spans.push(TextSpan::Struck { content }),
            Some(Tag::Link { dest_url, .. }) => match link(&dest_url, place) {
                Some(address) => parent.spans.push(TextSpan::Link { address, content }),
                None => parent.spans.extend(content),
            },
            Some(Tag::Image { dest_url, .. }) => parent.spans.push(TextSpan::Picture {
                name: inner_path(&dest_url).map_or_else(String::new, |path| path.to_string()),
                text: plain(&content),
            }),
            Some(Tag::HtmlBlock) => {}
            _ if self.blocks.is_empty() => parent.spans.extend(content),
            _ => {
                self.spans = content;
                parent.end_paragraph();
                parent.blocks.extend(self.into_blocks());
            }
        }
    }
}

fn blocks(text: &str, place: Place) -> Vec<TextBlock> {
    let mut root = Open::new(None);
    let mut open: Vec<Open> = Vec::new();
    for event in parse(text) {
        let depth = open.len();
        let current = open.last_mut().unwrap_or(&mut root);
        match event {
            Event::Start(tag) => open.push(Open::new((depth < MAX_DEPTH).then_some(tag))),
            Event::End(_) => {
                if let Some(ended) = open.pop() {
                    ended.close(open.last_mut().unwrap_or(&mut root), place);
                }
            }
            Event::Text(text) => current.text(&text),
            Event::Code(text) => current.spans.push(TextSpan::Code { text: clean(&text) }),
            Event::SoftBreak => current.text(" "),
            Event::HardBreak => current.spans.push(TextSpan::LineBreak),
            Event::Rule => current.block(TextBlock::Rule),
            // Its tags are left out, and the text between them is a text.
            _ => {}
        }
    }
    root.into_blocks()
}

fn plain(spans: &[TextSpan]) -> String {
    let texts = spans.iter().map(|span| match span {
        TextSpan::Text { text } | TextSpan::Code { text } | TextSpan::Picture { text, .. } => {
            text.clone()
        }
        TextSpan::Strong { content }
        | TextSpan::Emphasis { content }
        | TextSpan::Struck { content }
        | TextSpan::Link { content, .. } => plain(content),
        TextSpan::LineBreak => " ".into(),
    });
    texts.collect()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const PLACE: Place = Place {
        repository: "https://github.com/a/b",
        commit: "c0",
        folder: Some("plugins/x"),
    };

    fn shown(text: &str) -> Value {
        serde_json::to_value(blocks(text, PLACE)).unwrap()
    }

    fn text(text: &str) -> Value {
        json!({ "type": "text", "text": text })
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        bytes.extend(width.to_be_bytes());
        bytes.extend(height.to_be_bytes());
        bytes.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
        bytes
    }

    #[test]
    fn reads_what_authors_write() {
        assert_eq!(
            shown("# A *b*\n\nOne\ntwo `c`\n\n- x\n- y\n  1. z\n\n| h |\n| --- |\n| **d** |\n"),
            json!([
                { "type": "heading", "level": 1, "content": [
                    text("A "), { "type": "emphasis", "content": [text("b")] }
                ] },
                { "type": "paragraph", "content": [
                    text("One two "), { "type": "code", "text": "c" }
                ] },
                { "type": "list", "start": null, "items": [
                    [{ "type": "paragraph", "content": [text("x")] }],
                    [
                        { "type": "paragraph", "content": [text("y")] },
                        { "type": "list", "start": 1, "items": [
                            [{ "type": "paragraph", "content": [text("z")] }]
                        ] }
                    ]
                ] },
                { "type": "table", "head": [[text("h")]], "rows": [
                    [[{ "type": "strong", "content": [text("d")] }]]
                ] }
            ])
        );
        assert_eq!(
            shown("```html\n<script>\n```\n"),
            json!([{ "type": "code", "text": "<script>" }])
        );
    }

    #[test]
    fn leaves_html_out() {
        assert_eq!(
            shown("<script>alert(1)</script>\n\n<img src=x onerror=alert(1)>\n"),
            json!([])
        );
        assert_eq!(
            shown("a <b onclick=\"x()\">c</b>"),
            json!([{ "type": "paragraph", "content": [text("a c")] }])
        );
        // Written so as to show, it is a text like any other.
        assert_eq!(
            shown("&lt;script&gt;"),
            json!([{ "type": "paragraph", "content": [text("<script>")] }])
        );
    }

    #[test]
    fn only_links_to_the_web() {
        let address = |target: &str| {
            let shown = shown(&format!("[x](<{target}>)"));
            shown[0]["content"][0]["address"]
                .as_str()
                .map(str::to_owned)
        };
        assert_eq!(
            address("https://a.example/b").unwrap(),
            "https://a.example/b"
        );
        assert_eq!(
            address("docs/the guide.md#start").unwrap(),
            "https://github.com/a/b/blob/c0/plugins/x/docs/the%20guide.md"
        );
        // A letter of another alphabet shows as what it is.
        assert_eq!(
            address("https://\u{430}pple.example").unwrap(),
            "https://xn--pple-43d.example/"
        );
        for refused in [
            "javascript:alert(1)",
            "JaVaScRiPt:alert(1)",
            "data:text/html,x",
            "file:///etc/passwd",
            "steam://run/1",
            "https://github.com@evil.example/",
            "//evil.example/x",
            "../../../x",
            "..%2f..%2fx",
            "\\\\evil.example\\x",
            "#start",
        ] {
            assert_eq!(address(refused), None, "{refused}");
        }
    }

    #[test]
    fn removes_characters_that_deceive() {
        assert_eq!(
            shown("a\u{202e}b\u{2066}c\u{7}"),
            json!([{ "type": "paragraph", "content": [text("abc")] }])
        );
    }

    #[test]
    fn stays_flat_when_nested_without_end() {
        for deep in [
            "> ".repeat(20_000) + "end",
            "- ".repeat(20_000) + "end",
            "*a ".repeat(5_000) + &"b*".repeat(5_000),
            "[".repeat(20_000),
        ] {
            let shown = serde_json::to_string(&blocks(&deep, PLACE)).unwrap();
            // Reading it back stops at 128 levels.
            assert!(serde_json::from_str::<Value>(&shown).is_ok());
        }
    }

    #[test]
    fn takes_only_true_pictures_of_the_plugin() {
        let parent = tempfile::tempdir().unwrap();
        fs::write(parent.path().join("secret.png"), png(1, 1)).unwrap();
        let folder = parent.path().join("plugin");
        fs::create_dir_all(folder.join("docs")).unwrap();
        let write = |name: &str, bytes: &[u8]| fs::write(folder.join(name), bytes).unwrap();
        write("docs/a b.png", &png(10, 10));
        write("page.png", b"<html><script>alert(1)</script>");
        write("draw.svg", b"<svg xmlns='http://www.w3.org/2000/svg'/>");
        write("bomb.png", &png(60_000, 60_000));
        let mut large = png(1, 1);
        large.resize(MAX_PICTURE + 1, 0);
        write("large.png", &large);
        let refused = [
            "page.png",
            "draw.svg",
            "bomb.png",
            "large.png",
            "absent.png",
            "../secret.png",
            "https://a.example/x.png",
        ];
        let mut text = String::from("![A](<./docs/a b.png>) ![again](docs/a%20b.png)\n");
        for name in refused {
            text.push_str(&format!("![x]({name})\n"));
        }
        write("README.md", text.as_bytes());

        let (presentation, notes) = Presentation::from_folder(&folder);
        assert_eq!(notes.len(), refused.len(), "{notes:?}");
        let bytes = presentation.to_bytes().unwrap();
        let again = Presentation::from_bytes(&bytes).unwrap();
        assert_eq!(again, presentation);
        let readme = again.read(PLACE).unwrap();
        let [(name, address)] = &readme.pictures.into_iter().collect::<Vec<_>>()[..] else {
            panic!("only one picture was expected");
        };
        assert_eq!(name, "docs/a b.png");
        assert!(address.starts_with("data:image/png;base64,"));

        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("../secret.png", folder.join("link.png")).unwrap();
            write("README.md", b"![x](link.png)");
            let (presentation, notes) = Presentation::from_folder(&folder);
            assert!(presentation.pictures.is_empty());
            assert!(notes[0].contains("outside"), "{notes:?}");
        }
    }

    #[test]
    fn refuses_what_it_did_not_make() {
        let read = |value: Value| Presentation::from_bytes(value.to_string().as_bytes());
        assert!(read(json!({ "text": "" })).unwrap().is_empty());
        assert!(read(json!({ "text": "a".repeat(MAX_TEXT + 1) })).is_err());
        let page = BASE64_STANDARD.encode("<script>");
        assert!(read(json!({ "text": "", "pictures": { "a.png": page } })).is_err());
        let markup = "\"><script>alert(1)</script>";
        assert!(read(json!({ "text": "", "pictures": { "a.png": markup } })).is_err());
    }

    #[test]
    fn does_without_a_readme() {
        let folder = tempfile::tempdir().unwrap();
        let (presentation, notes) = Presentation::from_folder(folder.path());
        assert!(presentation.is_empty());
        assert_eq!(notes.len(), 1);
    }
}
