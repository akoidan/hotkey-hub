//! `delay`, `transaction`, `threads`, `shuffle`, `try`.

use std::time::Duration;

use anyhow::{Result, bail};
use client::Num;
use mlua::{Function, Variadic};
use rand::seq::SliceRandom;
use serde::Deserialize;
use tokio::sync::mpsc;
use tracing::{debug, error};

use crate::api::{Api, Ctx, Opts, message};
use crate::engine::guarded;
use crate::run::Run;

pub fn register(api: &Api) -> Result<()> {
    api.add("delay", delay)?;
    api.add("transaction", transaction)?;
    api.add("threads", threads)?;
    api.add("try", try_catch)?;
    api.add("shuffle", |ctx: Ctx, (policy, functions): (String, Variadic<Function>)| {
        let line = ctx.place.borrow().clone();
        shuffle(ctx, line, policy, functions)
    })
}

/// A random number in x ± deviation * x.
pub fn calc_deviation(x: Num, deviation: Option<Num>) -> Num {
    match deviation {
        Some(Num(d)) if d != 0.0 => Num((x.0 * (1.0 + (2.0 * rand::random::<f64>() - 1.0) * d)).round()),
        _ => x,
    }
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct DelayOpts {
    deviation: Option<Num>,
    huge_delay: Option<Num>,
    huge_delay_chance: Option<Num>,
    huge_delay_deviation: Option<Num>,
}

async fn delay(_: Ctx, (ms, Opts(opts)): (f64, Opts<DelayOpts>)) -> Result<()> {
    if ms.is_nan() || ms < 0.0 {
        bail!("can't wait for {ms}ms");
    }
    let mut total = calc_deviation(Num(ms), opts.deviation).0;
    if let (Some(huge), Some(Num(chance))) = (opts.huge_delay, opts.huge_delay_chance)
        && rand::random::<f64>() < chance
    {
        total += calc_deviation(huge, opts.huge_delay_deviation).0;
    }
    if total > 0.0 {
        debug!("Sleeping for {total}ms");
        tokio::time::sleep(Duration::try_from_secs_f64(total / 1000.0)?).await;
    }
    Ok(())
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct TransactionOpts {
    priority: Option<i64>,
}

async fn transaction(ctx: Ctx, (name, function, Opts(opts)): (String, Function, Opts<TransactionOpts>)) -> Result<()> {
    let run = Run::current()?;
    let child = run.child(&format!("t={name}"), Some(&name));
    if run.held.contains(&name) {
        child.scope(function.call_async::<()>(())).await?;
        return Ok(());
    }
    child
        .scope(async {
            let id = ctx.locks.new_transaction_id();
            let _guard = ctx.locks.start_transaction(&name, id, opts.priority.unwrap_or(0)).await;
            function.call_async::<()>(()).await
        })
        .await?;
    Ok(())
}

async fn threads(ctx: Ctx, functions: Variadic<Function>) -> Result<()> {
    let run = Run::current()?;
    let (done, mut results) = mpsc::unbounded_channel();
    for (i, function) in functions.into_iter().enumerate() {
        let (done, ctx) = (done.clone(), ctx.clone());
        let child = run.child(&format!("th={i}"), None);
        run.tasks.borrow_mut().spawn_local(child.scope(async move {
            let result = guarded(&ctx, function.call_async::<()>(())).await;
            if let Err(mpsc::error::SendError(Err(e))) = done.send(result) {
                error!("{}", message(&e)); // another thread failed before, nobody waits for this one
            }
        }));
    }
    drop(done);
    while let Some(result) = results.recv().await {
        result?;
    }
    Ok(())
}

async fn shuffle(ctx: Ctx, line: String, policy: String, functions: Variadic<Function>) -> Result<()> {
    let mut functions: Vec<_> = functions.into_iter().collect();
    match policy.as_str() {
        "random" => functions.shuffle(&mut rand::rng()),
        "reverse" => {
            let mut orders = ctx.shuffle_orders.borrow_mut();
            let reversed = orders.entry(line).or_default();
            *reversed = !*reversed;
            if *reversed {
                functions.reverse();
            }
        }
        other => bail!("unknown policy \"{other}\", expected \"random\" or \"reverse\""),
    }
    for function in functions {
        function.call_async::<()>(()).await?;
    }
    Ok(())
}

/// A stopped shortcut is dropped as a whole, so it never gets here as an error.
async fn try_catch(_: Ctx, (function, catch): (Function, Option<Function>)) -> Result<bool> {
    let Err(e) = function.call_async::<()>(()).await else { return Ok(true) };
    let reason = message(&e);
    error!("{reason}");
    if let Some(catch) = catch {
        catch.call_async::<()>(reason).await?;
    }
    Ok(false)
}
