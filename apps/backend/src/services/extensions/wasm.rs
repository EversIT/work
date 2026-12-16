//! Apps that run inside the instance (`runtime: wasm`).
//!
//! The module is a WebAssembly **component** with one export, `handle: func(request: string) -> string`
//! (work-extension-sdk, `wit/work-app.wit`). Both strings are JSON: the request is the envelope an app
//! with its own server gets for `app.call` (`{event, method, path, query, body, user}`) and the answer is
//! `{status, body}`, so pages and the bridge cannot tell the two kinds of app apart.
//!
//! What keeps a module in its place:
//!
//! * every call gets a **fresh instance**; nothing survives from one call to the next;
//! * the module is given **nothing to call**: no WASI, no files, no clock, no network. Host calls the
//!   scopes allow are added later, one by one, and a module that imports anything else is refused when
//!   it is installed;
//! * memory, fuel (instructions) and time are limited per call, by what the manifest asks for but never
//!   above what this instance allows;
//! * only a few modules run at once (one per core), so a busy app cannot take every core.
//!
//! A module is compiled when it is prepared for installation, so a broken one is refused there, and the
//! compiled form is kept in memory by the hash of the package.

use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

use serde_json::{json, Value};
use tokio::sync::Semaphore;
use wasmtime::{
    component::{Component, Linker},
    Config, Engine, Store, StoreContextMut, StoreLimits, StoreLimitsBuilder, Trap,
};

use super::{
    egress,
    host_api::{self, Asker, Person, Question, Via},
    manifest::WasmLimits,
    service_account, verify,
};
use crate::{error::ApiError, state::AppState};

/// A request or an answer may be this large.
pub const MAX_IO_BYTES: usize = 1024 * 1024;
/// The module itself (the compiled code is much larger than this in memory; keep the input modest).
const MAX_MODULE_BYTES: u64 = 16 * 1024 * 1024;
/// One epoch is this long; the time limit is counted in epochs.
const TICK: Duration = Duration::from_millis(10);
/// How long a call waits for a free slot before it gives up.
const WAIT_FOR_SLOT: Duration = Duration::from_secs(5);
/// Compiled modules kept in memory.
const KEEP_COMPILED: usize = 32;
/// How often one call of a module may use the host call `api`.
const MAX_HOST_CALLS: u32 = 20;

/// What a call may use. The manifest asks; this instance caps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub memory_bytes: usize,
    pub timeout: Duration,
    pub fuel: u64,
}

impl Limits {
    const DEFAULT_MEMORY_MIB: u32 = 32;
    const DEFAULT_TIMEOUT_MS: u32 = 2_000;
    const DEFAULT_FUEL: u64 = 1_000_000_000;
    const MAX_MEMORY_MIB: u32 = 64;
    const MAX_TIMEOUT_MS: u32 = 5_000;
    const MAX_FUEL: u64 = 2_000_000_000;

    pub fn of(asked: Option<&WasmLimits>) -> Limits {
        let mib = asked
            .and_then(|l| l.memory_mib)
            .unwrap_or(Self::DEFAULT_MEMORY_MIB)
            .min(Self::MAX_MEMORY_MIB);
        let ms = asked
            .and_then(|l| l.timeout_ms)
            .unwrap_or(Self::DEFAULT_TIMEOUT_MS)
            .min(Self::MAX_TIMEOUT_MS);
        let fuel = asked
            .and_then(|l| l.fuel)
            .unwrap_or(Self::DEFAULT_FUEL)
            .min(Self::MAX_FUEL);
        Limits {
            memory_bytes: mib as usize * 1024 * 1024,
            timeout: Duration::from_millis(u64::from(ms)),
            fuel,
        }
    }
}

/// Why a call did not give an answer. None of the texts reaches the caller of the API; they are for the log.
#[derive(Debug, thiserror::Error)]
pub enum WasmError {
    /// The module is not acceptable (when preparing it).
    #[error("{0}")]
    Invalid(String),
    #[error("the request or the answer is larger than 1 MiB")]
    TooLarge,
    #[error("no free slot to run the module")]
    Busy,
    #[error("the module ran out of time")]
    Timeout,
    #[error("the module ran out of fuel")]
    Fuel,
    #[error("the module failed: {0}")]
    Trap(String),
    #[error("the module did not answer with {{status, body}}")]
    BadAnswer,
}

