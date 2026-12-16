//! Java SE calls where callers are expected to use the result. The owner
//! comes from release-specific overload resolution, never a spelling match.
use crate::containers::Family;
use rivo_classpath::Platform;
use rivo_java::ApiMethod;
use std::{collections::HashSet, sync::LazyLock};

// Most methods on these classes produce a useful value. Exceptions below
// include methods writing to a caller-supplied output buffer.
const CLASSES: &[&str] = &[
    "java.lang.String",
    "java.lang.Boolean",
    "java.lang.Byte",
    "java.lang.Character",
    "java.lang.Short",
    "java.lang.Integer",
    "java.lang.Long",
    "java.lang.Float",
    "java.lang.Double",
    "java.lang.Math",
    "java.lang.StrictMath",
    "java.util.stream.Stream",
    "java.util.stream.IntStream",
    "java.util.stream.LongStream",
    "java.util.stream.DoubleStream",
];

struct Selection {
    owners: &'static [&'static str],
    names: &'static [&'static str],
}
const MEMBERS: &[Selection] = &[
    Selection {
        owners: &["java.lang.CharSequence"],
        names: &[
            "chars",
            "codePoints",
            "charAt",
            "length",
            "isEmpty",
            "subSequence",
            "toString",
        ],
    },
    Selection {
        owners: &[
            "java.lang.StringBuilder",
            "java.lang.StringBuffer",
            "java.lang.AbstractStringBuilder",
        ],
        names: &[
            "length",
            "substring",
            "capacity",
            "charAt",
            "indexOf",
            "lastIndexOf",
            "subSequence",
            "toString",
        ],
    },
    Selection {
        owners: &["java.lang.Object"],
        names: &["toString", "equals", "hashCode", "getClass"],
    },
    Selection {
        owners: &["java.util.Objects"],
        names: &["equals", "deepEquals", "toString", "nonNull", "isNull"],
    },
    Selection {
        owners: &["java.io.File"],
        names: &[
            "delete",
            "exists",
            "mkdir",
            "mkdirs",
            "renameTo",
            "createNewFile",
            "canRead",
            "canWrite",
            "isFile",
            "isDirectory",
            "list",
            "listFiles",
            "length",
        ],
    },
    Selection {
        owners: &[
            "java.util.Optional",
            "java.util.OptionalInt",
            "java.util.OptionalLong",
            "java.util.OptionalDouble",
        ],
        names: &["isPresent", "isEmpty", "orElse"],
    },
];

const COLLECTION: &[&str] = &[
    "size",
    "isEmpty",
    "contains",
    "containsAll",
    "get",
    "stream",
    "parallelStream",
    "subList",
    "toArray",
    "toString",
    "hashCode",
    "peek",
];
const MAP: &[&str] = &[
    "size",
    "isEmpty",
    "containsKey",
    "containsValue",
    "keySet",
    "entrySet",
    "values",
];

static NAMES: LazyLock<Option<HashSet<Box<str>>>> = LazyLock::new(|| {
    let mut names = Platform::declared_method_names(CLASSES)?;
    names.extend(
        MEMBERS
            .iter()
            .flat_map(|policy| policy.names.iter().copied())
            .map(Box::from),
    );
    names.extend(COLLECTION.iter().chain(MAP).copied().map(Box::from));
    Some(names)
});

pub(super) fn possible(name: &str) -> bool {
    NAMES.as_ref().is_none_or(|names| names.contains(name))
}

pub(super) fn check(api: &ApiMethod, release: Option<u16>) -> Option<&str> {
    let owner = api.owner.as_str();
    let name = api.name.as_str();
    let arity = api.params.len();
    let checked = if CLASSES.contains(&owner) {
        match owner {
            "java.lang.String" => name != "getChars" && !(name == "getBytes" && arity == 4),
            "java.lang.Character" => !(name == "toChars" && arity == 3),
            _ => !matches!(name, "forEach" | "forEachOrdered" | "close"),
        }
    } else {
        MEMBERS
            .iter()
            .any(|group| group.owners.contains(&owner) && group.names.contains(&name))
            || (name != "toArray" || arity == 0)
                && (COLLECTION.contains(&name) || MAP.contains(&name))
                && match Family::platform(owner, release) {
                    Some(Family::Collection) => COLLECTION.contains(&name),
                    Some(Family::Map) => MAP.contains(&name),
                    None => false,
                }
    };
    checked.then(|| owner.rsplit('.').next().unwrap_or(owner))
}
