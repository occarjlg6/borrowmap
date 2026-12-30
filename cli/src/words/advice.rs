//! What a person can do when no fix worked. The report explains this for
//! someone who knows the terms. Each entry says the same in plain words and
//! is found by how the report's sentence starts or by a part of it. `{}` is
//! the first name that the sentence mentions.
use super::*;

const PLAIN: &[(&str, &str)] = &[
    (
        "Record pending additions",
        "Collect the new items in a second list while the loop runs. Add them to `{}` after the loop.",
    ),
    (
        "If the removal decision",
        "Use `retain` on `{}` to keep only the items you want, or remove them after the loop.",
    ),
    (
        "Check whether the two accesses to",
        "Make sure that both places in `{}` are different. Then `split_at_mut` can give you both.",
    ),
    (
        "takes this value on each iteration",
        "If `{}` only reads it, let it borrow with `&`. If every round needs its own, make a copy for each.",
    ),
    (
        "A field of",
        "Let `{}` keep the value itself, not a reference to it.",
    ),
    (
        "needs ownership. If it only reads",
        "If `{}` only reads it, let it borrow with `&`. Otherwise decide which of the two uses gets a copy.",
    ),
    (
        "The closure returns a reference to storage",
        "Let the closure return the value itself, not a reference to it.",
    ),
    (
        "End the scope of",
        "Let `{}` end before the `.await`. Take out what you need first, and ask for it again afterwards.",
    ),
    (
        "Calling an FnOnce callback",
        "This callback can only be called once. To call it again, ask for `FnMut` or `Fn` instead of `FnOnce`.",
    ),
    (
        "The callback returns a borrow of captured data",
        "Let the callback return the value itself, or a part of what it is given.",
    ),
    (
        "requires this argument to live for 'static",
        "`{}` wants something that can stay as long as the program runs. Give it a value of its own, such as a `String`.",
    ),
    (
        "The error originates in generated Rust",
        "A tool wrote this file. Change what the tool reads, for example `build.rs`.",
    ),
    (
        "without initializing the binding",
        "Give it a value on every way that leads to this line.",
    ),
    (
        "Release the guard before .await",
        "Let the lock end before the `.await`. Take out what you need first, and lock again afterwards.",
    ),
    (
        "Inspect captures and values live across",
        "Give the task its own value, or share it with a type made for threads, such as `Arc`.",
    ),
    (
        "A reference cannot outlive its guard",
        "Return a copy of the value. The reference only works while the lock is held.",
    ),
    (
        "The backing storage ends here",
        "Return the value itself, or let the caller pass in the place that keeps it.",
    ),
    (
        "Check what escapes into the closure",
        "Give the closure its own value with `move`, or wait for it before the function ends.",
    ),
    (
        "An early return keeps the loan",
        "Find the position first, for example with `iter().position(...)`. Borrow the item only to return it.",
    ),
    (
        "Iteration holds a shared borrow",
        "Don't change a list while you loop over it. Use `retain` to remove items, or make the changes after the loop.",
    ),
    (
        "Establish that the indices differ",
        "Make sure that both positions are different. Then `split_at_mut` can give you both items.",
    ),
    (
        "Separate the read and update phases",
        "Read what you need first, and make the change after that.",
    ),
    (
        "Check whether the consuming API",
        "Give it away only after the last line that needs it, or lend it with `&`.",
    ),
    (
        "If the API permits borrowing",
        "Give it a value of its own, such as a `String`, instead of a reference.",
    ),
    (
        "A type that keeps a reference needs",
        "Keep a value of its own, for example a `String` instead of a `&str`. To keep the reference, give the type a lifetime, as in `struct User<'a> { name: &'a str }`.",
    ),
    (
        "Check which argument backs the result",
        "Return a value of its own, or say which input the result points into.",
    ),
    (
        "Review the compiler spans",
        "The compiler's own message has the details. Press ? and then C to read it.",
    ),
    (
        "Keep the explicit drop or forget",
        "Take out what you need before the `drop`. Keep the `drop` itself, because a lock could stay held without it.",
    ),
    (
        "Preserve the move of the guard",
        "Take out what you need before it is given away. Lending it instead could keep a lock held.",
    ),
    (
        "could detach a statement from its attribute",
        "Change the whole statement below the `#[...]` line by hand, and check it with and without that setting.",
    ),
];

/// The next step for a problem without a fix.
pub fn advice(c: &Value) -> String {
    let said = string(&c["guidance"]);
    let Some((_, plain)) = PLAIN.iter().find(|(part, _)| said.contains(part)) else {
        return said.to_owned();
    };
    match quoted(said) {
        Some(name) => plain.replace("{}", name),
        None => plain.replace("`{}`", "it"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_entry_still_matches_a_sentence_of_the_report() {
        let source = concat!(
            include_str!("../lab/structural.rs"),
            include_str!("../lab/guards.rs")
        );
        for (part, _) in PLAIN {
            assert_eq!(source.matches(part).count(), 1, "{part}");
        }
    }

    #[test]
    fn names_carry_over_and_an_unknown_sentence_stays_as_it_is() {
        let c = json!({"guidance":"The iterator keeps `rows` borrowed. Record pending additions during the loop."});
        assert_eq!(
            advice(&c),
            "Collect the new items in a second list while the loop runs. Add them to `rows` after the loop."
        );
        let c = json!({"guidance":"Ask `rows` nicely."});
        assert_eq!(advice(&c), "Ask `rows` nicely.");
        assert_eq!(advice(&Value::Null), "");
    }
}