/// What a module may reach while it runs for a person: the API, as that person, within the scopes the
/// installation was granted. Without it (when a module is only being checked) every host call is refused.
pub struct Caller {
    pub state: AppState,
    /// Who the module acts for. An event or a call from outside has nobody: the module then has no API
    /// (`api` answers 403), as an app with its own server has none, and keeps `fetch` and `setting`.
    pub person: Option<Person>,
    /// What started the call: `call` (a person on a page), `event` or `hook`. Written to the audit log.
    pub trigger: &'static str,
    pub installation: uuid::Uuid,
    pub ext_id: String,
    pub version: String,
    pub granted: Vec<String>,
    /// The origins the administrator approved for network access.
    pub egress: Vec<String>,
    /// The settings that are not secret, with their defaults: what the host call `setting` gives.
    pub settings: BTreeMap<String, Value>,
    /// The secret settings. Never handed to the module; see `egress::substitute`.
    pub secrets: BTreeMap<String, String>,
    /// Secrets whose time has run out: named in an error, never used.
    pub expired: std::collections::BTreeSet<String>,
    /// The keys of the credentials of the app (see `credentials`).
    pub credentials: std::collections::BTreeSet<String>,
    /// The runtime the call was made on; host calls are asked on it from the module's own thread.
    pub handle: tokio::runtime::Handle,
}

struct Ctx {
    limits: StoreLimits,
    caller: Option<Caller>,
    host_calls: u32,
    started: std::time::Instant,
    timeout: Duration,
}

/// `{status, body}` as a module is told it.
fn told(status: u16, body: Value) -> (String,) {
    (json!({"status": status, "body": body}).to_string(),)
}

/// What every host call starts with: somebody to act for, a share of the budget of calls, and time left.
/// Otherwise the answer the module is told instead.
fn admit(ctx: &mut Ctx) -> Result<Duration, (String,)> {
    if ctx.caller.is_none() {
        return Err(told(403, Value::Null));
    }
    if ctx.host_calls >= MAX_HOST_CALLS {
        return Err(told(429, json!({"error": "too many calls in one call"})));
    }
    ctx.host_calls += 1;
    ctx.timeout
        .checked_sub(ctx.started.elapsed())
        .ok_or_else(|| told(504, Value::Null))
}

/// The host call `api(request) -> answer`: the same as `bridge.api(...)` is for a page. The request is
/// `{method, path, query?, body?}`. A refusal is an answer (403, 429, ...) the module can handle; it
/// never traps the module.
fn host_api_call(
    mut cx: StoreContextMut<'_, Ctx>,
    (request,): (String,),
) -> wasmtime::Result<(String,)> {
    let ctx = cx.data_mut();
    let left = match admit(ctx) {
        Ok(l) => l,
        Err(refusal) => return Ok(refusal),
    };
    let Some(caller) = ctx.caller.as_ref() else {
        return Ok(told(403, Value::Null));
    };
    // A person who is there is who the module acts for. Where nobody is (an event, a hook, a lifecycle call),
    // an app that was granted `identity:service` acts as its own account, if an administrator made one; the
    // module cannot choose between the two.
    let service =
        if caller.person.is_none() && caller.granted.iter().any(|g| g == "identity:service") {
            match caller
                .handle
                .block_on(service_account::find(&caller.state.db, caller.installation))
            {
                Ok(Some(id)) => Some(Person::service(id)),
                _ => None,
            }
        } else {
            None
        };
    let Some(person) = caller.person.as_ref().or(service.as_ref()) else {
        return Ok(told(
            403,
            json!({"error": "nobody to act for in this call"}),
        ));
    };
    let Ok(q) = serde_json::from_str::<Value>(&request) else {
        return Ok(told(400, json!({"error": "the request is not JSON"})));
    };
    let (Some(method), Some(path)) = (
        q.get("method").and_then(Value::as_str),
        q.get("path").and_then(Value::as_str),
    ) else {
        return Ok(told(400, json!({"error": "method and path are needed"})));
    };
    let question = Question {
        method: method.to_owned(),
        path: path.to_owned(),
        query: q
            .get("query")
            .and_then(|v| serde_json::from_value(v.clone()).ok()),
        body: q.get("body").filter(|b| !b.is_null()).cloned(),
    };
    let handle = caller.handle.clone();
    let work = async {
        // The same allowance as for a page: a module cannot ask more often than the person's own panels.
        if !caller
            .state
            .api_limiter
            .check(&format!(
                "app-api:{}{}",
                if person.service { "svc:" } else { "" },
                person.id
            ))
            .await
        {
            return Err(ApiError::TooManyRequests);
        }
        let asker = Asker {
            ext_id: &caller.ext_id,
            version: &caller.version,
            granted: &caller.granted,
        };
        host_api::dispatch(&caller.state, &asker, person, question, Via::Module).await
    };
    // This runs on a thread made for blocking work, so waiting for the answer here is allowed. The module's
    // time limit includes the time spent here: what is left is all a host call may take.
    let answer = handle.block_on(tokio::time::timeout(left, work));
    Ok(match answer {
        Err(_) => told(504, Value::Null),
        Ok(Ok((status, body))) => told(status, body),
        Ok(Err(ApiError::Forbidden)) => told(403, Value::Null),
        Ok(Err(ApiError::NotFound)) => told(404, Value::Null),
        Ok(Err(ApiError::TooManyRequests)) => told(429, Value::Null),
        Ok(Err(ApiError::BadRequest(m))) => told(400, json!({"error": m})),
        Ok(Err(e)) => {
            tracing::warn!("host call of a module failed: {e}");
            told(500, Value::Null)
        }
    })
}

