//! The interpreter-owning thread and the client handle shared with Rust.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::thread::{self, JoinHandle};

use pyo3::prelude::*;
use pyo3::types::PyAnyMethods;
use serde_json::{json, Value};
use tokio::sync::oneshot;

use crate::config::BridgeConfig;
use crate::error::{BridgeError, Result};
use crate::operation::{Operation, OperationResult};

/// Authentication accepted by [`Bridge::authenticate`].
#[derive(Debug, Clone)]
pub enum Auth {
    /// A 1Password service account token (`ops_...`).
    ServiceAccount(String),
    /// A 1Password desktop app account name.
    Desktop(String),
}

enum Command {
    Authenticate {
        auth: Auth,
        integration_name: String,
        integration_version: String,
        reply: oneshot::Sender<Result<()>>,
    },
    Invoke {
        operation: Operation,
        reply: oneshot::Sender<Result<OperationResult>>,
    },
    Shutdown,
}

/// Handle to the interpreter thread.
///
/// All clones share the single Python client owned by the thread; dropping the
/// last handle shuts the thread down.
pub struct Bridge {
    tx: SyncSender<Command>,
    thread: Option<JoinHandle<()>>,
}

impl Bridge {
    /// Start the interpreter thread and wait until CPython and the SDK are ready.
    ///
    /// # Errors
    ///
    /// Returns an error when the thread cannot start, CPython fails to initialize,
    /// or the `onepassword-sdk` package cannot be imported.
    pub fn new(config: BridgeConfig) -> Result<Self> {
        // Check the host architecture before starting the interpreter. The SDK ships
        // native libraries for x86_64 and aarch64 only; anything else must fail with a
        // clear message rather than a Python ImportError deep in the core.
        crate::config::check_architecture(std::env::consts::ARCH)
            .map_err(BridgeError::UnsupportedPlatform)?;

        let sdk_src = config.resolve_sdk_src().map_err(BridgeError::SdkNotFound)?;
        let (tx, rx) = sync_channel(64);
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();

        let thread = thread::Builder::new()
            .name("op-sdk-python".to_string())
            .spawn(move || run_thread(sdk_src, rx, ready_tx))
            .map_err(|e| BridgeError::ThreadStart(e.to_string()))?;

        match ready_rx.recv() {
            Ok(Ok(())) => Ok(Self {
                tx,
                thread: Some(thread),
            }),
            Ok(Err(message)) => {
                let _ = thread.join();
                Err(BridgeError::Python { message })
            }
            Err(_) => {
                let _ = thread.join();
                Err(BridgeError::ThreadStart("interpreter thread exited".into()))
            }
        }
    }

    /// Authenticate and store the SDK client in the interpreter thread.
    ///
    /// # Errors
    ///
    /// Returns [`BridgeError::Sdk`] with the core's exception kind on rejection.
    pub async fn authenticate(
        &self,
        auth: Auth,
        integration_name: impl Into<String>,
        integration_version: impl Into<String>,
    ) -> Result<()> {
        let (reply, rx) = oneshot::channel();
        self.send(Command::Authenticate {
            auth,
            integration_name: integration_name.into(),
            integration_version: integration_version.into(),
            reply,
        })?;
        rx.await.map_err(|_| BridgeError::ThreadGone)?
    }

    /// Run an invocation and return its raw JSON result.
    ///
    /// # Errors
    ///
    /// Returns an error when the client is not authenticated, the payload exceeds
    /// the message limit, or the core raises.
    pub async fn invoke(&self, operation: Operation) -> Result<OperationResult> {
        let (reply, rx) = oneshot::channel();
        self.send(Command::Invoke { operation, reply })?;
        rx.await.map_err(|_| BridgeError::ThreadGone)?
    }

