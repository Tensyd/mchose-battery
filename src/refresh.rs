//! Per-user refresh preference and policy. The UI owns the timer; this module
//! never starts a thread or touches the Windows startup entry.

use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, REG_DWORD, RRF_RT_REG_DWORD, RegCloseKey, RegCreateKeyW, RegGetValueW,
    RegSetValueExW,
};

const KEY: &str = r"Software\MC Battery";
const VALUE: &str = "RefreshMode";
pub const BACKGROUND_INTERVAL_MS: u32 = 60_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RefreshMode {
    #[default]
    Foreground,
    Background,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefreshTrigger {
    Foreground,
    BackgroundTimer,
}

impl RefreshMode {
    fn from_value(value: u32) -> Self {
        if value == 1 {
            Self::Background
        } else {
            Self::Foreground
        }
    }

    fn value(self) -> u32 {
        u32::from(self == Self::Background)
    }

    pub fn allows(self, trigger: RefreshTrigger, window_in_foreground: bool) -> bool {
        match trigger {
            RefreshTrigger::Foreground => window_in_foreground,
            RefreshTrigger::BackgroundTimer => self == Self::Background,
        }
    }

    pub fn load() -> Self {
        let mut value = 0_u32;
        let mut size = std::mem::size_of_val(&value) as u32;
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                wide(KEY).as_ptr(),
                wide(VALUE).as_ptr(),
                RRF_RT_REG_DWORD,
                std::ptr::null_mut(),
                (&raw mut value).cast(),
                &mut size,
            )
        };
        if status == ERROR_SUCCESS && size == std::mem::size_of_val(&value) as u32 {
            Self::from_value(value)
        } else {
            Self::default()
        }
    }

    pub fn save(self) -> bool {
        let mut key: HKEY = std::ptr::null_mut();
        let value = self.value().to_le_bytes();
        unsafe {
            if RegCreateKeyW(HKEY_CURRENT_USER, wide(KEY).as_ptr(), &mut key) != ERROR_SUCCESS {
                return false;
            }
            let status = RegSetValueExW(
                key,
                wide(VALUE).as_ptr(),
                0,
                REG_DWORD,
                value.as_ptr(),
                value.len() as u32,
            );
            RegCloseKey(key);
            status == ERROR_SUCCESS
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_and_unrecognized_saved_values_use_foreground() {
        assert_eq!(RefreshMode::default(), RefreshMode::Foreground);
        assert_eq!(RefreshMode::from_value(99), RefreshMode::Foreground);
        for mode in [RefreshMode::Foreground, RefreshMode::Background] {
            assert_eq!(RefreshMode::from_value(mode.value()), mode);
        }
    }

    #[test]
    fn foreground_rejects_hidden_startup_and_stale_timer_ticks() {
        let mode = RefreshMode::Foreground;
        assert!(mode.allows(RefreshTrigger::Foreground, true));
        assert!(!mode.allows(RefreshTrigger::Foreground, false));
        assert!(!mode.allows(RefreshTrigger::BackgroundTimer, false));
        assert!(!mode.allows(RefreshTrigger::BackgroundTimer, true));
    }

    #[test]
    fn background_runs_while_hidden_and_keeps_manual_refresh() {
        let mode = RefreshMode::Background;
        assert!(mode.allows(RefreshTrigger::BackgroundTimer, false));
        assert!(mode.allows(RefreshTrigger::BackgroundTimer, true));
        assert!(mode.allows(RefreshTrigger::Foreground, true));
    }
}