/// The host call `setting(key) -> answer`: a setting that is not secret, as `{"value": …}`, or 404.
/// A secret is not offered under this call at all (it answers 404 like for a key that does not exist):
/// secrets can only be used in the headers of `fetch`.
fn host_setting_call(
    mut cx: StoreContextMut<'_, Ctx>,
    (key,): (String,),
) -> wasmtime::Result<(String,)> {
    let ctx = cx.data_mut();
    if let Err(refusal) = admit(ctx) {
        return Ok(refusal);
    }
    let Some(caller) = ctx.caller.as_ref() else {
        return Ok(told(403, Value::Null));
    };
    Ok(match caller.settings.get(&key) {
        Some(v) => told(200, json!({"value": v})),
        None => told(404, Value::Null),
    })
}

/// The host call `verify(request) -> answer` (`network:inbound`): is this the signature the secret makes
/// of this message? A secret setting is named, never handed over: work computes the HMAC-SHA256 and
/// answers `{"valid": true|false}` and nothing else. For a module that takes calls from outside and has to
/// check who sent them.
fn host_verify_call(
    mut cx: StoreContextMut<'_, Ctx>,
    (request,): (String,),
) -> wasmtime::Result<(String,)> {
    let ctx = cx.data_mut();
    if let Err(refusal) = admit(ctx) {
        return Ok(refusal);
    }
    let Some(caller) = ctx.caller.as_ref() else {
        return Ok(told(403, Value::Null));
    };
    if !caller.granted.iter().any(|g| g == "network:inbound") {
        return Ok(told(403, Value::Null));
    }
    let check = match serde_json::from_str::<Value>(&request)
        .map_err(|_| "the request is not JSON")
        .and_then(|v| verify::parse(&v))
    {
        Ok(c) => c,
        Err(m) => return Ok(told(400, json!({"error": m}))),
    };
    if caller.expired.contains(&check.secret) {
        return Ok(told(400, json!({"error": egress::EXPIRED})));
    }
    let Some(secret) = caller.secrets.get(&check.secret) else {
        return Ok(told(400, json!({"error": "no such secret"})));
    };
    let valid = verify::matches(secret, &check.message, &check.signature);
    Ok(told(200, json!({"valid": valid})))
}

/// The host call `fetch(request) -> answer` (`network:egress`): a request to a host the administrator
/// approved for this app. See `egress`. Same budget of calls and same time limit as `api`.
fn host_fetch_call(
    mut cx: StoreContextMut<'_, Ctx>,
    (request,): (String,),
) -> wasmtime::Result<(String,)> {
    let ctx = cx.data_mut();
    let left = match admit(ctx) {
        Ok(l) => l,
        Err(refusal) => return Ok(refusal),
    };
    let Some(caller) = ctx.caller.as_ref() else {
        return Ok(told(403, Value::Null));
    };
    // Gates in order: the scope first, so a module without it learns nothing about what is approved.
    if !caller.granted.iter().any(|g| g == "network:egress") {
        return Ok(told(403, Value::Null));
    }
    let req = match serde_json::from_str::<Value>(&request)
        .map_err(|_| "the request is not JSON")
        .and_then(|v| egress::parse(&v))
    {
        Ok(r) => r,
        Err(m) => return Ok(told(400, json!({"error": m}))),
    };
    let who = egress::Asker {
        installation: caller.installation,
        person: caller.person.as_ref().map(|p| p.id),
        trigger: caller.trigger,
        ext_id: caller.ext_id.clone(),
        version: caller.version.clone(),
        granted: caller.granted.clone(),
        egress: caller.egress.clone(),
        secrets: caller.secrets.clone(),
        expired: caller.expired.clone(),
        credentials: caller.credentials.clone(),
    };
    let (state, handle) = (caller.state.clone(), caller.handle.clone());
    let answer = handle.block_on(tokio::time::timeout(
        left,
        egress::fetch(&state, &who, req, left),
    ));
    Ok(match answer {
        Err(_) => told(504, Value::Null),
        Ok((status, body)) => told(status, body),
    })
}