    fn send(&self, command: Command) -> Result<()> {
        self.tx.send(command).map_err(|_| BridgeError::ThreadGone)
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        let _ = self.tx.send(Command::Shutdown);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

fn run_thread(
    sdk_src: Option<PathBuf>,
    rx: Receiver<Command>,
    ready: std::sync::mpsc::Sender<std::result::Result<(), String>>,
) {
    let initialized = Python::attach(|py| initialize(py, sdk_src.as_deref()));
    if let Err(message) = initialized {
        let _ = ready.send(Err(message));
        return;
    }
    let _ = ready.send(Ok(()));

    let mut state = State { inner: None };
    while let Ok(command) = rx.recv() {
        match command {
            Command::Authenticate {
                auth,
                integration_name,
                integration_version,
                reply,
            } => {
                let result = Python::attach(|py| {
                    state
                        .authenticate(py, auth, &integration_name, &integration_version)
                        .map_err(|err| to_bridge_error(py, err))
                });
                let _ = reply.send(result);
            }
            Command::Invoke { operation, reply } => {
                let result = Python::attach(|py| {
                    state
                        .invoke(py, operation)
                        .map_err(|err| to_bridge_error(py, err))
                });
                let _ = reply.send(result);
            }
            Command::Shutdown => break,
        }
    }
}

struct State {
    inner: Option<Py<PyAny>>,
}

/// Resolve the site-packages directory of the active virtualenv, if any.
///
/// Reads `VIRTUAL_ENV` and returns the `site-packages` directory inside it. Returns
/// `None` when the variable is unset or the directory does not exist.
fn venv_site_packages() -> Option<PathBuf> {
    let venv = std::env::var_os("VIRTUAL_ENV").map(PathBuf::from)?;
    let lib = venv.join("lib");
    let entries = std::fs::read_dir(&lib).ok()?;
    for entry in entries.flatten() {
        let candidate = entry.path().join("site-packages");
        if candidate.is_dir() {
            return Some(candidate);
        }
    }
    None
}

/// Read the installed `onepassword-sdk` version via `importlib.metadata`.
fn installed_version(py: Python<'_>) -> PyResult<String> {
    py.import("importlib.metadata")?
        .call_method1("version", (crate::config::SDK_DISTRIBUTION,))?
        .extract()
}

/// Initialize CPython and make the SDK importable.
///
/// With no explicit source directory the SDK comes from the installed
/// `onepassword-sdk` distribution. Otherwise `sdk_src` is prepended to `sys.path`.
fn initialize(py: Python<'_>, sdk_src: Option<&Path>) -> std::result::Result<(), String> {
    let import = |py: Python<'_>| -> PyResult<()> {
        // The embedded interpreter does not inherit a virtualenv automatically: CPython
        // finds site-packages relative to the executable path, and a venv is detected by
        // the `pyvenv.cfg` next to it. When `VIRTUAL_ENV` is set, add its site-packages
        // to `sys.path` so the installed distribution is importable regardless of `PATH`.
        if let Some(venv) = venv_site_packages() {
            py.import("sys")?
                .getattr("path")?
                .call_method1("insert", (0, venv.to_string_lossy().to_string()))?;
        }
        if let Some(src) = sdk_src {
            py.import("sys")?
                .getattr("path")?
                .call_method1("insert", (0, src.to_string_lossy().to_string()))?;
        }
        py.import("onepassword")?;
        py.import("json")?;
        py.import("asyncio")?;
        Ok(())
    };

    // Compare the installed distribution against the release the generated types
    // mirror. A mismatch is not fatal, but it is reported so drift is visible.
    if let Ok(version) = installed_version(py) {
        let required = std::env::var(crate::config::SDK_VERSION_CHECK_ENV_VAR)
            .unwrap_or_else(|_| crate::config::SDK_VERSION.to_string());
        if version != required {
            eprintln!(
                "warning: {dist} {version} is installed but this crate mirrors {required}; \
                 operation or field drift is possible",
                dist = crate::config::SDK_DISTRIBUTION,
            );
        }
    }

    import(py).map_err(|err| {
        format!(
            "failed to import {dist} (required version {SDK_VERSION}): {err:?}; \
             install it with `pip install {dist}=={SDK_VERSION}`",
            dist = crate::config::SDK_DISTRIBUTION,
            SDK_VERSION = crate::config::SDK_VERSION,
        )
    })
}

impl State {
    fn authenticate(
        &mut self,
        py: Python<'_>,
        auth: Auth,
        integration_name: &str,
        integration_version: &str,
    ) -> PyResult<()> {
        let client_module = py.import("onepassword.client")?;
        let auth_obj: Py<PyAny> = match auth {
            Auth::ServiceAccount(token) => pyo3::IntoPyObject::into_pyobject(token, py)?
                .into_any()
                .unbind(),
            Auth::Desktop(account) => py
                .import("onepassword.defaults")?
                .getattr("DesktopAuth")?
                .call1((account,))?
                .unbind(),
        };

        let coroutine = client_module
            .getattr("Client")?
            .getattr("authenticate")?
            .call1((auth_obj, integration_name, integration_version))?;
        let client = run_coroutine(py, coroutine)?;

        let inner = client.getattr("secrets")?.getattr("inner_client")?;
        self.inner = Some(inner.unbind());
        Ok(())
    }

