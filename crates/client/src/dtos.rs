use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

/// A number from a config. Lua gives 5.0 for `10 / 2`, it's sent as 5.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd, Default)]
pub struct Num(pub f64);

/// A number that is meant to be whole. Fractions aren't refused, so a config can pass the result of a division.
pub type Int = Num;

impl Serialize for Num {
    #[allow(clippy::cast_possible_truncation)]
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if self.0.fract() == 0.0 && self.0.abs() < 9e15 {
            serializer.serialize_i64(self.0 as i64)
        } else {
            serializer.serialize_f64(self.0)
        }
    }
}

impl<'de> Deserialize<'de> for Num {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let number = f64::deserialize(deserializer)?;
        if number.is_finite() { Ok(Self(number)) } else { Err(de::Error::custom("expected a finite number")) }
    }
}

#[derive(Debug, Deserialize)]
pub struct PingResponse {
    pub version: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyPressRequest {
    pub keys: Vec<String>,
    pub hold_keys: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration: Option<Num>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TypeTextRequest {
    pub text: String,
    pub key_delay: Num,
    pub key_delay_deviation: Num,
}

#[derive(Debug, Serialize)]
pub struct SetKeyboardLayoutRequest {
    pub layout: String,
}

#[derive(Debug, Serialize)]
pub struct MousePosition {
    pub x: Num,
    pub y: Num,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MouseMoveHumanRequest {
    pub x: Num,
    pub y: Num,
    pub pixels_per_iteration: Num,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delay_between_iterations: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destination_random_x: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destination_random_y: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub curve_intensity: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub curve_intensity_deviation: Option<Num>,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum MouseButton {
    #[default]
    Left,
    Right,
    Middle,
}

#[derive(Debug, Serialize)]
pub struct MouseClickRequest {
    pub button: MouseButton,
}

/// Window or monitor position and size in pixels
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bounds {
    pub x: Int,
    pub y: Int,
    pub width: Int,
    pub height: Int,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GetWindowResponse {
    pub wid: i64,
    pub title: String,
    pub bounds: Bounds,
    pub parent_wid: i64,
    pub opacity: Num,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pid: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct SetWindowPropertiesRequest {
    pub bounds: Bounds,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorInfoResponse {
    pub bounds: Bounds,
    pub work_area: Bounds,
    pub scale: Num,
    pub is_primary: bool,
}

/// In bytes
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessMemory {
    pub working_set_size: Int,
    pub peak_working_set_size: Int,
    pub private_usage: Int,
    pub page_file_usage: Int,
}

/// In 100ns units, `creationTime` is counted from 1601-01-01
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessTimes {
    pub creation_time: i64,
    pub kernel_time: i64,
    pub user_time: i64,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessResponse {
    pub pid: i64,
    pub parent_pid: i64,
    pub path: String,
    pub is_elevated: bool,
    pub thread_count: i64,
    pub memory: ProcessMemory,
    pub times: ProcessTimes,
    pub wids: Vec<i64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchExeRequest {
    pub path: String,
    pub arguments: Vec<String>,
    pub wait_till_finish: bool,
    pub wait_timeout: Num,
}

#[derive(Debug, Deserialize)]
pub struct CreateProcessResponse {
    pub pid: i64,
}

/// Saved file or created folder
#[derive(Debug, Serialize, Deserialize)]
pub struct UploadedFile {
    /// Full path on the remote PC
    pub path: String,
    /// In bytes
    pub size: i64,
}
