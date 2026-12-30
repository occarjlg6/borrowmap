//! Plain words for findings and fixes. The report keeps the compiler's own
//! terms and stays the authority. This module only translates what a report
//! already says. Anything it does not know keeps its original wording, so a
//! new compiler message is never explained with a guess.
use crate::{
    filter::{primary, string},
    list,
};
use serde_json::Value;

mod advice;
pub use advice::advice;

/// A source line with a few words on what happens there.
pub struct Mark<'a> {
    pub pin: &'a Value,
    pub label: String,
    /// The line that the compiler rejects.
    pub main: bool,
}
pub struct Story<'a> {
    pub title: String,
    pub why: String,
    pub marks: Vec<Mark<'a>>,
}

/// Something worth knowing before saying yes. `warn` marks a real trade-off.
#[derive(Debug, PartialEq, Eq)]
pub struct Note {
    pub warn: bool,
    pub text: String,
}

fn tick(s: &str) -> String {
    format!("`{s}`")
}
fn quoted(s: &str) -> Option<&str> {
    let (_, rest) = s.split_once('`')?;
    rest.split_once('`').map(|(name, _)| name)
}
/// The value a message is about, as it is written in the source. rustc
/// names places, such as `*doc` or `v[_]`. A reader looks for `doc` and `v`.
fn subject(c: &Value) -> Option<String> {
    let name = quoted(string(&c["title"]))?;
    let name = name.trim_start_matches('*').trim_end_matches("[_]");
    (!name.is_empty()).then(|| name.to_owned())
}
fn line(p: &Value) -> u64 {
    p["line"].as_u64().unwrap_or_default()
}
fn label(p: &Value) -> &str {
    string(&p["label"])
}
/// `let name = …` on the line of a pin.
fn binding(p: &Value) -> Option<&str> {
    let text = string(&p["text"]).trim_start().strip_prefix("let ")?;
    let text = text.strip_prefix("mut ").unwrap_or(text);
    let end = text.find(|c: char| !c.is_alphanumeric() && c != '_')?;
    (end > 0 && text[end..].trim_start().starts_with(['=', ':'])).then(|| &text[..end])
}

