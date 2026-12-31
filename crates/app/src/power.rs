//! Invalidate the current session even when Windows sleeps for less than the poll timeout.
use std::sync::atomic::{AtomicU64, Ordering};
use windows_sys::Win32::{
    System::Power::{
        DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, HPOWERNOTIFY, PowerRegisterSuspendResumeNotification,
        PowerUnregisterSuspendResumeNotification,
    },
    UI::WindowsAndMessaging::{
        DEVICE_NOTIFY_CALLBACK, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMECRITICAL,
        PBT_APMRESUMESUSPEND, PBT_APMSUSPEND,
    },
};

static GENERATION: AtomicU64 = AtomicU64::new(0);

pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

unsafe extern "system" fn on_power_event(
    _: *const std::ffi::c_void,
    event: u32,
    _: *const std::ffi::c_void,
) -> u32 {
    if matches!(
        event,
        PBT_APMSUSPEND | PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMECRITICAL | PBT_APMRESUMESUSPEND
    ) {
        GENERATION.fetch_add(1, Ordering::Relaxed);
    }
    0
}

pub struct Notifications(HPOWERNOTIFY);

impl Notifications {
    pub fn register() -> Option<Self> {
        let mut parameters = DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
            Callback: Some(on_power_event),
            Context: std::ptr::null_mut(),
        };
        let mut handle = std::ptr::null_mut();
        // SAFETY: the OS copies the callback and its null context at registration.
        // The callback only touches a static counter, never GPUI or a child handle.
        let result = unsafe {
            PowerRegisterSuspendResumeNotification(
                DEVICE_NOTIFY_CALLBACK,
                (&raw mut parameters).cast(),
                &mut handle,
            )
        };
        if result == 0 {
            Some(Self(handle as HPOWERNOTIFY))
        } else {
            None
        }
    }
}

impl Drop for Notifications {
    fn drop(&mut self) {
        // SAFETY: each successful registration is owned by one Notifications.
        unsafe {
            PowerUnregisterSuspendResumeNotification(self.0);
        }
    }
}
