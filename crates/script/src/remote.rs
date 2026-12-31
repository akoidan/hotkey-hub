//! Commands that do something on a PC.

use std::time::Duration;

use anyhow::{Result, bail};
use client::{
    Bounds, KeyPressRequest, LaunchExeRequest, MouseButton, MouseClickRequest, MouseMoveHumanRequest, MousePosition,
    Num, SetKeyboardLayoutRequest, SetWindowPropertiesRequest, TypeTextRequest,
};
use serde::Deserialize;

use crate::api::{Api, Ctx, Data, Opts};
use crate::flow::calc_deviation;
use crate::keys::Keys;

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
    api.add("killExeByPid", kill_exe_by_pid)
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct KeyPressOpts {
    hold_keys: Option<Keys>,
    duration: Option<Num>,
    duration_deviation: Option<Num>,
}

async fn key_press(ctx: Ctx, (pc, key, Opts(opts)): (String, Keys, Opts<KeyPressOpts>)) -> Result<()> {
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
    key_delay: Option<Num>,
    key_delay_deviation: Option<Num>,
}

async fn type_text(ctx: Ctx, (pc, text, Opts(opts)): (String, String, Opts<TypeTextOpts>)) -> Result<()> {
    let payload = TypeTextRequest {
        text,
        key_delay: opts.key_delay.unwrap_or(Num(100.0)),
        key_delay_deviation: opts.key_delay_deviation.unwrap_or(Num(0.1)),
    };
    ctx.client().keyboard.type_text(&pc, &payload).await
}

async fn set_keyboard_layout(ctx: Ctx, (pc, layout): (String, String)) -> Result<()> {
    ctx.client().keyboard.set_layout(&pc, &SetKeyboardLayoutRequest { layout }).await
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct MouseClickOpts {
    button: Option<MouseButton>,
}

async fn mouse_click(ctx: Ctx, (pc, Opts(opts)): (String, Opts<MouseClickOpts>)) -> Result<()> {
    ctx.client().mouse.click(&pc, &MouseClickRequest { button: opts.button.unwrap_or_default() }).await
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct MouseMoveOpts {
    pixels_per_iteration: Option<Num>,
    delay_between_iterations: Option<Num>,
    destination_random_x: Option<Num>,
    destination_random_y: Option<Num>,
    curve_intensity: Option<Num>,
    curve_intensity_deviation: Option<Num>,
}

async fn mouse_move(ctx: Ctx, (pc, x, y, Opts(opts)): (String, f64, f64, Opts<MouseMoveOpts>)) -> Result<()> {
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

async fn mouse_move_left_click(ctx: Ctx, (pc, x, y): (String, f64, f64)) -> Result<()> {
    ctx.client().mouse.move_left_click(&pc, &MousePosition { x: Num(x), y: Num(y) }).await
}

async fn focus_window(ctx: Ctx, (pc, wid): (String, i64)) -> Result<()> {
    ctx.client().window.set_window_active(&pc, wid).await
}

/// The PC can't focus by pid, so the first (main) window of the process is looked up.
async fn focus_process_window(ctx: Ctx, (pc, pid): (String, i64)) -> Result<()> {
    let process = ctx.client().process.get_process_info(&pc, pid).await?;
    match process.wids.first() {
        Some(wid) => ctx.client().window.set_window_active(&pc, *wid).await,
        None => bail!("Unable to focus process {pid} on {pc}, it has no windows"),
    }
}

async fn set_window_bounds(ctx: Ctx, (pc, wid, Data(bounds)): (String, i64, Data<Bounds>)) -> Result<()> {
    ctx.client().window.set_window_properties(&pc, wid, &SetWindowPropertiesRequest { bounds }).await
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct LaunchExeOpts {
    arguments: Option<Vec<String>>,
    wait_till_finish: Option<bool>,
    wait_timeout: Option<Num>,
}

async fn launch_exe(ctx: Ctx, (pc, path, Opts(opts)): (String, String, Opts<LaunchExeOpts>)) -> Result<i64> {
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

async fn kill_exe_by_name(ctx: Ctx, (pc, name): (String, String)) -> Result<()> {
    ctx.client().process.kill_exe_by_name(&pc, &name).await
}

async fn kill_exe_by_pid(ctx: Ctx, (pc, pid): (String, i64)) -> Result<()> {
    ctx.client().process.kill_exe_by_pid(&pc, pid).await
}
