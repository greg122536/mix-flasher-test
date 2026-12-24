//! Setup for the owner's own projects. Adds nothing in the public copy.

/// A button for the catalogue row of `id`, if that project needs setting up on this computer.
pub fn extra(_id: &str) -> Option<gtk::Widget> {
    None
}
