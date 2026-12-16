use super::{Invocation, Registry};
mod convert;
mod extract;
mod formatting;
mod inspection;
mod inspection_kts;
mod navigation;
mod review;
pub(super) use navigation::pinpoint;
mod refactor;
mod signature;
pub(super) fn register(registry: &mut Registry) {
    convert::register(registry);
    extract::register(registry);
    formatting::register(registry);
    inspection::register(registry);
    inspection_kts::register(registry);
    navigation::register(registry);
    refactor::register(registry);
    signature::register(registry);
}
