//! Bridge configuration: where the Python SDK lives, and how we authenticate.

use std::path::PathBuf;

/// Environment variable that points at a directory containing the `onepassword`
/// package (i.e. the SDK's `src` directory).
pub const SDK_SRC_DIR_ENV_VAR: &str = "OP_SDK_PYTHON_PATH";

/// How the bridge should locate the Python SDK.
#[derive(Debug, Clone)]
pub struct BridgeConfig {
    /// Extra entries prepended to `sys.path`.
    pub python_path: Vec<PathBuf>,
    /// Optional interpreter path hint, forwarded to `PYO3_PYTHON` at build time.
    /// At runtime this is informational only (the interpreter is already chosen).
    pub interpreter: Option<PathBuf>,
}

impl Default for BridgeConfig {
    fn default() -> Self {
        Self {
            python_path: default_search_path(),
            interpreter: None,
        }
    }
}

impl BridgeConfig {
    /// Build a config whose search path is `[explicit] + defaults`.
    #[must_use]
    pub fn with_python_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.python_path.insert(0, path.into());
        self
    }

    /// Resolve the SDK `src` directory to import from.
    ///
    /// Order: `OP_SDK_PYTHON_PATH`, a development checkout next to the crate,
    /// then an installed distribution on the default interpreter path.
    ///
    /// # Errors
    ///
    /// Returns an error string when no candidate containing `onepassword/` is found.
    pub fn resolve_sdk_src(&self) -> Result<PathBuf, String> {
        for candidate in &self.python_path {
            if candidate.join("onepassword").is_dir() {
                return Ok(candidate.clone());
            }
        }
        Err(format!(
            "no directory containing an `onepassword` package in search path {:?}; \
             set {SDK_SRC_DIR_ENV_VAR} to the SDK's src directory",
            self.python_path
        ))
    }
}

fn default_search_path() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(value) = std::env::var(SDK_SRC_DIR_ENV_VAR) {
        paths.push(PathBuf::from(value));
    }
    // Development checkout: <repo>/python/onepassword-sdk-python/src
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let repo_root = manifest
        .parent()
        .and_then(|p| p.parent())
        .map(std::path::Path::to_path_buf);
    if let Some(root) = repo_root {
        let checkout = root.join("python/onepassword-sdk-python/src");
        if checkout.is_dir() {
            paths.push(checkout);
        }
    }
    paths
}