struct Scene<'a> {
    c: &'a Value,
    head: &'a Value,
    name: String,
    marks: Vec<Mark<'a>>,
}
impl<'a> Scene<'a> {
    fn new(c: &'a Value) -> Self {
        Self {
            c,
            head: primary(c),
            name: subject(c).map_or_else(|| "the value".into(), |s| tick(&s)),
            marks: vec![],
        }
    }
    /// Spans in the file of the error. A line number needs no file name then.
    fn pins(&self) -> impl Iterator<Item = &'a Value> {
        let file = &self.head["file"];
        list(&self.c["pins"])
            .iter()
            .filter(move |p| p["file"] == *file && !string(&p["text"]).trim().is_empty())
    }
    fn role(&self, role: &str) -> Option<&'a Value> {
        self.pins()
            .find(|p| p["role"] == role && !std::ptr::eq(*p, self.head))
    }
    fn labelled(&self, words: &[&str]) -> Option<&'a Value> {
        self.pins()
            .find(|p| !std::ptr::eq(*p, self.head) && words.iter().any(|w| label(p).contains(w)))
    }
    fn mark(&mut self, pin: Option<&'a Value>, label: impl Into<String>) {
        if let Some(pin) = pin {
            let main = std::ptr::eq(pin, self.head);
            // One sentence per line. The rejected line keeps its own words.
            if let Some(old) = self.marks.iter_mut().find(|m| line(m.pin) == line(pin)) {
                if main {
                    *old = Mark {
                        pin,
                        label: label.into(),
                        main,
                    };
                }
                return;
            }
            self.marks.push(Mark {
                pin,
                label: label.into(),
                main,
            });
        }
    }
    fn tell(mut self, title: impl Into<String>, why: impl Into<String>) -> Story<'a> {
        self.marks.sort_by_key(|m| line(m.pin));
        Story {
            title: title.into(),
            why: why.into(),
            marks: self.marks,
        }
    }

    /// The function whose parameter takes the value, from rustc's note.
    fn callee(&self) -> Option<&'a str> {
        let pin = self.labelled(&["in this function", "in this method"])?;
        let at = |field: &str| pin[field].as_u64()?.checked_sub(1).map(|n| n as usize);
        let text = string(&pin["text"]);
        let (from, to) = (at("col")?, at("end_col")?);
        let byte = |n: usize| text.char_indices().nth(n).map(|(i, _)| i);
        let name = text.get(byte(from)?..byte(to).unwrap_or(text.len()))?;
        syn::parse_str::<syn::Ident>(name).is_ok().then_some(name)
    }

    fn gone(mut self) -> Story<'a> {
        let title = string(&self.c["title"]);
        let partial = title.contains("partially");
        let taken = self
            .pins()
            .find(|p| p["role"] == "move" && !label(p).starts_with("move occurs"))
            .or_else(|| self.labelled(&["moved due to", "value moved", "variable moved"]));
        let name = self.name.clone();
        if label(self.head).contains("previous iteration") {
            let why = format!(
                "Line {} gives it away every time, so the next round has nothing left.",
                line(self.head)
            );
            self.mark(Some(self.head), "given away every time");
            return self.tell(
                format!("{name} is gone after the first time around the loop"),
                why,
            );
        }
        let Some(from) = taken else {
            self.mark(Some(self.head), "needed again here");
            return self.tell(format!("{name} is used after it is gone"), "");
        };
        let (a, b) = (line(from), line(self.head));
        let said = label(from);
        let cause = string(&self.c["cause"]);
        // Newer reports name the callee. Otherwise rustc points at its name.
        let call = cause
            .split_once(" takes ownership of ")
            .map(|(f, _)| f)
            .or_else(|| self.callee());
        let again = said.contains("previous iteration") || a >= b;
        let why = if partial {
            format!("Line {a} takes one piece out of it.")
        } else if again {
            format!("Line {a} gives it away every time, so the next round has nothing left.")
        } else if call == Some("drop") {
            format!("`drop` ends it on line {a}.")
        } else if let Some(call) = call {
            format!("`{call}` takes it on line {a} and does not give it back.")
        } else if said.contains("into_iter") {
            format!("The `for` loop on line {a} takes everything out of it.")
        } else if said.contains("closure") || said.contains("coroutine") {
            format!("The closure on line {a} takes it along.")
        } else if said.contains("method call") {
            format!("The call on line {a} uses it up.")
        } else if let Some(new) = binding(from) {
            format!("Line {a} moves it into `{new}`.")
        } else {
            format!("Line {a} takes it.")
        };
        self.mark(
            Some(from),
            match call {
                Some("drop") => "ends here".to_owned(),
                Some(call) => format!("{call} takes it here"),
                None if partial => "one piece is taken here".to_owned(),
                None => "taken here".to_owned(),
            },
        );
        self.mark(Some(self.head), "needed again here");
        let title = if partial {
            format!("Part of {name} is gone after line {a}, but line {b} needs all of it")
        } else if again {
            format!("{name} is gone after the first time around the loop")
        } else {
            format!("{name} is gone after line {a}, but line {b} needs it")
        };
        self.tell(title, why)
    }

    /// Two uses that Rust does not allow at the same time. The words are
    /// for the use that started first, the blocked one and the later one.
    fn clash(mut self, title: String, first: &str, now: &str, later: &str) -> Story<'a> {
        let start = self
            .labelled(&["borrow occurs here", "is borrowed here", "borrow of"])
            .or_else(|| self.labelled(&["borrow occurs due to"]));
        let end = self
            .role("last_use")
            .or_else(|| self.labelled(&["borrow might be used here"]));
        let returned = self.labelled(&["returning this value requires"]);
        let looped = label(self.head).contains("previous iteration");
        let lens = &self.c["lens"];
        // A block can end the use without any code of its own on that line.
        let closing = end.is_some_and(|p| string(&p["text"]).trim_start().starts_with('}'));
        self.mark(start, first);
        self.mark(Some(self.head), now);
        self.mark(
            end.or(returned),
            if closing { "used until here" } else { later },
        );
        let here = line(self.head);
        let why = match (start.map(line), end.map(line)) {
            _ if looped => {
                "Each time around the loop starts a new use before the last one ended.".into()
            }
            _ if returned.is_some() => {
                "What the function returns still points into it, so the first use never ends here."
                    .into()
            }
            (Some(a), Some(z)) if lens["callee"].is_string() && z > a => format!(
                "What `{}` returns still points into it, so the first use lasts until line {z}.",
                string(&lens["callee"])
            ),
            (Some(a), Some(z)) if z >= here && here > a => match start.and_then(binding) {
                Some(user) => format!("`{user}` uses it from line {a} until line {z}."),
                None => format!("The first use starts on line {a} and lasts until line {z}."),
            },
            (Some(a), Some(z)) if z == a && here > a => {
                let text = start.map_or("", |p| string(&p["text"]));
                if ["for ", "while "]
                    .iter()
                    .any(|w| text.trim_start().starts_with(w))
                {
                    format!("Line {a} keeps using it until the loop is over.")
                } else {
                    format!("Line {a} is not done with it yet.")
                }
            }
            (Some(a), _) if a == here => format!("Line {a} does both at the same time."),
            _ => String::new(),
        };
        self.tell(title, why)
    }
}

