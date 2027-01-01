//! The few functions of Carbon that are needed for hotkeys, from `HIToolbox/CarbonEvents.h` and `CarbonEventsCore.h`.

use std::ffi::c_void;

pub type EventRef = *mut c_void;
pub type EventQueueRef = *mut c_void;
pub type EventTargetRef = *mut c_void;
pub type EventHotKeyRef = *mut c_void;
pub type OSStatus = i32;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct EventHotKeyID {
    pub signature: u32,
    pub id: u32,
}

pub const NO_ERROR: OSStatus = 0;
pub const HOTKEY_EXISTS: OSStatus = -9878;
pub const FOREVER: f64 = -1.0;
pub const PRIORITY_STANDARD: i16 = 1;
pub const CLASS_KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
pub const HOTKEY_PRESSED: u32 = 5;
pub const PARAM_DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");
pub const TYPE_HOTKEY_ID: u32 = u32::from_be_bytes(*b"hkid");

pub const COMMAND: u32 = 1 << 8;
pub const SHIFT: u32 = 1 << 9;
pub const OPTION: u32 = 1 << 11;
pub const CONTROL: u32 = 1 << 12;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    pub fn GetCurrentEventQueue() -> EventQueueRef;
    pub fn GetEventDispatcherTarget() -> EventTargetRef;
    pub fn GetEventClass(event: EventRef) -> u32;
    pub fn GetEventKind(event: EventRef) -> u32;
    pub fn ReleaseEvent(event: EventRef);
    pub fn RegisterEventHotKey(
        key: u32,
        modifiers: u32,
        id: EventHotKeyID,
        target: EventTargetRef,
        options: u32,
        hotkey: *mut EventHotKeyRef,
    ) -> OSStatus;
    pub fn UnregisterEventHotKey(hotkey: EventHotKeyRef) -> OSStatus;
    pub fn ReceiveNextEvent(
        types_count: usize,
        types: *const c_void,
        timeout: f64,
        remove_from_queue: u8,
        event: *mut EventRef,
    ) -> OSStatus;
    pub fn CreateEvent(
        allocator: *const c_void,
        class: u32,
        kind: u32,
        time: f64,
        attributes: u32,
        event: *mut EventRef,
    ) -> OSStatus;
    pub fn PostEventToQueue(queue: EventQueueRef, event: EventRef, priority: i16) -> OSStatus;
    pub fn GetEventParameter(
        event: EventRef,
        name: u32,
        wanted_type: u32,
        actual_type: *mut u32,
        size: usize,
        actual_size: *mut usize,
        data: *mut c_void,
    ) -> OSStatus;
    #[cfg(test)]
    pub fn SetEventParameter(event: EventRef, name: u32, kind: u32, size: usize, data: *const c_void) -> OSStatus;
}
