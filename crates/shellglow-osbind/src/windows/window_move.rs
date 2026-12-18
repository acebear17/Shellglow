// SPDX-License-Identifier: GPL-3.0-only
//! A window carried by its title bar.
//!
//! winit hands the carrying to Windows and lets no other start until Windows says the move has ended. When the
//! mouse button is already up by the time Windows looks (a quick flick, a touchpad tap), no move begins and that
//! word never comes, so the window could never be moved again. Telling the window a move has ended, before each
//! new one, clears what winit was waiting for; when nothing was waiting, the window does nothing with it.

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_EXITSIZEMOVE};

/// Tells the window `hwnd` (a window of this program, on this thread) that a move of it has ended.
pub fn window_move_ended(hwnd: isize) {
    // SAFETY: SendMessageW takes any window handle: one that is gone only makes the call fail. WM_EXITSIZEMOVE
    // carries no pointers, and the window's own procedure answers it on this thread before the call returns.
    unsafe { SendMessageW(hwnd as HWND, WM_EXITSIZEMOVE, 0, 0) };
}