/// What went wrong, in the order a person needs it.
pub fn story(c: &Value) -> Story<'_> {
    if c["kind"] == "audit" {
        return idea(c);
    }
    let mut s = Scene::new(c);
    let name = s.name.clone();
    let title = string(&c["title"]);
    let head = s.head;
    match string(&c["code"]) {
        "E0382" => s.gone(),
        "E0499" => {
            if label(head).contains("previous iteration") {
                let title = format!("{name} is still in use from the last time around the loop");
                return s.clash(
                    title,
                    "first writer starts",
                    "used again each time",
                    "still needed",
                );
            }
            let title = format!("{name} has two writers at the same time");
            s.clash(
                title,
                "first writer starts",
                "second writer",
                "first writer still needed",
            )
        }
        "E0502" if title.contains("as mutable because") => {
            let title = format!("{name} is changed while something still reads it");
            s.clash(
                title,
                "reading starts",
                "changed here",
                "still reading here",
            )
        }
        "E0502" | "E0503" => {
            let title = format!("{name} is read while something still changes it");
            s.clash(title, "changing starts", "read here", "still changing here")
        }
        "E0505" => {
            let title = format!("{name} is given away while something still uses it");
            s.clash(title, "use starts", "given away here", "still used here")
        }
        "E0506" => {
            let title = format!("{name} gets a new value while something still uses it");
            s.clash(title, "use starts", "changed here", "still used here")
        }
        "E0507" if title.contains("index of") => {
            s.mark(Some(head), "taken here");
            s.tell(
                "An item can't be taken out of a list like this",
                "The list would be left with a hole. Borrow the item or copy it.",
            )
        }
        "E0507" => {
            s.mark(Some(head), "taken here");
            let why = if title.contains("closure") {
                "The closure can run more than once, so it has to keep the value."
            } else {
                "You can look at it here, but it belongs to someone else."
            };
            s.tell(
                format!("{name} is only borrowed here, so it can't be taken away"),
                why,
            )
        }
        "E0515" => {
            s.mark(Some(head), "returned here");
            let what = if title.contains("temporary") || quoted(title).is_none() {
                "a temporary value".into()
            } else {
                name
            };
            s.tell(
                format!("This returns a view into {what}, which is gone when the function ends"),
                "What a function makes disappears with it, unless the function returns the thing itself.",
            )
        }
        "E0597" => {
            let end = s.role("scope_end");
            let later = s.role("last_use");
            s.mark(Some(head), "borrowed here");
            s.mark(
                end,
                format!("{} is gone after this line", name.replace('`', "")),
            );
            s.mark(later, "still needed here");
            let why = end.map_or_else(String::new, |p| {
                format!("Its block ends on line {}.", line(p))
            });
            s.tell(
                format!("{name} is gone while something still needs it"),
                why,
            )
        }
        "E0716" => {
            let later = s.role("last_use");
            s.mark(Some(head), "made here, gone at the end of the line");
            s.mark(later, "still needed here");
            s.tell(
                "A temporary value is gone before it is used",
                format!(
                    "Line {} makes it without giving it a name, so it disappears when the line ends.",
                    line(head)
                ),
            )
        }
        "E0373" => {
            let block = title.starts_with("async");
            s.mark(Some(head), format!("uses {} later", name.replace('`', "")));
            let what = if block { "`async` block" } else { "closure" };
            s.tell(
                format!("The {what} may run after {name} is gone"),
                format!("It only borrows {name}, which disappears when the function ends."),
            )
        }
        "E0521" => {
            let kept = s
                .pins()
                .find(|p| label(p).contains("escapes the"))
                .and_then(|p| quoted(label(p)))
                .map(tick);
            let owner = if title.contains("closure") {
                "closure"
            } else {
                "function"
            };
            s.mark(Some(head), "kept here");
            s.tell(
                format!(
                    "{} is only lent to this {owner}, but something keeps it",
                    kept.unwrap_or_else(|| "The value".into())
                ),
                "Whoever lent it can take it back when the call ends.",
            )
        }
        "E0106" if !cargo_borrowmap::returns_borrow(string(&c["rendered"])) => {
            s.mark(Some(head), "valid for how long?");
            s.tell(
                "Rust can't tell how long this reference stays valid",
                "A type that keeps a reference must not outlive what it points to, so it has to name a lifetime.",
            )
        }
        "E0106" => {
            s.mark(Some(head), "points into what?");
            s.tell(
                "Rust can't tell what the returned reference points into",
                "The first line of the function has to say which input it comes from.",
            )
        }
        "E0596" | "E0594" => {
            let does = if c["code"] == "E0594" {
                "gets a new value"
            } else {
                "is changed"
            };
            s.mark(Some(head), "changed here");
            if title.contains("reference") {
                return s.tell(
                    format!("{name} {does}, but it was only lent for reading"),
                    "A `&` reference can look, not change. Changing needs `&mut`.",
                );
            }
            let made = s.role("suggestion");
            s.mark(made, "made here, without mut");
            s.tell(
                format!("{name} {does}, but it is not marked `mut`"),
                "Rust only lets you change what you mark as changeable.",
            )
        }
        "E0384" => {
            s.mark(Some(head), "second value");
            s.tell(
                format!("{name} gets a second value, but it is not marked `mut`"),
                "Rust only lets you change what you mark as changeable.",
            )
        }
        "E0381" => {
            s.mark(Some(head), "used here");
            s.tell(format!("{name} is used before it has a value"), "")
        }
        "E0277" if title.contains("between threads safely") => {
            s.mark(Some(head), "goes to a thread here");
            let shared = title.contains("shared between");
            let verb = if shared {
                "be shared between threads"
            } else {
                "go to another thread"
            };
            let why = if name.starts_with("`Rc<") {
                "`Rc` counts its users without any protection, so it has to stay in one thread."
            } else {
                "It has no protection against two threads using it at once."
            };
            s.tell(format!("{name} can't {verb}"), why)
        }
        _ if c["kind"] == "send" && title.starts_with("future") => {
            let (held, wait) = (s.role("capture"), s.role("await"));
            s.mark(held, "can't switch threads");
            s.mark(wait, "waits here, still holding it");
            s.mark(Some(head), "asks to switch threads");
            let what = held.and_then(binding).map_or("Something".into(), tick);
            let why = match (held, wait) {
                (Some(a), Some(b)) => format!(
                    "{what} from line {} is still held while line {} waits.",
                    line(a),
                    line(b)
                ),
                _ => String::new(),
            };
            s.tell(
                "This `async` code holds on to something that can't switch threads",
                why,
            )
        }
        "" if title.contains("lifetime may not live long enough") => {
            s.mark(Some(head), "this reference");
            s.tell(
                "A reference may outlive the data it points to",
                "Rust needs a promise that the data stays around long enough.",
            )
        }
        _ => {
            for p in s.pins().collect::<Vec<_>>() {
                if !matches!(string(&p["role"]), "context" | "bound") {
                    s.mark(Some(p), if label(p) == title { "here" } else { label(p) });
                }
            }
            s.tell(sentence(title), string(&c["cause"]))
        }
    }
}

