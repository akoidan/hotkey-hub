//! Flow

use std::time::Duration;

use anyhow::{Result, bail};
use client::Num;
use mlua::{Function, Variadic};
use rand::seq::SliceRandom;
use serde::Deserialize;
use tokio::sync::mpsc;
use tracing::{debug, error};

use crate::api::{Api, Ctx, Data, Opts, message};
use crate::engine::guarded;
use crate::run::Run;

pub fn register(api: &Api) -> Result<()> {
    api.add("delay", delay)?;
    api.add("transaction", transaction)?;
    api.add("threads", threads)?;
    api.add("shuffle", shuffle)?;
    api.add("try", try_catch)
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
    /// Randomness of `ms`: 0.2 turns 1000 into 800..1200
    deviation: Option<Num>,
    /// Extra time added from time to time
    huge_delay: Option<Num>,
    /// How often `hugeDelay` is added, 0..1
    huge_delay_chance: Option<Num>,
    /// Randomness of `hugeDelay`
    huge_delay_deviation: Option<Num>,
}

/// Waits. It's the only function that waits, nothing else adds delays on its own.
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
    /// Lower runs sooner among the waiting ones, same priority is first come first served. Default 0
    priority: Option<i64>,
}

/// Runs `func` while holding the lock `name`. Other transactions with this name wait until it's done, including its delays.
/// Name it after a PC to keep that PC busy. A nested transaction with the same name doesn't wait for itself.
/// The lock is always released, also when `func` fails or the shortcut is stopped.
async fn transaction(ctx: Ctx, (name, func, Opts(opts)): (String, Function, Opts<TransactionOpts>)) -> Result<()> {
    let run = Run::current()?;
    let child = run.child(&format!("t={name}"), Some(&name));
    if run.held.contains(&name) {
        child.scope(func.call_async::<()>(())).await?;
        return Ok(());
    }
    child
        .scope(async {
            let id = ctx.locks.new_transaction_id();
            let _guard = ctx.locks.start_transaction(&name, id, opts.priority.unwrap_or(0)).await;
            func.call_async::<()>(()).await
        })
        .await?;
    Ok(())
}

/// Runs all functions at the same time and waits for all of them.
/// If one fails, `threads` throws right away. The others keep running until the shortcut ends.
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

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Policy {
    Random,
    Reverse,
}

/// Runs functions one after another in the given order:
/// "random": a new random order every time. "reverse": the last one goes first, the next call goes from first to last, and so on.
/// The direction of "reverse" is remembered per line of the config that calls it.
async fn shuffle(ctx: Ctx, (Data(policy), functions): (Data<Policy>, Variadic<Function>)) -> Result<()> {
    let line = ctx.place.borrow().clone();
    let mut functions: Vec<_> = functions.into_iter().collect();
    match policy {
        Policy::Random => functions.shuffle(&mut rand::rng()),
        Policy::Reverse => {
            let mut orders = ctx.shuffle_orders.borrow_mut();
            let reversed = orders.entry(line).or_default();
            *reversed = !*reversed;
            if *reversed {
                functions.reverse();
            }
        }
    }
    for function in functions {
        function.call_async::<()>(()).await?;
    }
    Ok(())
}

/// Runs `func`. If something in it fails, the rest of `func` is skipped, the error is logged and the script goes on.
/// Stopping the shortcut isn't an error: `catch` isn't called and nothing after it runs.
///
/// # Arguments
/// * `catch: fun(message: string)` - Called with the error
///
/// # Returns
/// `ok` - false if it failed
async fn try_catch(_: Ctx, (func, catch): (Function, Option<Function>)) -> Result<bool> {
    // a stopped shortcut is dropped as a whole, so it never gets here as an error
    let Err(e) = func.call_async::<()>(()).await else { return Ok(true) };
    let reason = message(&e);
    error!("{reason}");
    if let Some(catch) = catch {
        catch.call_async::<()>(reason).await?;
    }
    Ok(false)
}