pub struct WasmHost {
    engine: Engine,
    slots: Arc<Semaphore>,
    /// Events and calls from outside share this smaller lane, so that they cannot take every core from
    /// the people on a page.
    background: Arc<Semaphore>,
    compiled: Mutex<Vec<(String, Component)>>,
    stop: Arc<AtomicBool>,
}

impl Drop for WasmHost {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl WasmHost {
    pub fn new() -> Result<WasmHost, String> {
        let mut c = Config::new();
        c.wasm_component_model(true);
        c.consume_fuel(true);
        c.epoch_interruption(true);
        // A deep recursion traps instead of using the thread's stack.
        c.max_wasm_stack(512 * 1024);
        let engine = Engine::new(&c).map_err(|e| e.to_string())?;
        let stop = Arc::new(AtomicBool::new(false));
        // One clock for all calls: it only moves the epoch on, which is what ends a call that runs too long.
        let (e, s) = (engine.clone(), stop.clone());
        std::thread::Builder::new()
            .name("wasm-epoch".into())
            .spawn(move || {
                while !s.load(Ordering::Relaxed) {
                    std::thread::sleep(TICK);
                    e.increment_epoch();
                }
            })
            .map_err(|e| e.to_string())?;
        let cores = std::thread::available_parallelism().map_or(2, usize::from);
        Ok(WasmHost {
            engine,
            slots: Arc::new(Semaphore::new(cores)),
            background: Arc::new(Semaphore::new((cores / 2).max(1))),
            compiled: Mutex::new(Vec::new()),
            stop,
        })
    }

    pub fn component_if_ready(&self, sha: &str) -> Option<Component> {
        self.cached(sha)
    }

    fn cached(&self, sha: &str) -> Option<Component> {
        self.compiled
            .lock()
            .ok()?
            .iter()
            .find(|(k, _)| k == sha)
            .map(|(_, c)| c.clone())
    }

    fn remember(&self, sha: &str, c: Component) {
        if let Ok(mut all) = self.compiled.lock() {
            all.retain(|(k, _)| k != sha);
            all.push((sha.to_owned(), c));
            while all.len() > KEEP_COMPILED {
                all.remove(0);
            }
        }
    }

    /// Compiles the module of a package, or takes it from memory. The package bytes must be the ones
    /// `sha` names. Compiling takes a while, so it runs off the async threads.
    pub async fn component(
        self: &Arc<Self>,
        sha: &str,
        package: bytes::Bytes,
        module_path: &str,
    ) -> Result<Component, WasmError> {
        if let Some(c) = self.cached(sha) {
            return Ok(c);
        }
        let (me, sha, path) = (self.clone(), sha.to_owned(), module_path.to_owned());
        tokio::task::spawn_blocking(move || {
            let module = super::package::read_file(&package, &path, MAX_MODULE_BYTES)
                .map_err(|e| WasmError::Invalid(e.to_string()))?
                .ok_or_else(|| WasmError::Invalid(format!("`{path}` is not in the package")))?;
            let c = me.compile(&module)?;
            me.remember(&sha, c.clone());
            Ok(c)
        })
        .await
        .map_err(|e| WasmError::Trap(e.to_string()))?
    }

    /// Compiles `module` and tries it: it must be a component that exports `handle(string) -> string`
    /// and needs nothing from the host. Starting it once runs under the same limits as a call.
    fn compile(&self, module: &[u8]) -> Result<Component, WasmError> {
        // Text is never taken: a package carries a binary.
        if !module.starts_with(b"\0asm") {
            return Err(WasmError::Invalid(
                "the module is not a WebAssembly binary".into(),
            ));
        }
        let c = Component::new(&self.engine, module)
            .map_err(|e| WasmError::Invalid(format!("the module is not a valid component: {e}")))?;
        // Whatever the manifest asks for, the check has what an instance allows at most.
        let mut store = self.store(Limits::of(None), None)?;
        let linker = self.linker()?;
        let instance = linker.instantiate(&mut store, &c).map_err(|e| {
            WasmError::Invalid(format!(
                "the module cannot be started (does it import anything? it may not): {e}"
            ))
        })?;
        instance
            .get_typed_func::<(String,), (String,)>(&mut store, "handle")
            .map_err(|e| {
                WasmError::Invalid(format!(
                    "the module must export `handle: func(string) -> string`: {e}"
                ))
            })?;
        Ok(c)
    }

