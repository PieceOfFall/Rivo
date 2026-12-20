//! JUnitUtil and TestNGUtil apply different gates to the declaring class,
//! the individual test method and configuration methods.
use super::{Resolver, SymbolId};
use rivo_syntax::{Kind, Symbol};

const TESTABLE: &str = "org.junit.platform.commons.annotation.Testable";

fn runnable(class: &Symbol, public: bool) -> bool {
    let abstract_class = class.has_flag("abstract") || class.kind == Kind::Interface;
    !class.is_anonymous()
        && !class.has_flag("private")
        && (!public || class.has_flag("public") || abstract_class)
        && (class.owner.is_none() || class.has_flag("static") || abstract_class)
}

pub(super) fn lifecycle(s: &Symbol) -> bool {
    s.kind == Kind::Method
        && !s.has_flag("abstract")
        && s.has_flag("public")
        && matches!(s.name.as_str(), "suite" | "setUp" | "tearDown")
}

/// JUnit5ImplicitUsageProvider checks the annotation independently of
/// test discovery. Only non-private inner classes get the additional
/// runnable-class path in JUnitUtil.isJUnit5TestClass.
pub(super) fn nested(r: &Resolver<'_>, annotation: &str) -> bool {
    super::meta_matches(r, annotation, |name| name == "org.junit.jupiter.api.Nested")
}

pub(super) fn test(r: &Resolver<'_>, id: SymbolId, annotation: &str, nested_owner: bool) -> bool {
    let s = r.db.symbol(id);
    if s.kind.is_type() {
        return annotation == "org.testng.annotations.Test" && runnable(s, true)
            || annotation == "org.junit.runner.RunWith" && runnable(s, true)
            || annotation == "org.junit.jupiter.api.extension.ExtendWith" && runnable(s, false);
    }
    if s.kind != Kind::Method {
        return false;
    }
    let Some(owner) = r.db.owner_type(id) else {
        return false;
    };
    let class = r.db.symbol(owner);
    if annotation == "org.testng.annotations.Test" {
        return runnable(class, true);
    }
    if s.has_flag("private") || s.has_flag("static") {
        return false;
    }
    if annotation == "org.junit.Test" {
        return s.has_flag("public") && runnable(class, true);
    }
    if s.has_flag("abstract") || !(nested_owner || runnable(class, false)) {
        return false;
    }
    // JUnit 5 discovers user annotations and TestTemplate through
    // @Testable. A coincidentally named Test annotation is insufficient.
    super::meta_matches(r, annotation, |name| name == TESTABLE)
}