pub fn sentence(s: &str) -> String {
    let mut chars = s.chars();
    chars.next().map_or_else(String::new, |c| {
        c.to_uppercase().chain(chars).collect::<String>()
    })
}

/// A cleanup in code that already compiles.
fn idea(c: &Value) -> Story<'_> {
    let mut s = Scene::new(c);
    let head = s.head;
    let owner = match string(&c["function"]) {
        "" => "This code".into(),
        f => tick(f),
    };
    let title = string(&c["title"]);
    let (function, change) = title
        .split_once(" · ")
        .unwrap_or((string(&c["function"]), title));
    if let Some(call) = title.strip_prefix("Remove explicit ") {
        s.mark(Some(head), "makes the copy");
        return s.tell(
            format!("{owner} makes a copy it doesn't need"),
            format!("`{call}` copies the value. The code compiles without it."),
        );
    }
    let function = tick(function);
    match change {
        "Replace &mut self with &self" | "Borrow self without mut" => {
            s.mark(Some(head), "asks for write access");
            s.tell(
                format!("{function} asks for more than it needs"),
                "It asks for write access with `&mut self`, but it only reads.",
            )
        }
        "Borrow the argument without mut" => {
            s.mark(Some(head), "asks for write access");
            s.tell(
                format!("{function} asks for more than it needs"),
                "It asks for write access with `&mut`, but it only reads.",
            )
        }
        _ => {
            s.mark(Some(head), "");
            s.tell(format!("{function} · {change}"), "")
        }
    }
}

fn between<'a>(s: &'a str, a: &str, b: &str) -> Option<(&'a str, &'a str)> {
    s.strip_prefix(a)?.split_once(b)
}