    /// What a module may import: the host call `api`, and nothing else.
    fn linker(&self) -> Result<Linker<Ctx>, WasmError> {
        let mut linker = Linker::<Ctx>::new(&self.engine);
        linker
            .root()
            .func_wrap("api", host_api_call)
            .map_err(|e| WasmError::Trap(e.to_string()))?;
        linker
            .root()
            .func_wrap("fetch", host_fetch_call)
            .map_err(|e| WasmError::Trap(e.to_string()))?;
        linker
            .root()
            .func_wrap("setting", host_setting_call)
            .map_err(|e| WasmError::Trap(e.to_string()))?;
        linker
            .root()
            .func_wrap("verify", host_verify_call)
            .map_err(|e| WasmError::Trap(e.to_string()))?;
        Ok(linker)
    }

    fn store(&self, limits: Limits, caller: Option<Caller>) -> Result<Store<Ctx>, WasmError> {
        let mut store = Store::new(
            &self.engine,
            Ctx {
                limits: StoreLimitsBuilder::new()
                    .memory_size(limits.memory_bytes)
                    .memories(1)
                    .tables(4)
                    .table_elements(100_000)
                    .instances(16)
                    // Growing past the limit ends the call instead of telling the module "no".
                    .trap_on_grow_failure(true)
                    .build(),
                caller,
                host_calls: 0,
                started: std::time::Instant::now(),
                timeout: limits.timeout,
            },
        );
        store.limiter(|c| &mut c.limits);
        store
            .set_fuel(limits.fuel)
            .map_err(|e| WasmError::Trap(e.to_string()))?;
        let ticks = limits.timeout.as_millis() as u64 / TICK.as_millis() as u64 + 1;
        store.set_epoch_deadline(ticks);
        Ok(store)
    }

    /// Takes every place of the background lane, for a test that needs the instance to be busy.
    #[cfg(test)]
    pub fn occupy_background(&self) -> tokio::sync::OwnedSemaphorePermit {
        let n = self.background.available_permits() as u32;
        self.background
            .clone()
            .try_acquire_many_owned(n)
            .expect("the lane is free")
    }

    /// A call that nobody is waiting on at a page (an event, a call from outside): it may use about half
    /// of the slots, so a flood of them leaves the rest to people. `Busy` if no place is free in time.
    pub async fn call_in_background(
        self: &Arc<Self>,
        component: Component,
        request: Vec<u8>,
        limits: Limits,
        caller: Option<Caller>,
    ) -> Result<Value, WasmError> {
        let _lane = tokio::time::timeout(WAIT_FOR_SLOT, self.background.clone().acquire_owned())
            .await
            .map_err(|_| WasmError::Busy)?
            .map_err(|_| WasmError::Busy)?;
        self.call(component, request, limits, caller).await
    }

    /// One call: a new instance, the request in, the answer out.
    pub async fn call(
        self: &Arc<Self>,
        component: Component,
        request: Vec<u8>,
        limits: Limits,
        caller: Option<Caller>,
    ) -> Result<Value, WasmError> {
        if request.len() > MAX_IO_BYTES {
            return Err(WasmError::TooLarge);
        }
        let request = String::from_utf8(request).map_err(|_| WasmError::BadAnswer)?;
        let permit = tokio::time::timeout(WAIT_FOR_SLOT, self.slots.clone().acquire_owned())
            .await
            .map_err(|_| WasmError::Busy)?
            .map_err(|_| WasmError::Busy)?;
        let me = self.clone();
        let answer = tokio::task::spawn_blocking(move || {
            let _slot = permit;
            me.run(&component, request, limits, caller)
        })
        .await
        .map_err(|e| WasmError::Trap(e.to_string()))??;
        if answer.len() > MAX_IO_BYTES {
            return Err(WasmError::TooLarge);
        }
        let v: Value = serde_json::from_str(&answer).map_err(|_| WasmError::BadAnswer)?;
        let ok = v
            .get("status")
            .and_then(Value::as_u64)
            .is_some_and(|s| (100..600).contains(&s));
        if !ok {
            return Err(WasmError::BadAnswer);
        }
        Ok(v)
    }

