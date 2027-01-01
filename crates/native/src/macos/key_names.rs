use super::carbon::{COMMAND, CONTROL, OPTION, SHIFT};

/// Numbers from `HIToolbox/Events.h`. They mean places on a US keyboard, so they are the same with every layout.
#[rustfmt::skip]
pub fn key_code(name: &str) -> Option<u32> {
    Some(match name {
        "a" => 0x00, "s" => 0x01, "d" => 0x02, "f" => 0x03, "h" => 0x04, "g" => 0x05, "z" => 0x06, "x" => 0x07,
        "c" => 0x08, "v" => 0x09, "b" => 0x0b, "q" => 0x0c, "w" => 0x0d, "e" => 0x0e, "r" => 0x0f, "y" => 0x10,
        "t" => 0x11, "o" => 0x1f, "u" => 0x20, "i" => 0x22, "p" => 0x23, "l" => 0x25, "j" => 0x26, "k" => 0x28,
        "n" => 0x2d, "m" => 0x2e,
        "1" => 0x12, "2" => 0x13, "3" => 0x14, "4" => 0x15, "5" => 0x17, "6" => 0x16, "7" => 0x1a, "8" => 0x1c,
        "9" => 0x19, "0" => 0x1d,
        "=" => 0x18, "-" => 0x1b, "]" => 0x1e, "[" => 0x21, "'" => 0x27, ";" => 0x29, "\\" => 0x2a, "," => 0x2b,
        "/" => 0x2c, "." => 0x2f, "`" => 0x32,
        "return" => 0x24, "tab" => 0x30, "space" => 0x31, "backspace" => 0x33, "escape" => 0x35, "delete" => 0x75,
        "home" => 0x73, "end" => 0x77, "page_up" => 0x74, "page_down" => 0x79,
        "left" => 0x7b, "right" => 0x7c, "down" => 0x7d, "up" => 0x7e, "menu" => 0x6e,
        "numpad_decimal" => 0x41, "multiply" => 0x43, "add" => 0x45, "clear" => 0x47, "divide" => 0x4b,
        "enter" => 0x4c, "subtract" => 0x4e,
        "numpad_0" => 0x52, "numpad_1" => 0x53, "numpad_2" => 0x54, "numpad_3" => 0x55, "numpad_4" => 0x56,
        "numpad_5" => 0x57, "numpad_6" => 0x58, "numpad_7" => 0x59, "numpad_8" => 0x5b, "numpad_9" => 0x5c,
        "f1" => 0x7a, "f2" => 0x78, "f3" => 0x63, "f4" => 0x76, "f5" => 0x60, "f6" => 0x61, "f7" => 0x62,
        "f8" => 0x64, "f9" => 0x65, "f10" => 0x6d, "f11" => 0x67, "f12" => 0x6f, "f13" => 0x69, "f14" => 0x6b,
        "f15" => 0x71, "f16" => 0x6a, "f17" => 0x40, "f18" => 0x4f, "f19" => 0x50, "f20" => 0x5a,
        _ => return None,
    })
}

pub fn modifier_mask(name: &str) -> Option<u32> {
    Some(match name {
        "alt" | "right_alt" => OPTION,
        "control" | "right_control" => CONTROL,
        "shift" | "right_shift" => SHIFT,
        "win" | "right_win" | "meta" | "right_meta" | "cmd" | "right_cmd" => COMMAND,
        _ => return None,
    })
}
