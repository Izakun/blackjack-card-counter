//! Position du curseur de la souris (la capture ne le contient pas : l'interface le redessine).

/// Position du curseur sur le bureau virtuel, en pixels physiques ; `None` si elle est inconnue.
#[must_use]
pub fn cursor_position() -> Option<(i32, i32)> {
    imp::cursor_position()
}

#[cfg(windows)]
mod imp {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

    pub(super) fn cursor_position() -> Option<(i32, i32)> {
        let mut point = POINT::default();
        // SAFETY: `point` est une structure valide, que l'appel remplit.
        unsafe { GetCursorPos(&raw mut point) }
            .ok()
            .map(|()| (point.x, point.y))
    }
}

#[cfg(target_os = "linux")]
mod imp {
    pub(super) use crate::x11::cursor_position;
}

#[cfg(not(any(windows, target_os = "linux")))]
mod imp {
    pub(super) fn cursor_position() -> Option<(i32, i32)> {
        None
    }
}
