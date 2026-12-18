// SPDX-License-Identifier: GPL-3.0-only
//! Where the pointer is on the screen, for what the window isn't told while something is dragged over it from
//! another program: on Windows the program it comes from holds the pointer until the drop, so the window hears
//! neither its moves nor where it was let go.

/// The pointer's place on the screen, in physical pixels from the top left of the main screen. `None` where the
/// system doesn't say (on Linux the window itself is told while the pointer is over it, if at all).
#[must_use]
pub fn pointer_on_screen() -> Option<(i32, i32)> {
    #[cfg(windows)]
    {
        crate::windows::pointer()
    }
    #[cfg(not(windows))]
    {
        None
    }
}
