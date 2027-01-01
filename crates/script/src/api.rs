//! Types of every function hotkey-hub gives to a config.
//!
//! Rules used everywhere:
//! * required arguments go first, in order; everything optional goes to the last `opts` table
//! * the PC is always the first argument of a remote command
//! * a call returns when the PC has answered, so the next line runs after it
//! * a failed call throws. Use `try(func)` to continue after an error. Stopping a shortcut (pausable / restart) can't be caught: the script just doesn't run any further
//! * wrong types are reported by the editor and at run time. A misspelled key in `opts` only fails at run time, the editor can't detect it
//! * commands outside of shortcuts run once, each time the config loads, also when it's saved. A config without shortcuts is a script: the app runs it and exits
//! * all times are in milliseconds, all deviations are fractions 0..1 (0.2 = ±20%)
//! * standard Lua is available too, but `print(...)` goes to the log of the app

use std::rc::Rc;

use anyhow::Result;
use mlua::{Error, FromLua, FromLuaMulti, IntoLua, IntoLuaMulti, Lua, LuaSerdeExt, MultiValue, Value};
use serde::Serialize;
use serde::de::DeserializeOwned;
use tracing::debug;

use crate::engine::Engine;
use crate::run::Run;
use crate::variables::to_lua;

/// What a command can use: HTTP client, locks, variables, prompts.
pub type Ctx = Rc<Engine>;

/// Name of a PC: one of the keys of `ips` in `config{}`. Or its address: "192.168.1.2", "192.168.1.2:5001", "host.name".
pub type Pc = String;

/// Registers functions in Lua. Every command goes through here, so none can forget the shared part.
pub struct Api<'a> {
    pub lua: &'a Lua,
    pub ctx: &'a Ctx,
}

/// The optional last argument. A misspelled option is an error.
pub struct Opts<T>(pub T);

impl<T: DeserializeOwned + Default> FromLua for Opts<T> {
    fn from_lua(value: Value, lua: &Lua) -> mlua::Result<Self> {
        match value {
            Value::Nil => Ok(Self(T::default())),
            Value::Table(_) => lua.from_value(value).map(Self),
            other => Err(Error::runtime(format!("options should be a table, got a {}", other.type_name()))),
        }
    }
}

/// A required table argument, like `Bounds`.
pub struct Data<T>(pub T);

impl<T: DeserializeOwned> FromLua for Data<T> {
    fn from_lua(value: Value, lua: &Lua) -> mlua::Result<Self> {
        lua.from_value(value).map(Self)
    }
}

/// A required list of tables, or only one table.
pub struct List<T>(pub Vec<T>);

impl<T: DeserializeOwned> FromLua for List<T> {
    fn from_lua(value: Value, lua: &Lua) -> mlua::Result<Self> {
        if let Value::Table(table) = &value
            && table.raw_len() == 0
            && !table.is_empty()
        {
            return Ok(Self(vec![lua.from_value(value)?]));
        }
        lua.from_value(value).map(Self)
    }
}

/// An answer of a PC, or another value that becomes a Lua table or string.
pub struct Returned<T>(pub T);

impl<T: Serialize> IntoLua for Returned<T> {
    fn into_lua(self, lua: &Lua) -> mlua::Result<Value> {
        to_lua(lua, &self.0)
    }
}

impl Api<'_> {
    /// A command that can wait.
    pub fn add<A, R, F, Fut>(&self, name: &'static str, command: F) -> Result<()>
    where
        A: FromLuaMulti + 'static,
        R: IntoLuaMulti + 'static,
        F: Fn(Ctx, A) -> Fut + 'static,
        Fut: Future<Output = Result<R>> + 'static,
    {
        let ctx = Rc::downgrade(self.ctx);
        let command = Rc::new(command);
        let function = self.lua.create_async_function(move |lua, args: MultiValue| {
            let (ctx, command, place) = (ctx.clone(), command.clone(), location(&lua));
            async move {
                let explain = |error: anyhow::Error| at(&place, name, error);
                Run::current().map_err(explain)?;
                let ctx = ctx.upgrade().ok_or_else(|| Error::runtime("the config is closed"))?;
                let args = A::from_lua_multi(args, &lua).map_err(|e| explain(anyhow::anyhow!(message(&e))))?;
                debug!("{place}{name}");
                ctx.place.replace(place.clone());
                command(ctx, args).await.map_err(explain)
            }
        })?;
        self.set(name, function)
    }

    /// A function that never waits. Also works while the config is loading.
    pub fn add_sync<A, R, F>(&self, name: &'static str, command: F) -> Result<()>
    where
        A: FromLuaMulti + 'static,
        R: IntoLuaMulti + 'static,
        F: Fn(&Lua, Ctx, A) -> Result<R> + 'static,
    {
        let ctx = Rc::downgrade(self.ctx);
        let function = self.lua.create_function(move |lua, args: MultiValue| {
            let explain = |error: anyhow::Error| at(&location(lua), name, error);
            let ctx = ctx.upgrade().ok_or_else(|| Error::runtime("the config is closed"))?;
            let args = A::from_lua_multi(args, lua).map_err(|e| explain(anyhow::anyhow!(message(&e))))?;
            command(lua, ctx, args).map_err(explain)
        })?;
        self.set(name, function)
    }

    /// A global that isn't a function.
    pub fn add_value<R: IntoLua>(&self, name: &'static str, value: fn() -> R) -> Result<()> {
        self.ctx.api_names.borrow_mut().insert(name);
        Ok(self.lua.globals().set(name, value())?)
    }

    fn set(&self, name: &'static str, function: mlua::Function) -> Result<()> {
        self.ctx.api_names.borrow_mut().insert(name);
        Ok(self.lua.globals().set(name, function)?)
    }
}

/// Config file and line that called the function, `login-all.lua:131: `.
pub fn location(lua: &Lua) -> String {
    for level in 0..20 {
        let line = lua.inspect_stack(level, |debug| {
            let source = debug.source();
            let file = source.source.as_deref().and_then(|s| s.strip_prefix('@'))?;
            Some(format!("{file}:{}: ", debug.current_line()?))
        });
        match line {
            Some(Some(line)) => return line,
            Some(None) => {}
            None => break,
        }
    }
    String::new()
}

/// Errors of `transaction`, `threads`... already say which command inside failed.
fn at(place: &str, name: &str, error: anyhow::Error) -> Error {
    match error.downcast::<Error>() {
        Ok(error) => error,
        Err(error) => Error::runtime(format!("{place}{name}: {error:#}")),
    }
}

/// The reason without Lua's stack traces.
pub fn message(error: &Error) -> String {
    match error {
        Error::CallbackError { cause, .. } | Error::WithContext { cause, .. } => message(cause),
        Error::RuntimeError(text) => text.split("\nstack traceback:").next().unwrap_or_default().to_owned(),
        Error::DeserializeError(text) => text.clone(),
        Error::BadArgument { pos, cause, .. } => format!("argument {pos}: {}", message(cause)),
        Error::FromLuaConversionError { from, to, message } => {
            let details = message.as_deref().map(|m| format!(" ({m})")).unwrap_or_default();
            format!("expected {to}, got {from}{details}")
        }
        other => other.to_string(),
    }
}
