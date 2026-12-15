//! Shared forward and reverse diffs. The caller supplies the original
//! byte ranges with their replacement lengths, in ascending order.
use std::ops::Range;

pub fn unified(file: &str, before: &str, after: &str, edits: &[(Range<usize>, usize)]) -> String {
    if before == after {
        return String::new();
    }
    let mut result = String::new();
    // Split on untouched lines between far-apart edits. A signature
    // and its caller may be thousands of lines apart. Avoid copying
    // the entire intervening source into the report.
    let mut cuts = vec![];
    let mut delta = 0isize;
    for pair in edits.windows(2) {
        let (e, size) = &pair[0];
        delta += *size as isize - e.len() as isize;
        let end = e.end;
        let next = pair[1].0.start;
        let mut breaks = before[end..next].match_indices('\n');
        if let Some((mid, _)) = breaks.nth(1) {
            if breaks.nth(1).is_some() {
                let cut = end + mid + 1;
                cuts.push((cut, cut.checked_add_signed(delta).unwrap()));
            }
        }
    }
    cuts.push((before.len(), after.len()));
    result.push_str(&format!("--- a/{file}\n+++ b/{file}\n"));
    let (mut prev, mut new_prev, mut old_start, mut new_start) = (0, 0, 0, 0);
    for (cut, new_cut) in cuts {
        let old = before[prev..cut].split_inclusive('\n').collect::<Vec<_>>();
        let new = after[new_prev..new_cut]
            .split_inclusive('\n')
            .collect::<Vec<_>>();
        let prefix = old.iter().zip(&new).take_while(|(l, r)| l == r).count();
        let suffix = old[prefix..]
            .iter()
            .rev()
            .zip(new[prefix..].iter().rev())
            .take_while(|(l, r)| l == r)
            .count();
        let first = prefix.saturating_sub(1);
        let trailing = suffix.saturating_sub(1);
        let old_count = old.len() - first - trailing;
        let new_count = new.len() - first - trailing;
        result.push_str(&format!(
            "@@ -{},{old_count} +{},{new_count} @@\n",
            old_start + first + usize::from(old_count > 0),
            new_start + first + usize::from(new_count > 0)
        ));
        for line in &old[first..prefix] {
            row(&mut result, ' ', line);
        }
        changed(
            &mut result,
            &old[prefix..old.len() - suffix],
            &new[prefix..new.len() - suffix],
        );
        for line in &old[old.len() - suffix..old.len() - trailing] {
            row(&mut result, ' ', line);
        }
        old_start += old.len();
        new_start += new.len();
        prev = cut;
        new_prev = new_cut;
    }
    result
}

fn row(result: &mut String, marker: char, s: &str) {
    result.push(marker);
    result.push_str(s);
    if !s.ends_with('\n') {
        result.push_str("\n\\ No newline at end of file\n");
    }
}

// A patch can insert a read before a drop and use it several lines later.
// Keep unchanged operations as context, including releases and awaits.
// Bound the longest-common-subsequence table to 256 KiB. Large independent
// edits have already been separated at untouched lines in unified().
fn changed(out: &mut String, old: &[&str], new: &[&str]) {
    let stride = new.len() + 1;
    let size = (old.len() + 1).saturating_mul(stride);
    if old.len() <= 1 || new.len() <= 1 || size > 65536 {
        for line in old {
            row(out, '-', line);
        }
        for line in new {
            row(out, '+', line);
        }
        return;
    }
    let mut matched = vec![0u32; size];
    for (i, a) in old.iter().enumerate().rev() {
        for (j, b) in new.iter().enumerate().rev() {
            let at = i * stride + j;
            matched[at] = if a == b {
                1 + matched[at + stride + 1]
            } else {
                matched[at + 1].max(matched[at + stride])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < old.len() || j < new.len() {
        let at = i * stride + j;
        if i < old.len() && j < new.len() && old[i] == new[j] {
            row(out, ' ', old[i]);
            i += 1;
            j += 1;
        } else if j == new.len() || i < old.len() && matched[at + stride] >= matched[at + 1] {
            row(out, '-', old[i]);
            i += 1;
        } else {
            row(out, '+', new[j]);
            j += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unchanged_release_is_context_in_both_directions() {
        let a = "let g = lock();\ndrop(g);\nlet b = lock();\n*g + *b";
        let b = "let g = lock();\nlet value = *g;\ndrop(g);\nlet b = lock();\nvalue + *b";
        for (from, to) in [(a, b), (b, a)] {
            let patch = unified("a.rs", from, to, &[(0..from.len(), to.len())]);
            assert!(patch.contains("\n drop(g);\n let b = lock();\n"), "{patch}");
            assert_eq!(patch.matches("No newline at end of file").count(), 2);
        }
    }
    #[test]
    fn either_side_can_end_first_and_repeated_lines_round_trip() {
        for a in ["y\nx\nx\ny\n", "a\nb\nc\n", "a\n", ""] {
            for b in ["a\nb\n", "x\nx\nx\ny\n", "c\nb\na\n", ""] {
                let mut delta = String::new();
                changed(
                    &mut delta,
                    &a.split_inclusive('\n').collect::<Vec<_>>(),
                    &b.split_inclusive('\n').collect::<Vec<_>>(),
                );
                for (exclude, expected) in [('+', a), ('-', b)] {
                    let actual = delta
                        .split_inclusive('\n')
                        .filter(|s| !s.starts_with(exclude))
                        .map(|s| &s[1..])
                        .collect::<String>();
                    assert_eq!(expected, actual);
                }
            }
        }
    }
}
