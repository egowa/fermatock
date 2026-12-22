//! 소스에 나란히 적은 한국어·영어 문구를 모두 뽑아, 값이 들어갈 자리가 맞는지와 번역 표(`Lang::rows`)에 빠진 것이 없는지 본다.
//! 새 언어를 더할 때 이 시험을 돌리면 옮겨야 할 문구가 번역 표에 붙여 넣을 꼴로 나온다(docs/11-languages.md 5절).

use std::collections::BTreeSet;
use std::path::Path;
use takt_core::Lang;

type Pair = (String, String);

/// `s`의 맨 앞(빈칸은 건너뜀)이 문자열이면 그 값과 나머지.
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
                c => panic!("이 시험이 모르는 이스케이프: \\{} ({})", c, &body[..body.len().min(60)]),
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
            // `format(`의 `t(`처럼 다른 이름의 끝은 아니다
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

/// 문구가 쓰는 값의 번호들. `{}`는 차례대로.
fn slots(s: &str) -> BTreeSet<usize> {
    let mut next = 0;
    s.split('{')
        .skip(1)
        .map(|part| {
            let slot = part.split_once('}').unwrap_or_else(|| panic!("닫히지 않은 자리: {}", s)).0;
            if slot.is_empty() {
                next += 1;
                return next - 1;
            }
            slot.parse().unwrap_or_else(|_| panic!("{{}}나 {{0}}만 쓸 수 있다: {}", s))
        })
        .collect()
}

#[test]
fn both_languages_use_the_same_values() {
    let pairs = all_pairs();
    assert!(pairs.len() > 250, "문구를 뽑지 못함: {}", pairs.len());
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
        assert!(missing.is_empty(), "{}: 번역 표에 없는 문구 {}개\n{}", lang.id(), missing.len(), missing.join("\n"));
        let unused: Vec<_> = rows.difference(&pairs).collect();
        assert!(unused.is_empty(), "{}: 이제 쓰지 않는 문구 {:?}", lang.id(), unused);
        assert_eq!(rows.len(), lang.rows().len(), "{}: 같은 문구가 두 번 있음", lang.id());
        for (ko, en, out) in lang.rows() {
            assert!(!out.trim().is_empty(), "{}: 비어 있음: {} / {}", lang.id(), ko, en);
            assert_eq!(slots(out), slots(en), "{}: 값이 들어갈 자리가 다름: {}", lang.id(), out);
        }
    }
}