/// What a fix does, as one thing a person can say yes to.
pub fn fix(c: &Value, f: &Value) -> String {
    let title = string(&f["title"]);
    let name = subject(c).map_or_else(|| "it".into(), |s| tick(&s));
    let edits = list(&f["edits"]);
    let lens = &c["lens"];
    let plain = match string(&f["kind"]) {
        "Signature" => {
            if let Some((call, rest)) = between(title, "Let ", " borrow ") {
                let arg = rest.split(" as ").next().unwrap_or(rest);
                return format!("Let `{call}` borrow `{arg}` instead of taking it");
            }
            match (title, lens["callee"].as_str(), lens["argument"].as_str()) {
                ("Loosen the signature", Some(call), Some(arg)) => {
                    let arg = if arg == "self" { name } else { tick(arg) };
                    return format!(
                        "Tell Rust that the result of `{call}` doesn't point into {arg}"
                    );
                }
                ("Return the owned local directly", ..) => {
                    let what = if name == "it" {
                        "the value".into()
                    } else {
                        name
                    };
                    return format!("Return {what} itself instead of a view into it");
                }
                ("Tie the callback argument to the input slice lifetime", ..) => {
                    "Tell Rust that the closure gets items from the original list"
                }
                ("Consider introducing a named lifetime parameter", ..) => {
                    "Tell Rust that the result points into the inputs"
                }
                _ => match title.split_once(" · ") {
                    Some((_, "Replace &mut self with &self" | "Borrow self without mut")) => {
                        "Ask for read access only"
                    }
                    Some((_, "Borrow the argument without mut")) => "Ask for read access only",
                    _ => return sentence(title),
                },
            }
        }
        "Clone" => match title {
            "Clone the moved value on each iteration" => {
                "Give away a fresh copy each time around the loop"
            }
            "Clone the collection before iterating" => {
                return format!("Loop over a copy of {name}");
            }
            "Copy only the moved field" => "Take a copy of that piece and leave the original whole",
            "Clone before transferring ownership to the closure" => "Give the closure its own copy",
            "Clone the value before the change" | "Clone the optional value" => {
                "Read from a copy, so the original is free to change"
            }
            "Clone the moved value" => "Give away a copy and keep the original",
            _ => return sentence(title),
        },
        "Owned" => match title {
            "Own the result" | "Borrow an owned snapshot" => "Keep your own copy of the result",
            "Return an owned value" => "Return a copy that stands on its own",
            "Capture owned data in the boxed closure" => "Give the closure its own copy",
            _ => return sentence(title),
        },
        "EffectOrder" => match title {
            "Use the value before moving it" => {
                return format!("Use {name} first, then give it away");
            }
            "Move the operation first" => "Swap the order, so the change comes first",
            _ => "Swap the order, so the two uses don't overlap",
        },
        "Order" => "Finish with the first one before starting the second",
        "Delay" => "Read first, then start changing",
        "Borrow" => {
            if title.contains("eborrow") {
                "Lend it for this one use, so you can use it again"
            } else if title.contains("terat") {
                return format!("Loop over {name} without using it up");
            } else if title.contains("pattern") {
                "Look at the value without taking it out"
            } else if string(&c["title"]).contains("partially") {
                "Look at that piece without taking it out"
            } else {
                return format!("Lend {name} instead of giving it away");
            }
        }
        "Binding" => return format!("Mark {name} as changeable with `mut`"),
        "MoveValue" => return format!("Put {name} itself into the box"),
        "Compiler" => "Do what the compiler suggests",
        "Reuse" if title.contains("callback") => "Use the value the closure is given",
        "Reuse" => "Go through the reference you already have",
        "Move" if title.contains("async") => {
            return format!("Let the `async` block take {name} with it");
        }
        "Move" => return format!("Let the closure take {name} with it"),
        "Field" if title == "Update only the field" => {
            "Change the field directly instead of calling the method"
        }
        "Field" => "Work with just that field",
        "Snapshot" => "Read the old value first, then make the change",
        "Drop" => {
            let gone = edits.iter().find_map(|e| {
                let (_, rest) = string(&e["replacement"]).split_once("drop(")?;
                rest.split_once(')').map(|(name, _)| name)
            });
            match gone {
                Some(name) => return format!("Let go of `{name}` earlier"),
                None => "Let go of it earlier",
            }
        }
        "Scope" if title.contains("await") => "Let go of it before waiting",
        "Scope" => "Use it inside a small block, so it ends sooner",
        "Split" => "Split the list into two separate halves",
        "EarlyRead" => "Read the value first, then go on",
        "Combined" => {
            let count = title.split_whitespace().nth(1).unwrap_or("both");
            return format!("Fix {count} problems with one change");
        }
        "Measure" => match between(title, "Read ", " before") {
            Some((what, _)) => return format!("Read `{what}` before it is gone"),
            None => "Read the value before it is gone",
        },
        "Argument" => "Work out the value first, then make the call",
        "Take" => "Take it out and leave an empty one behind",
        "Disjoint" => "Ask for both items in one step",
        "Retain" => "Let `retain` remove the entries for you",
        "Entry" => "Look up and add in one step",
        "Initialize" => "Fill in the value once, then use it",
        "Arc" => "Share it with `Arc`, which is made for threads",
        "ThreadScope" => "Wait for the threads before the function ends",
        "Temporary" => "Give the temporary value a name, so it stays",
        "Lookup" => "Find the position first, then borrow the item",
        "RemoveCopy" => match title.strip_prefix("Remove explicit ") {
            Some(call) => {
                return match string(&c["function"]) {
                    "" => format!("Remove `{call}`"),
                    owner => format!("Remove `{call}` in `{owner}`"),
                };
            }
            None => "Remove the copy",
        },
        _ => return sentence(title),
    };
    plain.to_owned()
}

