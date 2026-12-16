//! Workspace limits can only narrow an explicit test request. Cargo has
//! no negative test-target selector. Omit the containing package instead
//! of replacing one workspace invocation with a series of per-crate runs.
use super::*;

pub(super) fn excluded(ctx: &Lab) -> Result<Packages> {
    let Some(settings) = ctx.meta["metadata"]["borrowmap"].get("tests") else {
        return Ok(Packages::new());
    };
    let invalid = || {
        "Invalid workspace.metadata.borrowmap.tests. Use exclude-packages and exclude-targets arrays. See cargo borrowmap help tests.".to_string()
    };
    let mut deny = Packages::new();
    for (field, values) in settings.as_object().ok_or_else(invalid)? {
        let targets = match field.as_str() {
            "exclude-packages" => false,
            "exclude-targets" => true,
            _ => return Err(invalid()),
        };
        for value in values.as_array().ok_or_else(invalid)? {
            let item = value.as_str().ok_or_else(invalid)?;
            let (package, target) = if targets {
                item.split_once('/').ok_or_else(invalid)?
            } else {
                (item, "")
            };
            let Some(p) = list(&ctx.meta["packages"])
                .iter()
                .find(|p| p["name"] == package)
            else {
                return Err(format!("Unknown package {package:?} in workspace.metadata.borrowmap.tests. No tests started."));
            };
            if targets {
                let mut matches = list(&p["targets"])
                    .iter()
                    .filter(|t| t["name"] == target && t["kind"][0] != "custom-build")
                    .peekable();
                if matches.peek().is_none() {
                    return Err(format!("Unknown target {item:?} in workspace.metadata.borrowmap.tests. Use package/target. No tests started."));
                }
                // Unit-only explicitly selects --lib and/or --bins. A
                // namesake unit target still makes the package ineligible.
                if ctx.opt.unit_only
                    && matches.all(|t| matches!(name(&t["kind"][0]), "test" | "bench" | "example"))
                {
                    continue;
                }
            }
            deny.insert(package.to_owned());
        }
    }
    Ok(deny)
}

pub(super) fn announce(ctx: &Lab, count: usize, affected: Option<&Packages>) -> Result<()> {
    let mut selected = selection::requested(ctx, None);
    if let Some(impact) = affected {
        selected.retain(|p| impact.contains(p));
    }
    let protected: Packages = selected.intersection(&excluded(ctx)?).cloned().collect();
    if !ctx.opt.short && !ctx.opt.json {
        let passes = count + 1;
        let size = selected.len() - protected.len();
        if ctx.opt.run.interactive() {
            ctx.opt.run.event(crate::runner::Event::Tests {
                passes,
                count: size,
                protected: protected.into_iter().collect(),
            });
        } else {
            crate::terminal::test_policy(passes, size, &protected);
        }
    }
    Ok(())
}
