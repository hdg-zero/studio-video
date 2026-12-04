//! Scene patches of the assistant (`scene-patch:<id>` blocks): SEARCH/REPLACE pairs.

const SEARCH: &str = "<<<<<<< SEARCH\n";
const DIVIDER: &str = "=======\n";
const REPLACE: &str = ">>>>>>> REPLACE";

/// The pairs of a block, in order.
fn pairs(body: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let mut pos = 0;
    while let Some(i) = body[pos..].find(SEARCH) {
        let s = pos + i + SEARCH.len();
        let Some(d) = body[s..].find(DIVIDER).map(|d| s + d) else { break };
        let r = d + DIVIDER.len();
        let Some(e) = body[r..].find(REPLACE).map(|e| r + e) else { break };
        let search = &body[s..d];
        let replace = &body[r..e];
        out.push((search.strip_suffix('\n').unwrap_or(search), replace.strip_suffix('\n').unwrap_or(replace)));
        pos = e + REPLACE.len();
    }
    out
}

fn first_line(s: &str) -> String {
    s.trim().lines().next().unwrap_or_default().chars().take(80).collect()
}

fn locate(source: &str, search: &str) -> Result<(usize, usize), String> {
    if let Some(exact) = source.find(search).filter(|_| !search.is_empty()) {
        if source[exact + 1..].contains(search) {
            return Err(format!("SEARCH ambigu (plusieurs occurrences) : « {} »", first_line(search)));
        }
        return Ok((exact, exact + search.len()));
    }
    // same lines, trailing spaces ignored
    let lines: Vec<&str> = source.split('\n').collect();
    let want: Vec<&str> = search.split('\n').map(str::trim_end).collect();
    let found: Vec<usize> = (0..=lines.len().saturating_sub(want.len()))
        .filter(|&i| i + want.len() <= lines.len())
        .filter(|&i| want.iter().enumerate().all(|(k, w)| lines[i + k].trim_end() == *w))
        .collect();
    if found.len() != 1 {
        return Err(if found.is_empty() {
            format!(
                "SEARCH introuvable dans le fichier : « {} » (recopier exactement les lignes actuelles)",
                first_line(search)
            )
        } else {
            format!("SEARCH ambigu (plusieurs occurrences) : « {} »", first_line(search))
        });
    }
    let offset = |line: usize| lines[..line].iter().map(|l| l.len() + 1).sum::<usize>();
    let start = offset(found[0]);
    let end = (offset(found[0] + want.len())).saturating_sub(1).max(start).min(source.len());
    Ok((start, end))
}

/// Applies SEARCH/REPLACE pairs to a scene. Each SEARCH must occur exactly once; whitespace at the
/// end of lines is ignored, a frequent difference between the model's copy and the file.
pub fn apply_patch(source: &str, body: &str) -> Result<String, String> {
    let pairs = pairs(body);
    if pairs.is_empty() {
        return Err("aucune paire <<<<<<< SEARCH / ======= / >>>>>>> REPLACE reconnue dans le bloc".to_owned());
    }
    let mut out = source.to_owned();
    for (search, replace) in pairs {
        let (start, end) = locate(&out, search)?;
        out = format!("{}{replace}{}", &out[..start], &out[end..]);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn patch(search: &str, replace: &str) -> String {
        format!("<<<<<<< SEARCH\n{search}\n=======\n{replace}\n>>>>>>> REPLACE")
    }

    const SOURCE: &str = "line one\n  bloom.strength = 0.9;   \nline three\n";

    #[test]
    fn replaces_the_matching_lines() {
        assert_eq!(
            apply_patch(SOURCE, &patch("line three", "line 3")).unwrap(),
            "line one\n  bloom.strength = 0.9;   \nline 3\n"
        );
        let search = "  bloom.strength = 0.9;\nline three";
        assert_eq!(
            apply_patch(SOURCE, &patch(search, "  bloom.strength = 1.4;\nline 3")).unwrap(),
            "line one\n  bloom.strength = 1.4;\nline 3\n"
        );
        assert_eq!(apply_patch("a\nb\n", &format!("{}\n{}", patch("a", "A"), patch("b", "B"))).unwrap(), "A\nB\n");
    }

    #[test]
    fn refuses_a_missing_or_ambiguous_search() {
        assert!(apply_patch(SOURCE, &patch("absent", "x")).unwrap_err().contains("introuvable"));
        assert!(apply_patch("x\nx\n", &patch("x", "y")).unwrap_err().contains("ambigu"));
        assert!(apply_patch(SOURCE, "nothing").unwrap_err().contains("aucune paire"));
    }
}
