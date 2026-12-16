//! External Java API annotations. Sorted read-only rows keep a lookup
//! independent of a JVM, the project class path and the installed IDE.
use std::sync::LazyLock;

static ROWS: LazyLock<Vec<&str>> = LazyLock::new(|| {
    include_str!("../data/annotations/index.tsv")
        .lines()
        .collect()
});

pub struct Annotation {
    pub slot: &'static str,
    pub name: &'static str,
    attributes: &'static str,
}

impl Annotation {
    pub fn attributes(&self) -> impl Iterator<Item = (&'static str, &'static str)> {
        let mut parts = self.attributes.split('\t');
        std::iter::from_fn(move || Some((parts.next()?, parts.next()?)))
    }
}

/// Keys are canonical owner names, optionally followed by #member and
/// erased formal arguments. Preserve type variables from the source.
pub fn lookup(key: &str) -> impl Iterator<Item = Annotation> + '_ {
    let start =
        ROWS.partition_point(|line| line.split_once('\t').is_some_and(|(name, _)| name < key));
    ROWS[start..].iter().map_while(move |line| {
        let rest = line.strip_prefix(key)?.strip_prefix('\t')?;
        let (slot, rest) = rest.split_once('\t')?;
        let (name, attributes) = rest.split_once('\t').unwrap_or((rest, ""));
        Some(Annotation {
            slot,
            name,
            attributes,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_respect_owner_signature_and_parameter_index() {
        assert!(
            ROWS.windows(2)
                .all(|rows| rows[0].split('\t').next() <= rows[1].split('\t').next())
        );
        let mut entries = lookup("java.lang.String#substring(int,int)");
        let result = entries.next().unwrap();
        assert_eq!((result.slot, result.name), ("-", "NotNull"));
        let bounds = entries
            .map(|a| (a.slot, a.name, a.attributes().next()))
            .collect::<Vec<_>>();
        assert_eq!(
            bounds,
            vec![
                ("0", "Range", Some(("from", "0"))),
                ("1", "Range", Some(("from", "0")))
            ]
        );
        assert_eq!(lookup("java.lang.String#substring(int)").count(), 2);
        assert_eq!(lookup("java.lang.String#substring").count(), 0);
    }
}