    fn run(
        &self,
        c: &Component,
        request: String,
        limits: Limits,
        caller: Option<Caller>,
    ) -> Result<String, WasmError> {
        let mut store = self.store(limits, caller)?;
        let linker = self.linker()?;
        let blame = |e: wasmtime::Error| match e.downcast_ref::<Trap>() {
            Some(Trap::OutOfFuel) => WasmError::Fuel,
            Some(Trap::Interrupt) => WasmError::Timeout,
            _ => WasmError::Trap(format!("{e:#}")),
        };
        let instance = linker.instantiate(&mut store, c).map_err(blame)?;
        let handle = instance
            .get_typed_func::<(String,), (String,)>(&mut store, "handle")
            .map_err(blame)?;
        let (answer,) = handle.call(&mut store, (request,)).map_err(blame)?;
        Ok(answer)
    }
}

/// Components for the tests, written as text and turned into binaries while the test runs.
#[cfg(test)]
pub mod test_modules {
    /// The shell every module shares: a bump allocator for what the host passes in, and `handle` as the
    /// canonical ABI wants it (arguments `ptr len`, the answer as a pointer to `ptr len` in memory).
    fn component(extra: &str, handle_body: &str, memory_pages: u32) -> String {
        format!(
            r#"(component
  (core module $m
    (memory (export "memory") {memory_pages})
    (global $bump (mut i32) (i32.const 8192))
    (global $calls (mut i32) (i32.const 0))
    (data (i32.const 0) "{{\"status\":200,\"body\":0}}")
    {extra}
    (func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32)
      (local $p i32)
      (local.set $p (global.get $bump))
      (global.set $bump (i32.add (global.get $bump) (local.get 3)))
      (local.get $p))
    (func (export "handle") (param $ptr i32) (param $len i32) (result i32)
      {handle_body}))
  (core instance $i (instantiate $m))
  (func (export "handle") (param "request" string) (result string)
    (canon lift (core func $i "handle") (memory (core memory $i "memory")) (realloc (core func $i "cabi_realloc")))))"#
        )
    }

    pub fn wasm(text: &str) -> Vec<u8> {
        wat::parse_str(text).expect("the test component is valid")
    }

    /// Answers `{"status":200,"body":<the request>}`: the request comes back as the body.
    pub fn echo() -> Vec<u8> {
        wasm(&component(
            r#"(data (i32.const 64) "{\"status\":200,\"body\":")"#,
            r#"(memory.copy (i32.const 64) (i32.const 64) (i32.const 0))
      (memory.copy (i32.add (i32.const 64) (i32.const 21)) (local.get $ptr) (local.get $len))
      (i32.store8 (i32.add (i32.const 85) (local.get $len)) (i32.const 125))
      (i32.store (i32.const 32) (i32.const 64))
      (i32.store (i32.const 36) (i32.add (local.get $len) (i32.const 22)))
      (i32.const 32)"#,
            2,
        ))
    }

    /// Answers `{"status":<status>,"body":0}` to everything: a module that takes (2xx) or refuses an
    /// event or a call. The later data segment overwrites the shell's own answer.
    pub fn answering(status: u16) -> Vec<u8> {
        wasm(&component(
            &format!(r#"(data (i32.const 0) "{{\"status\":{status},\"body\":0}}")"#),
            "(i32.store (i32.const 32) (i32.const 0))\n      (i32.store (i32.const 36) (i32.const 23))\n      (i32.const 32)",
            1,
        ))
    }

    /// Counts its calls in a global and answers with the count as one digit.
    pub fn counter() -> Vec<u8> {
        wasm(&component(
            "",
            r#"(global.set $calls (i32.add (global.get $calls) (i32.const 1)))
      (i32.store8 (i32.const 21) (i32.add (i32.const 48) (global.get $calls)))
      (i32.store (i32.const 32) (i32.const 0))
      (i32.store (i32.const 36) (i32.const 23))
      (i32.const 32)"#,
            1,
        ))
    }

    /// Never returns.
    pub fn forever() -> Vec<u8> {
        wasm(&component("", "(loop $l (br $l))\n      (i32.const 0)", 1))
    }

    /// Asks for 64 MiB more memory.
    pub fn greedy() -> Vec<u8> {
        wasm(&component(
            "",
            "(drop (memory.grow (i32.const 1024)))\n      (i32.const 0)",
            1,
        ))
    }

    /// Answers with 1.1 MiB of zeros.
    pub fn bloated() -> Vec<u8> {
        wasm(&component(
            "",
            "(i32.store (i32.const 32) (i32.const 64))\n      (i32.store (i32.const 36) (i32.const 1153434))\n      (i32.const 32)",
            20,
        ))
    }

    /// Answers with something that is not `{status, body}`.
    pub fn mute() -> Vec<u8> {
        wasm(&component(
            "",
            "(i32.store (i32.const 32) (i32.const 8))\n      (i32.store (i32.const 36) (i32.const 3))\n      (i32.const 32)",
            1,
        ))
    }

    /// Asks the host call `api` the fixed `question` `times` times and answers with the last answer of
    /// the host as the body: `{"status":200,"body":<what the host said>}`. Two core modules, because the
    /// import is lowered against the memory of the first and the second needs the lowered function.
    pub fn asks(import: &str, question: &str, times: u32) -> Vec<u8> {
        let escaped: String = question
            .chars()
            .flat_map(|c| match c {
                '"' => vec!['\\', '"'],
                '\\' => vec!['\\', '\\'],
                c => vec![c],
            })
            .collect();
        let n = question.len();
        wasm(&format!(
            r#"(component
  (core module $a
    (memory (export "memory") 16)
    (global $bump (mut i32) (i32.const 524288))
    (func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32)
      (local $p i32)
      (local.set $p (global.get $bump))
      (global.set $bump (i32.add (global.get $bump) (local.get 3)))
      (local.get $p)))
  (core instance $a (instantiate $a))
  (import "{import}" (func $api (param "request" string) (result string)))
  (core func $lowered (canon lower (func $api) (memory (core memory $a "memory")) (realloc (core func $a "cabi_realloc"))))
  (core instance $host (export "api" (func $lowered)))
  (core module $b
    (import "a" "memory" (memory 16))
    (import "host" "api" (func $api (param i32 i32 i32)))
    (data (i32.const 0) "{escaped}")
    (data (i32.const 1024) "{{\"status\":200,\"body\":")
    (func (export "handle") (param $ptr i32) (param $len i32) (result i32)
      (local $i i32) (local $p i32) (local $l i32)
      (loop $again
        (call $api (i32.const 0) (i32.const {n}) (i32.const 4096))
        (local.set $i (i32.add (local.get $i) (i32.const 1)))
        (br_if $again (i32.lt_u (local.get $i) (i32.const {times}))))
      (local.set $p (i32.load (i32.const 4096)))
      (local.set $l (i32.load (i32.const 4100)))
      (memory.copy (i32.const 8192) (i32.const 1024) (i32.const 21))
      (memory.copy (i32.const 8213) (local.get $p) (local.get $l))
      (i32.store8 (i32.add (i32.const 8213) (local.get $l)) (i32.const 125))
      (i32.store (i32.const 4096) (i32.const 8192))
      (i32.store (i32.const 4100) (i32.add (local.get $l) (i32.const 22)))
      (i32.const 4096)))
  (core instance $b (instantiate $b (with "a" (instance $a)) (with "host" (instance $host))))
  (func (export "handle") (param "request" string) (result string)
    (canon lift (core func $b "handle") (memory (core memory $a "memory")) (realloc (core func $a "cabi_realloc")))))"#
        ))
    }

    /// A valid component without `handle`.
    pub fn no_handle() -> Vec<u8> {
        wasm("(component)")
    }
}

