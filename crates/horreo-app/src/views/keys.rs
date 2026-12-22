//! The keys of an action as the interface shows them: read from the bindings, so a hint never
//! disagrees with what the key does.

use gpui_kit::component::kbd::Kbd;
use gpui_kit::*;

/// `Ctrl+T`, or nothing when the action has no key.
pub fn hint(action: &dyn Action, cx: &App) -> Option<String> {
    let bindings = cx.key_bindings();
    let bindings = bindings.borrow();
    let binding = bindings.bindings_for_action(action).next()?;
    let keys: Vec<String> = binding
        .keystrokes()
        .iter()
        .map(|key| Kbd::format(key.inner()))
        .collect();
    Some(keys.join(" "))
}

/// `label (Ctrl+T)` for a tooltip.
pub fn with_hint(label: impl std::fmt::Display, action: &dyn Action, cx: &App) -> SharedString {
    match hint(action, cx) {
        Some(keys) => format!("{label} ({keys})").into(),
        None => label.to_string().into(),
    }
}
