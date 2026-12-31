//! Remote: keyboard, mouse, windows and processes

use std::time::Duration;

use anyhow::{Result, bail};
use client::{
    Bounds, Int, KeyPressRequest, LaunchExeRequest, MouseButton, MouseClickRequest, MouseMoveHumanRequest,
    MousePosition, Num, SetKeyboardLayoutRequest, SetWindowPropertiesRequest, TypeTextRequest, UploadedFile,
};
use serde::Deserialize;

use crate::api::{Api, Ctx, Data, List, Opts, Pc, Returned};
use crate::flow::calc_deviation;
use crate::keys::Keys;
use crate::upload::{self, FileToUpload};

pub fn register(api: &Api) -> Result<()> {
    api.add("keyPress", key_press)?;
    api.add("typeText", type_text)?;
    api.add("setKeyboardLayout", set_keyboard_layout)?;
    api.add("mouseClick", mouse_click)?;
    api.add("mouseMove", mouse_move)?;
    api.add("mouseMoveLeftClick", mouse_move_left_click)?;
    api.add("focusWindow", focus_window)?;
    api.add("focusProcessWindow", focus_process_window)?;
    api.add("setWindowBounds", set_window_bounds)?;
    api.add("launchExe", launch_exe)?;
    api.add("killExeByName", kill_exe_by_name)?;
    api.add("killExeByPid", kill_exe_by_pid)?;
    api.add("uploadFile", upload_file)
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct KeyPressOpts {
    /// Keys held meanwhile, e.g. "alt" or {"alt", "control"}
    hold_keys: Option<Keys>,
    /// How long the key is down. At least 50
    duration: Option<Int>,
    /// Randomness of `duration`
    duration_deviation: Option<Num>,
}

/// Presses a key, or several keys at once.
async fn key_press(ctx: Ctx, (pc, key, Opts(opts)): (Pc, Keys, Opts<KeyPressOpts>)) -> Result<()> {
    if key.0.is_empty() {
        bail!("no key to press");
    }
    if opts.duration.is_some_and(|d| d.0 < 50.0) {
        bail!("duration should be at least 50");
    }
    let duration = opts.duration.map(|d| calc_deviation(d, opts.duration_deviation));
    let payload = KeyPressRequest { keys: key.0, hold_keys: opts.hold_keys.unwrap_or_default().0, duration };
    ctx.client().keyboard.key_press(&pc, &payload).await
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct TypeTextOpts {
    /// Time between characters. Default 100
    key_delay: Option<Int>,
    /// Randomness of `keyDelay`. Default 0.1
    key_delay_deviation: Option<Num>,
}

/// Types the text character by character.
async fn type_text(ctx: Ctx, (pc, text, Opts(opts)): (Pc, String, Opts<TypeTextOpts>)) -> Result<()> {
    let payload = TypeTextRequest {
        text,
        key_delay: opts.key_delay.unwrap_or(Num(100.0)),
        key_delay_deviation: opts.key_delay_deviation.unwrap_or(Num(0.1)),
    };
    ctx.client().keyboard.type_text(&pc, &payload).await
}

/// Switches the keyboard layout.
///
/// # Arguments
/// * `layout` - Two letter code: "us", "ua", "de"...
async fn set_keyboard_layout(ctx: Ctx, (pc, layout): (Pc, String)) -> Result<()> {
    ctx.client().keyboard.set_layout(&pc, &SetKeyboardLayoutRequest { layout }).await
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct MouseClickOpts {
    /// Default "LEFT"
    button: Option<MouseButton>,
}

/// Clicks where the cursor is now.
async fn mouse_click(ctx: Ctx, (pc, Opts(opts)): (Pc, Opts<MouseClickOpts>)) -> Result<()> {
    ctx.client().mouse.click(&pc, &MouseClickRequest { button: opts.button.unwrap_or_default() }).await
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct MouseMoveOpts {
    /// Default 20
    pixels_per_iteration: Option<Num>,
    /// Higher is slower
    delay_between_iterations: Option<Num>,
    /// Maximum random offset from x in pixels
    destination_random_x: Option<Num>,
    /// Maximum random offset from y in pixels
    destination_random_y: Option<Num>,
    /// How much the path bends
    curve_intensity: Option<Num>,
    /// Makes every path different
    curve_intensity_deviation: Option<Num>,
}

/// Moves the cursor like a human: small steps along a curve.
async fn mouse_move(ctx: Ctx, (pc, x, y, Opts(opts)): (Pc, f64, f64, Opts<MouseMoveOpts>)) -> Result<()> {
    let payload = MouseMoveHumanRequest {
        x: Num(x),
        y: Num(y),
        pixels_per_iteration: opts.pixels_per_iteration.unwrap_or(Num(20.0)),
        delay_between_iterations: opts.delay_between_iterations,
        destination_random_x: opts.destination_random_x,
        destination_random_y: opts.destination_random_y,
        curve_intensity: opts.curve_intensity,
        curve_intensity_deviation: opts.curve_intensity_deviation,
    };
    ctx.client().mouse.mouse_move_human(&pc, &payload).await
}

/// Jumps to the point and left-clicks, without a human-like movement.
async fn mouse_move_left_click(ctx: Ctx, (pc, x, y): (Pc, f64, f64)) -> Result<()> {
    ctx.client().mouse.move_left_click(&pc, &MousePosition { x: Num(x), y: Num(y) }).await
}

/// Brings the window to the front.
///
/// # Arguments
/// * `wid` - Window id
async fn focus_window(ctx: Ctx, (pc, wid): (Pc, i64)) -> Result<()> {
    ctx.client().window.set_window_active(&pc, wid).await
}

/// Focuses the first window of a process.
///
/// # Arguments
/// * `pid` - Process id
async fn focus_process_window(ctx: Ctx, (pc, pid): (Pc, i64)) -> Result<()> {
    // the PC can't focus by pid, so the first (main) window of the process is looked up
    let process = ctx.client().process.get_process_info(&pc, pid).await?;
    match process.wids.first() {
        Some(wid) => ctx.client().window.set_window_active(&pc, *wid).await,
        None => bail!("Unable to focus process {pid} on {pc}, it has no windows"),
    }
}

/// Moves and resizes the window.
async fn set_window_bounds(ctx: Ctx, (pc, wid, Data(bounds)): (Pc, i64, Data<Bounds>)) -> Result<()> {
    ctx.client().window.set_window_properties(&pc, wid, &SetWindowPropertiesRequest { bounds }).await
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct LaunchExeOpts {
    arguments: Option<Vec<String>>,
    /// Wait until the program exits. Fails if it takes longer than `waitTimeout`
    wait_till_finish: Option<bool>,
    /// Default 300
    wait_timeout: Option<Int>,
}

/// Starts a program.
///
/// # Arguments
/// * `path` - Full path of the program
///
/// # Returns
/// `pid`
async fn launch_exe(ctx: Ctx, (pc, path, Opts(opts)): (Pc, String, Opts<LaunchExeOpts>)) -> Result<i64> {
    let wait_timeout = opts.wait_timeout.unwrap_or(Num(300.0));
    let payload = LaunchExeRequest {
        path,
        arguments: opts.arguments.unwrap_or_default(),
        wait_till_finish: opts.wait_till_finish.unwrap_or(false),
        wait_timeout,
    };
    let timeout = Duration::try_from_secs_f64(wait_timeout.0 / 1000.0)? + Duration::from_secs(1);
    Ok(ctx.client().process.create_process(&pc, &payload, timeout).await?.pid)
}

/// Kills every process with this name.
async fn kill_exe_by_name(ctx: Ctx, (pc, name): (Pc, String)) -> Result<()> {
    ctx.client().process.kill_exe_by_name(&pc, &name).await
}

/// Kills the process.
async fn kill_exe_by_pid(ctx: Ctx, (pc, pid): (Pc, i64)) -> Result<()> {
    ctx.client().process.kill_exe_by_pid(&pc, pid).await
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct UploadFileOpts {
    /// Replace files that exist. Default false, then they are an error
    overwrite: Option<bool>,
}

/// Copies files and folders to the PC. Missing folders are created there.
/// If one file fails, the files before it stay. Needs http-remote-pc-control written in Rust.
///
/// # Arguments
/// * `files` - One or several
///
/// # Returns
/// `saved` - Where the files are now
async fn upload_file(
    ctx: Ctx,
    (pc, List(files), Opts(opts)): (Pc, List<FileToUpload>, Opts<UploadFileOpts>),
) -> Result<Returned<Vec<UploadedFile>>> {
    let files = upload::prepare(&ctx, files).await?;
    Ok(Returned(ctx.client().file.upload(&pc, &files, opts.overwrite.unwrap_or(false)).await?))
}
