//! Small invariants run offline. The optional differential runner feeds
//! arbitrary patterns and their runtime-computed degrees into the same test.
use super::{Matcher, Text};
use std::{
    fmt::Write,
    fs::File,
    io::{BufRead, BufReader},
};

fn outcome(pattern: &str, name: &str) -> String {
    let matcher = Matcher::new(pattern);
    let units: Vec<u16> = name.encode_utf16().collect();
    let text = if name.is_ascii() {
        Text::Ascii(name.as_bytes())
    } else {
        Text::Unicode(&units)
    };
    let mut actual = String::new();
    if let Some((hits, score)) = matcher.evaluate_text(&text) {
        write!(actual, "{}", score.degree).unwrap();
        for span in hits.ranges() {
            write!(actual, ":{}-{}", span.start, span.end).unwrap();
        }
    }
    actual
}

fn check(pattern: &str, name: &str, expected: &str) {
    assert_eq!(
        outcome(pattern, name),
        expected,
        "pattern {pattern:?} in {name:?}"
    );
}

#[test]
fn platform_oracle() -> std::io::Result<()> {
    for (q, name, result) in [
        ("*g𠀀み", "Long𠀀読み名YText", "-8:3-6:7-8"),
        ("*𐐨名", "𐐬查询_𐐨名", "964:0-1:6-8"),
        ("*apiⅷ", "APIⅧ", "1002:0-4"),
        ("*пуеГыукИ", "getUserBalance", "1103:0-8"),
        ("*ß", "Strasse", ""),
        ("*İ", "Index", ""),
        ("*ǅa", "ǅano", ""),
        ("*ǅa", "ǅano Ǆab", "1003:0-2"),
        ("*ǅan", "ǄAB处理ǅano", "1:5-8"),
        ("*ǅa", "πμηǅano处理ǄABⒶ∫", "1:3-5"),
        ("*ǅa", "Ǆǅa", "2:1-3"),
        ("*K", "K", ""),
        ("*K", "k", "1002:0-1"),
        ("*K", "K", ""),
        ("*कच", "कंचन", "993:0-1:2-3"),
        ("*カト", "カナート", ""),
        ("*lookup11", "lookup101", ""),
        ("*lookup1", "lookup10", "1004:0-7"),
        ("*ts", "TimeStamp", "990:0-1:4-5"),
        ("*gHtS", "tagHttpURLService", "90:2-5:10-11"),
        ("*AB字", "ABC漢字", "1083:0-2:4-5"),
        ("*yhfw", "用户服务", "504:0-4"),
        ("*tC", "HttpClient", ""),
        ("*tar*t", "Target", "1001:0-3:5-6"),
        ("*f*oo", "foo", "1004:0-3"),
        ("HT", "HttpConnector", "1052:0-2"),
        ("*io*R", "motionRead", "50:3-5:6-7"),
    ] {
        check(q, name, result);
    }
    if let Some(path) = std::env::var_os("RIVO_TEST_NAME_MATCHES") {
        let mut count = 0;
        let mut mismatches = 0;
        for line in BufReader::new(File::open(path)?).lines() {
            let line = line?;
            let mut fields = line.split('\t');
            let (Some(q), Some(name), Some(result), None) =
                (fields.next(), fields.next(), fields.next(), fields.next())
            else {
                panic!("Invalid reference row {}", count + 1);
            };
            let actual = outcome(q, name);
            if actual != result {
                if mismatches < 16 {
                    eprintln!(
                        "Row {} {q:?} in {name:?}: expected {result:?}, got {actual:?}",
                        count + 1
                    );
                }
                mismatches += 1;
            }
            count += 1;
        }
        assert!(count > 0);
        assert_eq!(mismatches, 0, "Differences in {count} names");
        println!("Verified {count} matcher results, including UTF-16 ranges and degrees");
    }
    Ok(())
}

#[test]
fn repeated_suffixes_and_long_literals_have_bounded_paths() {
    let stem = "QQQQq".repeat(15);
    let text = format!("{stem}Reader");
    assert!(Matcher::new(&format!("*{stem}R")).evaluate(&text).is_some());
    assert!(
        Matcher::new(&format!("*{stem}er"))
            .evaluate(&text)
            .is_none()
    );
    let long = "aB".repeat(1024);
    let pattern = Matcher::new(&format!("*{long}x"));
    assert!(pattern.evaluate(&format!("{long}{long}x")).is_some());
    assert!(pattern.evaluate(&format!("{long}Cx")).is_none());
}

// Observed via tools/compat/navigation/reference/direct.py on IU-263.8311.190.
#[test]
fn substring_branch_counts_utf16_units_and_keeps_consumed_wildcards() {
    for (n, pattern, name, result) in [
        (99, "B", "1B", "1043:0-99:100-101"),
        (100, "B", "1B", ""),
        (100, "B", "Yb", ""),
        (100, "B", "*B", "1004:0-102"),
        (100, "B", " B", "1004:0-102"),
        (100, "B", " ", "1004:0-101"),
        (100, "B", "*", "1004:0-101"),
        (100, "B* ", "B", "1054:0-101"),
    ] {
        let stem = "x".repeat(n);
        check(
            &format!("{stem}{pattern}"),
            &format!("{stem}{name}"),
            result,
        );
    }
    check(&"*".repeat(100), "a", "0");
    check(&"*".repeat(101), "a", "");
    check(&" ".repeat(100), " ", "1004:0-1");
    check(&" ".repeat(101), " ", "");
}

#[test]
fn terminal_space_matches_the_next_space_unless_the_tail_is_a_capital_or_digit() {
    for (q, name, result) in [
        (" ", "abc def", "2:3-4"),
        ("a ", "a b", "1004:0-2"),
        ("a ", "abc def", "1003:0-1:3-4"),
        ("A ", "abc def", "1001:0-1"),
        ("f ", "foo", ""),
        ("Foo ", "Foo Bar", "1053:0-4"),
        ("aA ", "aAb", "1053:0-2"),
    ] {
        check(q, name, result);
    }
}
