//! The installed Rustdoc guide and the actual Cargo help pages share one
//! offline reader. Only built-in text can enter the optional browser file.
use crate::{args, Result};
use cargo_borrowmap::{apply, workspace};
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use std::fmt::Write;
use std::path::Path;
use std::sync::OnceLock;

const SOURCE: &str = include_str!("../README.md");
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Default)]
pub struct Topic {
    pub title: String,
    pub sub: bool,
    pub reference: bool,
    pub blocks: Vec<Block>,
}
pub struct Block {
    pub text: String,
    pub code: bool,
}

impl Topic {
    fn paragraph(&mut self, current: &mut String, code: bool) {
        if !current.trim().is_empty() {
            self.blocks.push(Block {
                text: std::mem::take(current).trim_end().to_owned(),
                code,
            });
        }
        current.clear();
    }
}

pub fn book() -> &'static [Topic] {
    static BOOK: OnceLock<Vec<Topic>> = OnceLock::new();
    BOOK.get_or_init(|| {
        let mut topics = Vec::new();
        let mut topic = Topic::default();
        let mut text = String::new();
        let mut cells = Vec::new();
        let mut row_headers = Vec::new();
        for event in Parser::new_ext(SOURCE, Options::ENABLE_TABLES) {
            match event {
                Event::Start(Tag::Heading { level, .. }) => {
                    topic.paragraph(&mut text, false);
                    if !topic.title.is_empty() {
                        topics.push(topic);
                    }
                    topic = Topic {
                        sub: level == HeadingLevel::H3,
                        ..Topic::default()
                    };
                }
                Event::End(TagEnd::Heading(_)) => topic.title = std::mem::take(&mut text),
                Event::Start(Tag::Item) => {
                    topic.paragraph(&mut text, false);
                    text.push_str("• ");
                }
                Event::End(TagEnd::TableCell) => cells.push(std::mem::take(&mut text)),
                Event::End(TagEnd::TableHead) => {
                    row_headers = std::mem::take(&mut cells);
                }
                Event::End(TagEnd::TableRow) => {
                    for (n, cell) in cells.drain(..).enumerate() {
                        if n > 0 {
                            text.push_str("  ·  ");
                        }
                        if n > 0 && row_headers.len() > 2 {
                            if let Some(heading) = row_headers.get(n) {
                                let _ = write!(text, "{heading}  ");
                            }
                        }
                        text.push_str(&cell);
                    }
                    topic.paragraph(&mut text, false);
                }
                Event::End(TagEnd::CodeBlock) => topic.paragraph(&mut text, true),
                Event::End(TagEnd::Paragraph | TagEnd::Item) => topic.paragraph(&mut text, false),
                Event::SoftBreak => text.push(' '),
                Event::HardBreak => text.push('\n'),
                Event::Text(s) | Event::Code(s) => text.push_str(&s),
                _ => {}
            }
        }
        topic.paragraph(&mut text, false);
        topics.push(topic);
        for name in std::iter::once("help").chain(args::spec::TOPICS.split_whitespace()) {
            if matches!(name, "diff" | "clean") {
                continue;
            } // shared pages
            let title = match name {
                "help" => "Cargo command reference".into(),
                "cache" => "Help · cache and clean".into(),
                "show" => "Help · show and diff".into(),
                _ => format!("Help · {name}"),
            };
            let page = args::help::page(name).expect("all advertised topics have help");
            let blocks = page
                .trim_end()
                .split("\n\n")
                .map(|text| Block {
                    text: text.to_owned(),
                    code: true,
                })
                .collect();
            topics.push(Topic {
                title,
                sub: name != "help",
                reference: true,
                blocks,
            });
        }
        topics
    })
}

pub fn find(title: &str) -> usize {
    let index = book().iter().position(|t| t.title == title);
    debug_assert!(index.is_some(), "Missing guide topic: {title}");
    index.unwrap_or(0)
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// No scripting, external resources, forwarded workspace links or interpolated
/// report fields. The only destinations are numeric anchors on this page.
fn html() -> String {
    let mut out = include_str!("guide.html").replace("@VERSION@", VERSION);
    for (n, t) in book().iter().enumerate() {
        let class = if t.sub { "sub" } else { "chapter" };
        let _ = writeln!(
            out,
            r##"<a class="{class}" href="#s{n}">{}</a>"##,
            escape(&t.title)
        );
    }
    out.push_str("</nav><main>");
    for (n, t) in book().iter().enumerate() {
        let level = if t.sub { 3 } else { 2 };
        let _ = writeln!(
            out,
            r#"<h{level} id="s{n}">{}</h{level}>"#,
            escape(&t.title)
        );
        for b in &t.blocks {
            let tag = if b.code { "pre" } else { "p" };
            let _ = writeln!(out, "<{tag}>{}</{tag}>", escape(&b.text));
        }
    }
    out.push_str("</main></body></html>");
    out
}

/// Explicit browser shortcut only. Never open an existing file without
/// replacing its contents with the installed documentation first.
pub fn browser(root: &Path) -> Result<()> {
    let file = apply::state_directory(root)?.join(format!("borrowmap-{VERSION}-guide.html"));
    workspace::write_private(&file, html().as_bytes())?;
    crate::open(&file)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn print_and_browser_use_the_same_installed_text() {
        let page = html();
        assert!(page.contains(VERSION));
        assert!(page.contains("default-src 'none'"));
        assert!(
            !page.contains("<script") && !page.contains("href=\"http") && !page.contains("<img")
        );
        let sections = book();
        assert!(sections.len() > 80);
        for topic in sections {
            assert!(page.contains(&escape(&topic.title)));
            assert!(
                !topic.blocks.is_empty(),
                "Empty guide page: {}",
                topic.title
            );
            for block in &topic.blocks {
                assert!(page.contains(&escape(&block.text)));
            }
        }
        for name in args::spec::TOPICS.split_whitespace() {
            let help = args::help::page(name).unwrap();
            assert!(
                sections.iter().any(|t| t
                    .blocks
                    .iter()
                    .map(|b| b.text.as_str())
                    .collect::<Vec<_>>()
                    .join("\n\n")
                    == help.trim_end()),
                "{name}"
            );
        }
        assert!(page.contains("fn log_name") && page.contains("cargo borrowmap show r1"));
    }
}
