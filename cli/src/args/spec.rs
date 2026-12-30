//! Shared public vocabulary for option validation, suggestions and shell
//! adapters. The adapters never run a command while completing a word.
pub const COMMANDS: &str = "check show diff apply undo audit report cache clean help completions";
pub const TOPICS: &str =
    "all check tui inspector filters show diff apply undo audit matrix report tests profiles cache clean completions";
pub const GENERAL: &str = "--help -h --manifest-path";
pub const OUTPUT: &str = "--plain --tui --inspector --open --html --json --summary --format --profile --no-tests --verify-tests --test-scope --test-timeout --unit-only --low-storage --cache-mib --version -V";
pub const SELECTION: &str = "--package -p --workspace --exclude --all-targets --lib --bin --bins --example --examples --test --bench --benches --target --features -F --all-features --no-default-features --offline --locked --frozen";
pub const AUDIT: &str = "--diff --public --matrix";
const MATRIX: &str = "--plan --max-configs --max-trials --matrix-timeout";
pub const SHOW: &str = "--report --plain --tui --filter --gaps";
pub const REPORT: &str = "--html --open --redacted --filter";
pub const APPLY: &str = "--report --dry-run";
const CLEAN: &str = "--all --dry-run --forget-undo";
pub const UNDO: &str = "--report --dry-run --forget";
const ARGUMENTS: &str = "--cache-mib --max-configs --max-trials --matrix-timeout --manifest-path --report --filter --format --test-scope --test-timeout --profile --diff --bin --test --example --bench --target --features -F --package -p --exclude";
const SCOPES: &str = "selected affected workspace";

pub fn words() -> impl Iterator<Item = &'static str> {
    [
        COMMANDS, TOPICS, GENERAL, OUTPUT, SELECTION, AUDIT, MATRIX, SHOW, REPORT, APPLY, UNDO,
        CLEAN,
    ]
    .into_iter()
    .flat_map(str::split_whitespace)
}

pub fn takes_value(flag: &str) -> bool {
    ARGUMENTS.split_whitespace().any(|word| word == flag)
}

pub fn completion(adapter: &str) -> String {
    let mut common = include_str!("completion/common.sh").to_owned();
    for (key, value) in [
        ("@commands@", COMMANDS),
        ("@topics@", TOPICS),
        ("@general@", GENERAL),
        ("@output@", OUTPUT),
        ("@selection@", SELECTION),
        ("@audit@", AUDIT),
        ("@matrix@", MATRIX),
        ("@show@", SHOW),
        ("@report@", REPORT),
        ("@apply@", APPLY),
        ("@undo@", UNDO),
        ("@arguments@", ARGUMENTS),
        ("@scopes@", SCOPES),
    ] {
        let value = if matches!(key, "@commands@" | "@arguments@") {
            value.replace(' ', "|")
        } else {
            value.to_owned()
        };
        common = common.replace(key, &value);
    }
    common.replace("@list@", COMMANDS) + adapter
}