/// Trade-offs of a fix, the important ones first. A warning always gets a
/// place. Where the engine asks for a careful look, there is at least one.
pub fn notes(c: &Value, f: &Value) -> Vec<Note> {
    let mut notes = vec![];
    let mut add = |warn: bool, text: String| {
        if warn || notes.len() < 2 {
            notes.push(Note { warn, text });
        }
    };
    let cost = string(&f["cost"]);
    let title = string(&f["title"]);
    if cost.contains("generated file") {
        add(
            true,
            "A tool writes this file, and may undo the change.".into(),
        );
    }
    if let Some(warning) = list(&f["new_warnings"])
        .iter()
        .find(|w| w["code"] != "dead_code")
        .and_then(|w| w["message"].as_str())
    {
        add(true, format!("The compiler then warns: {warning}"));
    }
    if f["dimensions"]["api"] == "Public API · workspace only" {
        let who = match string(&c["lens"]["callee"]) {
            "" => "this function".into(),
            call => tick(call),
        };
        add(
            true,
            format!("Other projects that use {who} may need a change too."),
        );
    }
    let warn = |text: &str| Some((true, text.to_owned()));
    let info = |text: &str| Some((false, text.to_owned()));
    let main = match string(&f["kind"]) {
        "Clone" | "Owned" => info("Makes a copy each time this runs."),
        "EffectOrder" => match between(string(&f["summary_warning"]), "Runs ", " before ") {
            Some((a, b)) => Some((
                true,
                format!("The order changes: `{a}` now runs before `{b}`."),
            )),
            None => warn("Things now happen in a different order."),
        },
        "Delay" => warn("This line now runs a little later than before."),
        "Drop" | "Scope" => warn("It now ends sooner. Check that nothing after it counts on it."),
        "Move" => {
            let what = if title.contains("async") {
                "`async` block"
            } else {
                "closure"
            };
            let name = subject(c).map_or_else(|| "it".into(), |s| tick(&s));
            Some((true, format!("After this, only the {what} can use {name}.")))
        }
        "Take" => warn("The original is empty afterwards."),
        "Arc" => warn("Each share costs a little extra time."),
        "ThreadScope" => warn("The function now waits until the threads are done."),
        "Compiler" => Some((true, format!("The compiler's words: {title}"))),
        "EarlyRead" | "Argument" | "Measure" => {
            warn("The value is now read earlier, so a later change to it is not seen.")
        }
        "Disjoint" => warn("The program stops if both positions are the same or out of range."),
        "Field" => warn("Skips whatever else the method does."),
        "Temporary" => warn("The value now lives until the end of the block."),
        "Reuse" => warn("Check that both names stand for the same value."),
        "Lookup" => warn("Check that nothing changes the list in between."),
        "Entry" => info("Makes a key on every lookup, even when the entry is already there."),
        "Combined" if cost.contains("may allocate") => info("Makes a copy each time this runs."),
        "RemoveCopy" if cost.contains("may still allocate") => {
            warn("Shorter code, but maybe not faster. A copy can still happen further on.")
        }
        "RemoveCopy" => info("Saves one copy each time this runs."),
        _ => None,
    };
    if let Some((warn, text)) = main {
        add(warn, text);
    }
    let careful = cargo_borrowmap::actions::permission(f) == "read-first";
    if careful && !notes.iter().any(|n| n.warn) {
        let text = match string(&f["kind"]) {
            "Combined" => "Changes more than one place at once. Look at each of them.",
            _ => f["summary_warning"]
                .as_str()
                .unwrap_or("Look at this change before you say yes."),
        };
        let text = text.to_owned();
        notes.insert(0, Note { warn: true, text });
    }
    notes
}

