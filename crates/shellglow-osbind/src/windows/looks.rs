// SPDX-License-Identifier: GPL-3.0-only
//! Settings > Accessibility > Visual effects: "Animation effects" and "Transparency effects".

use crate::looks::SystemLooks;
use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW};

pub(crate) fn read() -> SystemLooks {
    let mut animated: i32 = 1;
    // SAFETY: this question writes one BOOL, for which `animated` has room and lives through the call.
    let read =
        unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut animated).cast(), 0) } != 0;
    let see_through = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey_with_flags(
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Themes\Personalize",
            winreg::enums::KEY_READ,
        )
        .and_then(|key| key.get_value::<u32, _>("EnableTransparency"));
    SystemLooks { less_motion: read && animated == 0, less_transparency: see_through.is_ok_and(|on| on == 0) }
}
