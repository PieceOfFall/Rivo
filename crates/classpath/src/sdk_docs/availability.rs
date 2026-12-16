//! An installed SDK can be newer than the project's compile target. Apply
//! the same check to the fast source lookup and to the archive fallback,
//! where a full JDK source file contains declarations for the host release.
use crate::source_signature::matching;
use anyhow::Result;
use rivo_core::Budget;
use rivo_java_se::{Platform, generics, is_platform_type};
use rivo_syntax::{Kind, Unit};

pub(crate) fn visible(
    unit: &Unit,
    local: u32,
    release: Option<u16>,
    budget: &Budget,
) -> Result<bool> {
    budget.check()?;
    let Some(level @ 8..=25) = release else {
        return Ok(true);
    };
    let symbol = &unit.symbols[local as usize];
    let owner = if symbol.kind.is_type() {
        local
    } else if let Some(ty) = symbol.owner {
        ty
    } else {
        return Ok(true);
    };
    let name = unit.fqn(owner as usize);
    if !is_platform_type(&name) {
        return Ok(true);
    }
    let Some(class) = generics::class(&name, release) else {
        return Ok(false);
    };
    if symbol.kind.is_type() {
        return Ok(true);
    }
    if matches!(symbol.kind, Kind::Constant | Kind::Field) {
        let since = Platform::default().since(&name, Some(&symbol.name), budget)?;
        return Ok(since.is_none_or(|v| v <= level));
    }
    let member = if symbol.kind == Kind::Constructor {
        "<init>"
    } else {
        symbol.name.as_str()
    };
    // A name or parameter count can hide a post-target overload.
    Ok(class
        .methods(member)
        .filter_map(|method| method.signature())
        .any(|api| {
            api.inputs.len() == symbol.params.len()
                && symbol.params.iter().zip(&api.inputs).all(|(arg, input)| {
                    let formal = format!("{}{}", input.name, "[]".repeat(input.dimensions));
                    matching(unit, &arg.ty, &formal)
                })
        }))
}
