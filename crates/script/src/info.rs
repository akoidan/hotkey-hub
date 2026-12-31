//! Info: these return a value

use anyhow::Result;
use client::{GetWindowResponse as WindowInfo, MonitorInfoResponse as MonitorInfo, ProcessResponse as ProcessInfo};
use tracing::error;

use crate::api::{Api, Ctx, Pc, Returned};

pub fn register(api: &Api) -> Result<()> {
    api.add("ping", ping)?;
    api.add("getActiveWindow", get_active_window)?;
    api.add("getWindow", get_window)?;
    api.add("getPidsByName", get_pids_by_name)?;
    api.add("getWindowsIdByPid", get_windows_id_by_pid)?;
    api.add("getWindowsIdByMultiplePids", get_windows_id_by_multiple_pids)?;
    api.add("getProcessInfo", get_process_info)?;
    api.add("getMonitors", get_monitors)?;
    api.add("getMonitorInfo", get_monitor_info)
}

/// Checks whether the PC answers. Doesn't throw if it's unreachable.
async fn ping(ctx: Ctx, pc: Pc) -> Result<bool> {
    match ctx.client().app.ping(&pc, None).await {
        Ok(_) => Ok(true),
        Err(e) => {
            error!("Unable to ping {pc}, because of {e:#}");
            Ok(false)
        }
    }
}

/// The window that has the focus.
async fn get_active_window(ctx: Ctx, pc: Pc) -> Result<Returned<WindowInfo>> {
    Ok(Returned(ctx.client().window.get_active_window_info(&pc).await?))
}

/// Title, position and process of a window.
async fn get_window(ctx: Ctx, (pc, wid): (Pc, i64)) -> Result<Returned<WindowInfo>> {
    Ok(Returned(ctx.client().window.get_window_info(&pc, wid).await?))
}

/// Ids of all processes with this name.
///
/// # Arguments
/// * `name` - "L2" on Windows, "l2.exe" on Linux
///
/// # Returns
/// `pids`
async fn get_pids_by_name(ctx: Ctx, (pc, name): (Pc, String)) -> Result<Vec<i64>> {
    ctx.client().process.find_pid_by_name(&pc, &name).await
}

/// Windows of one process.
///
/// # Returns
/// `wids`
async fn get_windows_id_by_pid(ctx: Ctx, (pc, pid): (Pc, i64)) -> Result<Vec<i64>> {
    Ok(ctx.client().process.get_process_info(&pc, pid).await?.wids)
}

/// Windows of several processes: the first item is a list of windows of the first pid, and so on.
///
/// # Returns
/// `wids`
async fn get_windows_id_by_multiple_pids(ctx: Ctx, (pc, pids): (Pc, Vec<i64>)) -> Result<Vec<Vec<i64>>> {
    let requests: Vec<_> = pids
        .into_iter()
        .map(|pid| {
            let (ctx, pc) = (ctx.clone(), pc.clone());
            let id = client::request_id().unwrap_or_default();
            let request = async move { ctx.client().process.get_process_info(&pc, pid).await };
            tokio::task::spawn_local(client::with_request_id(id, request))
        })
        .collect();
    let mut wids = Vec::new();
    for request in requests {
        wids.push(request.await??.wids);
    }
    Ok(wids)
}

/// Path, memory, windows and more of a process.
async fn get_process_info(ctx: Ctx, (pc, pid): (Pc, i64)) -> Result<Returned<ProcessInfo>> {
    Ok(Returned(ctx.client().process.get_process_info(&pc, pid).await?))
}

/// Ids of all monitors.
///
/// # Returns
/// `mids`
async fn get_monitors(ctx: Ctx, pc: Pc) -> Result<Vec<i64>> {
    ctx.client().monitor.get_monitors(&pc).await
}

/// Position and scale of a monitor.
async fn get_monitor_info(ctx: Ctx, (pc, mid): (Pc, i64)) -> Result<Returned<MonitorInfo>> {
    Ok(Returned(ctx.client().monitor.get_monitor_info(&pc, mid).await?))
}