#[cfg(test)]
mod tests {
    use super::test_modules::*;
    use super::*;

    fn host() -> WasmHost {
        WasmHost::new().expect("the engine starts")
    }

    fn limits() -> Limits {
        Limits::of(None)
    }

    async fn run(
        h: &Arc<WasmHost>,
        module: &[u8],
        l: Limits,
        req: &str,
    ) -> Result<Value, WasmError> {
        let c = h.compile(module)?;
        h.call(c, req.as_bytes().to_vec(), l, None).await
    }

    #[tokio::test]
    async fn a_module_answers_the_request_it_was_given() {
        let h = Arc::new(host());
        let req = r#"{"event":"call","path":"/x","user":{"id":"u1"}}"#;
        let a = run(&h, &echo(), limits(), req).await.unwrap();
        assert_eq!(a["status"], 200);
        assert_eq!(a["body"]["path"], "/x");
        assert_eq!(a["body"]["user"]["id"], "u1");
    }

    #[tokio::test]
    async fn nothing_is_kept_from_one_call_to_the_next() {
        let h = Arc::new(host());
        let c = h.compile(&counter()).unwrap();
        for _ in 0..3 {
            let a = h
                .call(c.clone(), b"{}".to_vec(), limits(), None)
                .await
                .unwrap();
            assert_eq!(a["body"], 1, "a fresh instance counts from zero every time");
        }
    }

