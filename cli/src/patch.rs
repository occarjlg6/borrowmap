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
        for (marker, rows) in [
            (' ', &old[first..prefix]),
            ('-', &old[prefix..old.len() - suffix]),
            ('+', &new[prefix..new.len() - suffix]),
            (' ', &old[old.len() - suffix..old.len() - trailing]),
        ] {
            for s in rows {
                result.push(marker);
                result.push_str(s);
                if !s.ends_with('\n') {
                    result.push_str("\n\\ No newline at end of file\n");
                }
            }
        }
        old_start += old.len();
        new_start += new.len();
        prev = cut;
        new_prev = new_cut;
    }
    result
}