/// Why BorrowMap shows a change but does not write it.
pub fn by_hand(f: &Value) -> String {
    let advice = string(&f["advisory"]);
    if advice.starts_with("Public signature") {
        return "Other projects may call this function, and BorrowMap can't check those.".into();
    }
    if advice.starts_with("Private signature") {
        return "It can change which function Rust picks, and a test may not notice. Look at the places that call it.".into();
    }
    if advice.starts_with("[dead_code]") {
        return "Nothing would call the skipped method any more. Check that you don't need what else it does.".into();
    }
    if !advice.is_empty() {
        return advice.to_owned();
    }
    let result = tests(&f["tests"]);
    if cargo_borrowmap::actions::tests_block(&f["tests"]) {
        return format!("{result} with it.");
    }
    "BorrowMap could not check every part of your project with it.".into()
}

/// The tests in one phrase, for a set of changes that was checked.
pub fn tests(t: &Value) -> String {
    let count = |field: &str| t[field].as_u64().unwrap_or_default();
    let some = |n: u64, verb: &str| match n {
        1 => format!("1 test {verb}{}", if verb == "pass" { "es" } else { "s" }),
        n => format!("{n} tests {verb}"),
    };
    if !t.is_object() {
        return String::new();
    }
    let failed = count("new_failures");
    if failed > 0 {
        return some(failed, "fail");
    }
    if t["timed_out"] == true {
        return "Your tests did not finish in time".into();
    }
    if cargo_borrowmap::actions::tests_block(t) {
        return "Your tests could not run".into();
    }
    let before = list(&t["after_failures"]).len() as u64;
    let passed = count("passed");
    if before > 0 {
        return format!(
            "{}, {} as before",
            some(passed, "pass"),
            some(before, "fail")
        );
    }
    if passed == 0 && !list(&t["custom"]).is_empty() {
        return "Your tests pass".into();
    }
    if passed == 0 {
        return "This project has no tests to run".into();
    }
    if let [p] = list(&t["empty_edited"]) {
        return format!("{}, none of them in {}", some(passed, "pass"), string(p));
    }
    some(passed, "pass")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn moved(label: &str, cause: Value) -> Value {
        json!({"code":"E0382","kind":"move","title":"borrow of moved value: `user`","cause":cause,"pins":[
            {"file":"a.rs","line":6,"role":"move","label":"move occurs because `user` has type `String`","text":"let user = name();"},
            {"file":"a.rs","line":7,"role":"move","label":label,"text":"log_name(user);"},
            {"file":"a.rs","line":8,"role":"conflict","primary":true,"label":"value borrowed here after move","text":"print(user);"},
        ]})
    }

    #[test]
    fn a_moved_value_names_the_taker_and_both_lines() {
        let c = moved(
            "value moved here",
            json!("log_name takes ownership of user on line 7. Line 8 tries to use it again."),
        );
        let s = story(&c);
        assert_eq!(s.title, "`user` is gone after line 7, but line 8 needs it");
        assert_eq!(
            s.why,
            "`log_name` takes it on line 7 and does not give it back."
        );
        let marks: Vec<_> = s
            .marks
            .iter()
            .map(|m| (line(m.pin), &m.label[..], m.main))
            .collect();
        assert_eq!(
            marks,
            [
                (7, "log_name takes it here", false),
                (8, "needed again here", true)
            ]
        );
        let c = moved(
            "value moved here, in previous iteration of loop",
            Value::Null,
        );
        assert!(story(&c).title.contains("first time around the loop"));
    }

    #[test]
    fn readers_and_writers_follow_the_direction_of_the_compiler_message() {
        let mut c = json!({"code":"E0502","kind":"borrow",
            "title":"cannot borrow `*doc` as mutable because it is also borrowed as immutable","pins":[
            {"file":"a.rs","line":3,"role":"origin","label":"immutable borrow occurs here","text":"let title = &doc.title;"},
            {"file":"a.rs","line":4,"role":"conflict","primary":true,"label":"mutable borrow occurs here","text":"doc.visit();"},
            {"file":"a.rs","line":5,"role":"last_use","label":"immutable borrow later used here","text":"show(title);"},
        ]});
        let s = story(&c);
        assert_eq!(s.title, "`doc` is changed while something still reads it");
        assert_eq!(s.why, "`title` uses it from line 3 until line 5.");
        c["title"] =
            json!("cannot borrow `*doc` as immutable because it is also borrowed as mutable");
        assert_eq!(
            story(&c).title,
            "`doc` is read while something still changes it"
        );
        // A span in another file has no line number a reader could look up here.
        c["pins"][0]["file"] = json!("b.rs");
        assert_eq!(story(&c).marks.len(), 2);
        assert_eq!(story(&c).why, "");
    }

    #[test]
    fn a_missing_lifetime_in_a_struct_is_not_explained_with_a_function() {
        let mut c = json!({"code":"E0106","kind":"lifetime","title":"missing lifetime specifier",
            "rendered":"error[E0106]: missing lifetime specifier\nhelp: consider introducing a named lifetime parameter",
            "pins":[{"file":"a.rs","line":2,"primary":true,"role":"conflict","label":"expected named lifetime parameter","text":"    name: &str,"}]});
        let s = story(&c);
        let told = format!("{} {} {}", s.title, s.why, s.marks[0].label);
        assert!(told.contains("this reference stays valid"), "{told}");
        assert!(!told.contains("function") && !told.contains("returned"));
        c["rendered"] = json!("= help: this function's return type contains a borrowed value, but the signature does not say whether it is borrowed from `a` or `b`");
        assert!(story(&c).title.contains("returned reference"));
    }

    #[test]
    fn an_unknown_message_keeps_the_words_of_the_compiler() {
        let c = json!({"code":"E9999","kind":"other","title":"some new rule about `x`","pins":[
            {"file":"a.rs","line":3,"primary":true,"role":"conflict","label":"broken here","text":"x"}]});
        let s = story(&c);
        assert_eq!(s.title, "Some new rule about `x`");
        assert_eq!(s.marks[0].label, "broken here");
        let f = json!({"kind":"Novel","title":"do a new thing"});
        assert_eq!(fix(&c, &f), "Do a new thing");
        assert!(notes(&c, &f).is_empty());
    }

    #[test]
    fn a_trade_off_is_named_and_a_public_change_comes_first() {
        let c = moved("value moved here", Value::Null);
        let f = json!({"kind":"EffectOrder","title":"Use the value before moving it",
            "summary_warning":"Runs print(user) before log_name(user)"});
        assert_eq!(fix(&c, &f), "Use `user` first, then give it away");
        assert_eq!(
            notes(&c, &f),
            [Note {
                warn: true,
                text: "The order changes: `print(user)` now runs before `log_name(user)`.".into()
            }]
        );
        let f = json!({"kind":"Clone","title":"Clone the moved value","cost":"clone · may allocate · generated file",
            "dimensions":{"api":"Public API · workspace only"}});
        let notes = notes(&c, &f);
        assert_eq!(notes.len(), 2);
        assert!(notes.iter().all(|n| n.warn));
    }

    #[test]
    fn a_fix_that_needs_a_careful_look_never_goes_without_a_warning() {
        let c = moved("value moved here", Value::Null);
        for kind in ["Combined", "Clone", "Signature", "Novel", "Drop"] {
            let mut f = json!({"kind":kind,"title":"new","number":1,"check":"ok","edits":[{}],
                "tier":"review","cost":"clone · may allocate","summary_warning":"Mind the gap."});
            let some = notes(&c, &f);
            assert!(some.iter().any(|n| n.warn), "{kind} {some:?}");
            assert_eq!(
                some[0].text == "Mind the gap.",
                !matches!(kind, "Combined" | "Drop")
            );
            f["tier"] = json!("local");
            let calm = notes(&c, &f);
            assert_eq!(calm.iter().any(|n| n.warn), kind == "Drop", "{kind}");
        }
    }

    #[test]
    fn test_results_never_sound_better_than_they_are() {
        let ok = json!({"new_failures":0,"incomplete":false,"passed":2});
        assert_eq!(tests(&ok), "2 tests pass");
        let mut t = ok.clone();
        t["passed"] = json!(0);
        assert_eq!(tests(&t), "This project has no tests to run");
        t["incomplete"] = json!(true);
        assert_eq!(tests(&t), "Your tests could not run");
        t["timed_out"] = json!(true);
        assert_eq!(tests(&t), "Your tests did not finish in time");
        t["new_failures"] = json!(1);
        assert_eq!(tests(&t), "1 test fails");
        let mut t = ok.clone();
        t["after_failures"] = json!(["a::old"]);
        assert_eq!(tests(&t), "2 tests pass, 1 test fails as before");
        let mut t = ok;
        t["empty_edited"] = json!(["stock"]);
        assert_eq!(tests(&t), "2 tests pass, none of them in stock");
        assert_eq!(tests(&Value::Null), "");
    }
}