    #[tokio::test]
    async fn a_module_that_runs_out_of_fuel_is_stopped() {
        let h = Arc::new(host());
        let l = Limits::of(Some(&WasmLimits {
            memory_mib: None,
            timeout_ms: None,
            fuel: Some(10_000),
        }));
        let e = run(&h, &forever(), l, "{}").await.unwrap_err();
        assert!(matches!(e, WasmError::Fuel), "{e}");
    }

    #[tokio::test]
    async fn a_module_that_runs_too_long_is_stopped_by_the_clock() {
        let h = Arc::new(host());
        let l = Limits::of(Some(&WasmLimits {
            memory_mib: None,
            timeout_ms: Some(100),
            fuel: Some(2_000_000_000),
        }));
        let t = std::time::Instant::now();
        let e = run(&h, &forever(), l, "{}").await.unwrap_err();
        assert!(matches!(e, WasmError::Timeout), "{e}");
        assert!(t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());
    }

    #[tokio::test]
    async fn a_module_cannot_take_more_memory_than_it_may() {
        let h = Arc::new(host());
        let l = Limits::of(Some(&WasmLimits {
            memory_mib: Some(1),
            timeout_ms: None,
            fuel: None,
        }));
        let e = run(&h, &greedy(), l, "{}").await.unwrap_err();
        assert!(matches!(e, WasmError::Trap(_)), "{e}");
    }

    #[tokio::test]
    async fn the_instance_caps_what_a_manifest_asks_for() {
        let l = Limits::of(Some(&WasmLimits {
            memory_mib: Some(256),
            timeout_ms: Some(10_000),
            fuel: Some(10_000_000_000),
        }));
        assert_eq!(l.memory_bytes, 64 * 1024 * 1024);
        assert_eq!(l.timeout, Duration::from_secs(5));
        assert_eq!(l.fuel, 2_000_000_000);
    }

    #[tokio::test]
    async fn answers_that_are_too_large_or_not_answers_are_refused() {
        let h = Arc::new(host());
        let big = Limits::of(Some(&WasmLimits {
            memory_mib: Some(8),
            timeout_ms: None,
            fuel: None,
        }));
        let e = run(&h, &bloated(), big, "{}").await.unwrap_err();
        assert!(matches!(e, WasmError::TooLarge), "{e}");
        let e = run(&h, &mute(), limits(), "{}").await.unwrap_err();
        assert!(matches!(e, WasmError::BadAnswer), "{e}");
        let c = h.compile(&echo()).unwrap();
        let e = h
            .call(c, vec![b' '; MAX_IO_BYTES + 1], limits(), None)
            .await
            .unwrap_err();
        assert!(matches!(e, WasmError::TooLarge), "{e}");
    }

    #[test]
    fn a_module_may_import_the_host_calls_and_nothing_else() {
        let h = host();
        let q = r#"{"method":"GET","path":"/issues/WORK-1"}"#;
        for host_call in ["api", "fetch", "setting", "verify"] {
            h.compile(&asks(host_call, q, 1))
                .unwrap_or_else(|e| panic!("{host_call} is offered: {e}"));
        }
        for other in ["socket", "wasi:cli/environment", "work:app/other"] {
            let e = h.compile(&asks(other, q, 1));
            assert!(matches!(e, Err(WasmError::Invalid(_))), "{other}");
        }
    }

    #[tokio::test]
    async fn without_a_person_the_host_call_is_refused_not_trapped() {
        // As when a module is only being checked: nobody to act for, so the module is told no.
        let h = Arc::new(host());
        let a = run(
            &h,
            &asks("api", r#"{"method":"GET","path":"/x"}"#, 1),
            limits(),
            "{}",
        )
        .await
        .unwrap();
        assert_eq!(a["body"]["status"], 403);
    }

    #[test]
    fn a_module_that_is_not_what_it_must_be_is_refused() {
        let h = host();
        for (what, bytes) in [
            ("no handle", no_handle()),
            ("text", b"(component)".to_vec()),
            ("garbage", b"\0asm\x01\0\0\0nonsense".to_vec()),
            // A plain module, not a component.
            ("core module", wat::parse_str("(module)").unwrap()),
        ] {
            let e = h.compile(&bytes);
            assert!(matches!(e, Err(WasmError::Invalid(_))), "{what}");
        }
    }
}