    fn invoke(&mut self, py: Python<'_>, operation: Operation) -> PyResult<OperationResult> {
        let json_module = py.import("json")?;
        let size = serde_json::to_vec(&operation.parameters)
            .map_err(|e| py_err("ValueError", &e.to_string()))?
            .len();
        if size > crate::operation::MESSAGE_LIMIT {
            return Err(crate::operation::over_limit(size));
        }

        let result = if operation.raw {
            let envelope = build_envelope(py, &json_module, &operation, None)?;
            let core = py
                .import("onepassword.core")?
                .getattr("UniffiCore")?
                .call0()?;
            core.call_method1("invoke_sync", (envelope,))?
        } else {
            let inner = self
                .inner
                .as_ref()
                .ok_or_else(|| py_err("RuntimeError", "client is not authenticated"))?
                .bind(py);
            let client_id = inner.getattr("client_id")?;
            let envelope = build_envelope(py, &json_module, &operation, Some(client_id))?;
            let coroutine = inner.call_method1("invoke", (envelope,))?;
            run_coroutine(py, coroutine)?
        };

        let json: String = result.extract()?;
        Ok(OperationResult { json })
    }
}

/// Run a coroutine to completion on a fresh event loop.
///
/// A fresh loop per call avoids leaving the interpreter's default loop in a
/// half-run state and matches `asyncio.run` semantics the Python examples use.
fn run_coroutine<'py>(
    py: Python<'py>,
    coroutine: Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let asyncio = py.import("asyncio")?;
    asyncio.call_method1("run", (coroutine,))
}

/// Build the `{"invocation": {"clientId": ..., "parameters": {"name": ..., "parameters": ...}}}`
/// dictionary by serializing JSON in Rust and parsing it once in Python.
///
/// The `clientId` is read from the live `InnerClient` so desktop re-authentication
/// (which replaces the id) stays consistent.
fn build_envelope<'py>(
    _py: Python<'py>,
    json_module: &Bound<'py, PyAny>,
    operation: &Operation,
    client_id: Option<Bound<'py, PyAny>>,
) -> PyResult<Bound<'py, PyAny>> {
    let payload = operation.parameters.clone();
    if !payload.is_object() {
        return Err(py_err(
            "ValueError",
            "operation parameters must be a JSON object",
        ));
    }

    let inner = json!({
        "name": operation.name,
        "parameters": payload,
    });

    let mut invocation = serde_json::Map::new();
    if let Some(id) = client_id {
        let json_id: String = json_module.call_method1("dumps", (id,))?.extract()?;
        let parsed: Value =
            serde_json::from_str(&json_id).map_err(|e| py_err("ValueError", &e.to_string()))?;
        invocation.insert("clientId".into(), parsed);
    }
    invocation.insert("parameters".into(), inner);

    let text = serde_json::to_string(&json!({ "invocation": invocation }))
        .map_err(|e| py_err("ValueError", &e.to_string()))?;
    json_module.call_method1("loads", (text,))
}

fn py_err(kind: &str, message: &str) -> PyErr {
    pyo3::exceptions::PyRuntimeError::new_err(format!("{kind}: {message}"))
}

fn to_bridge_error(py: Python<'_>, err: PyErr) -> BridgeError {
    let value = err.into_value(py);
    let bound = value.bind(py);
    let kind = bound
        .get_type()
        .name()
        .map(|name| name.to_string())
        .unwrap_or_else(|_| "Python".into());
    let message = bound
        .str()
        .map(|s| s.to_string())
        .unwrap_or_else(|_| kind.clone());
    BridgeError::Sdk { kind, message }
}
