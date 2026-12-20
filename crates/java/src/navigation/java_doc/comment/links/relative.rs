//! Resolve actual anchor destinations before Markdown conversion, as in
//! JavaDocInfoHtmlPrinter.sanitizeHtml. A failed lookup keeps the original
//! URL. Never submit generated Markdown or decoded code to the HTML parser.
use super::{Doc, Kind, Result, SymbolId};

enum Owner {
    Package,
    Source(SymbolId),
    Library(std::sync::Arc<crate::documentation::DocClass>),
}

impl Doc<'_> {
    pub(in crate::navigation::java_doc::comment) fn relative_reference(
        &self,
        href: &str,
    ) -> Result<Option<String>> {
        if href.is_empty() {
            return Ok(None);
        }
        self.budget.check()?;
        let (path, fragment) = href
            .split_once('#')
            .map_or((href, None), |(p, f)| (p, Some(f)));
        let Some((name, owner)) = self.relative_owner(path)? else {
            return Ok(None);
        };
        let target = match fragment {
            Some(fragment) => self
                .anchor(&name, owner, fragment)?
                .unwrap_or_else(|| format!("{name}###{fragment}")),
            None => name,
        };
        Ok(Some(format!("psi_element://{target}")))
    }

    fn relative_owner(&self, path: &str) -> Result<Option<(String, Owner)>> {
        if path.is_empty() {
            let id = self.id;
            let ty = if self.db.symbol(id).kind.is_type() {
                Some(id)
            } else {
                self.db.owner_type(id)
            };
            return Ok(ty.map(|id| (self.db.fqn(id), Owner::Source(id))));
        }
        let Some((mut stem, extension)) = path.rsplit_once('.') else {
            return Ok(None);
        };
        if !(extension.eq_ignore_ascii_case("html") || extension.eq_ignore_ascii_case("htm")) {
            return Ok(None);
        }
        let mut package = self.db.unit(self.id.file).package.as_str();
        while let Some(rest) = stem.strip_prefix("../") {
            if package.is_empty() {
                return Ok(None);
            }
            package = package.rsplit_once('.').map_or("", |(parent, _)| parent);
            stem = rest;
        }
        let mut name = stem.replace('/', ".");
        if !package.is_empty() {
            name = format!("{package}.{name}");
        }
        if let Some(pkg) = name.strip_suffix(".package-summary") {
            return Ok(self
                .doc_package(pkg)?
                .then(|| (pkg.to_owned(), Owner::Package)));
        }
        if name.contains([':', '?']) || name.split('.').any(str::is_empty) {
            return Ok(None);
        }
        for &id in self.db.types_named(&name) {
            if self.library.source_visible(id.file)? {
                return Ok(Some((name, Owner::Source(id))));
            }
        }
        Ok(self
            .library
            .declaration(&name)?
            .map(|decl| (name, Owner::Library(decl))))
    }

    fn anchor(&self, name: &str, owner: Owner, fragment: &str) -> Result<Option<String>> {
        let method = fragment.contains(['-', '(']);
        let part = fragment.split(['-', '(']).next().unwrap_or_default();
        let ctor = part == "<init>";
        let short = name.rsplit('.').next().unwrap_or(name);
        let member = if ctor { short } else { part };
        match owner {
            Owner::Package => {}
            Owner::Source(id) => {
                // getFields/getMethods examines only declarations on the
                // resolved class; inherited members are not local anchors.
                for (i, &candidate) in self.db.named(member).iter().enumerate() {
                    if i % 128 == 0 {
                        self.budget.check()?;
                    }
                    if candidate.file != id.file {
                        continue;
                    }
                    let symbol = self.db.symbol(candidate);
                    if symbol.owner != Some(id.local) {
                        continue;
                    }
                    if !method && matches!(symbol.kind, Kind::Field | Kind::Constant) {
                        return Ok(Some(format!("{name}#{fragment}")));
                    }
                    if method && symbol.kind.callable() {
                        let target = self.method_target(candidate, name);
                        if matches_signature(&target, fragment, symbol.kind == Kind::Constructor) {
                            return Ok(Some(target));
                        }
                    }
                }
            }
            Owner::Library(decl) => {
                if !method && decl.fields.contains_key(fragment) {
                    return Ok(Some(format!("{name}#{fragment}")));
                }
                if method {
                    for m in decl.methods.iter().filter(|m| m.name == member) {
                        let target = m.target(name);
                        if matches_signature(&target, fragment, m.name == short) {
                            return Ok(Some(target));
                        }
                    }
                }
            }
        }
        Ok(None)
    }
}

// JavaDocumentationProvider.getHtmlMethodSignatures tries each of the
// JDK 10, 8 and 5 conventions. The PSI link itself keeps canonical types.
fn matches_signature(target: &str, fragment: &str, constructor: bool) -> bool {
    let Some((_, signature)) = target.split_once('#') else {
        return false;
    };
    let modern = if constructor {
        let Some((_, params)) = signature.split_once('(') else {
            return false;
        };
        format!("<init>({params}")
    } else {
        signature.to_owned()
    };
    fragment == modern.replace(' ', "")
        || fragment
            == signature
                .replace(['(', ')'], "-")
                .replace(", ", "-")
                .replace("[]", ":A")
        || signature == fragment
}
