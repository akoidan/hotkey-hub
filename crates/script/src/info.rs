//! Commands that return something from a PC.

use anyhow::Result;
use mlua::Value;
use tracing::error;

use crate::api::{Api, Ctx};
use crate::variables::to_lua;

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

async fn ping(ctx: Ctx, pc: String) -> Result<bool> {
    match ctx.client().app.ping(&pc, None).await {
        Ok(_) => Ok(true),
        Err(e) => {
            error!("Unable to ping {pc}, because of {e:#}");
            Ok(false)
        }
    }
}

async fn get_active_window(ctx: Ctx, pc: String) -> Result<Value> {
    Ok(to_lua(&ctx.lua, &ctx.client().window.get_active_window_info(&pc).await?)?)
}

async fn get_window(ctx: Ctx, (pc, wid): (String, i64)) -> Result<Value> {
    Ok(to_lua(&ctx.lua, &ctx.client().window.get_window_info(&pc, wid).await?)?)
}

async fn get_pids_by_name(ctx: Ctx, (pc, name): (String, String)) -> Result<Vec<i64>> {
    ctx.client().process.find_pid_by_name(&pc, &name).await
}

async fn get_windows_id_by_pid(ctx: Ctx, (pc, pid): (String, i64)) -> Result<Vec<i64>> {
    Ok(ctx.client().process.get_process_info(&pc, pid).await?.wids)
}

async fn get_windows_id_by_multiple_pids(ctx: Ctx, (pc, pids): (String, Vec<i64>)) -> Result<Vec<Vec<i64>>> {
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

async fn get_process_info(ctx: Ctx, (pc, pid): (String, i64)) -> Result<Value> {
    Ok(to_lua(&ctx.lua, &ctx.client().process.get_process_info(&pc, pid).await?)?)
}

async fn get_monitors(ctx: Ctx, pc: String) -> Result<Vec<i64>> {
    ctx.client().monitor.get_monitors(&pc).await
}

async fn get_monitor_info(ctx: Ctx, (pc, mid): (String, i64)) -> Result<Value> {
    Ok(to_lua(&ctx.lua, &ctx.client().monitor.get_monitor_info(&pc, mid).await?)?)
}
