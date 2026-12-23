//! Collects every Korean/English string pair written side by side in the source, and checks that the value placeholders match
//! and that nothing is missing from the translation tables (`Lang::rows`). When adding a language, running this test prints
//! the strings to translate in a form that can be pasted into a translation table (docs/translating.md).

use std::collections::BTreeSet;
use std::path::Path;
use takt_core::Lang;

type Pair = (String, String);

/// If `s` starts with a string literal (leading whitespace is skipped), its value and the rest.
fn literal(s: &str) -> Option<(String, &str)> {
    let body = s.trim_start().strip_prefix('"')?;
    let mut out = String::new();
    let mut it = body.char_indices();
    while let Some((i, c)) = it.next() {
        match c {
            '"' => return Some((out, &body[i + 1..])),
            '\\' => match it.next()?.1 {
                'n' => out.push('\n'),
                c @ ('"' | '\\') => out.push(c),
                c => panic!("escape this test does not know: \\{} ({})", c, &body[..body.len().min(60)]),
            },
            c => out.push(c),
        }
    }
    None
}

fn pairs_in(src: &str, heads: &[&str], out: &mut BTreeSet<Pair>) {
    let src: String = src.lines().filter(|l| !l.trim_start().starts_with("//")).flat_map(|l| [l, "\n"]).collect();
    for head in heads {
        for (i, _) in src.match_indices(head) {
            // Not the end of another name, like the `t(` in `format(`
            if src[..i].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '-') {
                continue;
            }
            let Some((ko, rest)) = literal(&src[i + head.len()..]) else { continue };
            let Some((en, _)) = rest.trim_start().strip_prefix(',').and_then(literal) else { continue };
            out.insert((ko, en));
        }
    }
}

fn walk(dir: &Path, out: &mut BTreeSet<Pair>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            walk(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            let src = std::fs::read_to_string(&p).unwrap();
            pairs_in(src.split("#[cfg(test)]").next().unwrap(), &["tr!(", "pick(", "msg("], out);
        }
    }
}

fn all_pairs() -> BTreeSet<Pair> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut out = BTreeSet::new();
    for name in ["core", "store", "platform", "service", "app"] {
        walk(&crates.join(name).join("src"), &mut out);
    }
    pairs_in(include_str!("../ui/strings.slint"), &["t(", "f("], &mut out);
    out
}

/// The numbers of the values a string uses. `{}` counts up in order.
fn slots(s: &str) -> BTreeSet<usize> {
    let mut next = 0;
    s.split('{')
        .skip(1)
        .map(|part| {
            let slot = part.split_once('}').unwrap_or_else(|| panic!("unclosed placeholder: {}", s)).0;
            if slot.is_empty() {
                next += 1;
                return next - 1;
            }
            slot.parse().unwrap_or_else(|_| panic!("only {{}} and {{0}} are allowed: {}", s))
        })
        .collect()
}

#[test]
fn both_languages_use_the_same_values() {
    let pairs = all_pairs();
    assert!(pairs.len() > 250, "strings were not collected: {}", pairs.len());
    for (ko, en) in &pairs {
        assert_eq!(slots(ko), slots(en), "{} / {}", ko, en);
    }
}

#[test]
fn translation_tables_are_complete() {
    let pairs = all_pairs();
    for lang in Lang::ALL.iter().filter(|l| !matches!(l, Lang::Ko | Lang::En)) {
        let rows: BTreeSet<Pair> = lang.rows().iter().map(|r| (r.0.to_string(), r.1.to_string())).collect();
        let missing: Vec<String> = pairs.difference(&rows).map(|(ko, en)| format!("    ({:?}, {:?}, \"\"),", ko, en)).collect();
        assert!(missing.is_empty(), "{}: {} strings missing from the translation table\n{}", lang.id(), missing.len(), missing.join("\n"));
        let unused: Vec<_> = rows.difference(&pairs).collect();
        assert!(unused.is_empty(), "{}: strings no longer used {:?}", lang.id(), unused);
        assert_eq!(rows.len(), lang.rows().len(), "{}: the same string appears twice", lang.id());
        for (ko, en, out) in lang.rows() {
            assert!(!out.trim().is_empty(), "{}: empty: {} / {}", lang.id(), ko, en);
            assert_eq!(slots(out), slots(en), "{}: the value placeholders differ: {}", lang.id(), out);
        }
    }
}
