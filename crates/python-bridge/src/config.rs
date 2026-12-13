//! Bridge configuration: where the Python SDK lives, and how we authenticate.

use std::path::PathBuf;

/// Environment variable that points at a directory containing the `onepassword`
/// package (i.e. the SDK's `src` directory).
///
/// Only needed when the SDK is used from a source checkout. An installed
/// `onepassword-sdk` distribution is discovered automatically.
pub const SDK_SRC_DIR_ENV_VAR: &str = "OP_SDK_PYTHON_PATH";

/// Environment variable pinning the required `onepassword-sdk` version.
///
/// The bridge warns (it does not fail) when the installed distribution version
/// differs from this value, because the generated Rust types mirror one release.
pub const SDK_VERSION_CHECK_ENV_VAR: &str = "OP_SDK_REQUIRED_VERSION";

/// The SDK release the generated Rust types mirror.
pub const SDK_VERSION: &str = "0.5.0";

/// Distribution name on PyPI.
pub const SDK_DISTRIBUTION: &str = "onepassword-sdk";

/// Linux CPU architectures the SDK ships native libraries for.
///
/// Matched against `platform.machine()` as reported by the embedded interpreter:
/// `x86_64` (also `amd64`) and `aarch64` (also `arm64`).
pub const SUPPORTED_ARCHES: &[&str] = &["x86_64", "amd64", "aarch64", "arm64"];

/// Return the current architecture if the bundled SDK can run on it.
///
/// Returns `Err` with the observed architecture when it is not supported, so the
/// caller can report a clear message instead of a Python traceback.
///
/// # Errors
///
/// Returns the machine architecture string when it is not one of
/// [`SUPPORTED_ARCHES`].
pub fn check_architecture(machine: &str) -> Result<(), String> {
    let normalized = machine.to_ascii_lowercase();
    if SUPPORTED_ARCHES.contains(&normalized.as_str()) {
        Ok(())
    } else {
        Err(machine.to_string())
    }
}

/// How the bridge should locate the Python SDK.
#[derive(Debug, Clone)]
pub struct BridgeConfig {
    /// Extra entries prepended to `sys.path`.
    ///
    /// Empty by default: the SDK comes from the interpreter's installed
    /// `onepassword-sdk` distribution. Set `OP_SDK_PYTHON_PATH` (or call
    /// [`BridgeConfig::with_python_path`]) to import a source checkout instead.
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

    /// Resolve an explicit SDK source directory to import from, if one was given.
    ///
    /// Returns `Ok(None)` when no explicit path is configured, meaning the bridge
    /// will import the installed `onepassword-sdk` distribution instead.
    ///
    /// # Errors
    ///
    /// Returns an error string when a configured path does not contain an
    /// `onepassword` package.
    pub fn resolve_sdk_src(&self) -> Result<Option<PathBuf>, String> {
        for candidate in &self.python_path {
            if candidate.join("onepassword").is_dir() {
                return Ok(Some(candidate.clone()));
            }
        }
        if self.python_path.is_empty() {
            return Ok(None);
        }
        Err(format!(
            "no directory containing an `onepassword` package in search path {:?}; \
             install the {SDK_DISTRIBUTION} distribution, or point {SDK_SRC_DIR_ENV_VAR} \
             at the SDK's src directory",
            self.python_path
        ))
    }
}

fn default_search_path() -> Vec<PathBuf> {
    // Only an explicit override is honored at runtime; the default is the installed
    // distribution, which needs no path entry.
    match std::env::var(SDK_SRC_DIR_ENV_VAR) {
        Ok(value) if !value.is_empty() => vec![PathBuf::from(value)],
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_path_is_preferred() {
        let config = BridgeConfig {
            python_path: Vec::new(),
            interpreter: None,
        }
        .with_python_path("/explicit");
        assert_eq!(config.python_path, vec![PathBuf::from("/explicit")]);
    }

    #[test]
    fn with_python_path_prepends() {
        let config = BridgeConfig {
            python_path: vec![PathBuf::from("/second")],
            interpreter: None,
        }
        .with_python_path("/first");
        assert_eq!(
            config.python_path,
            vec![PathBuf::from("/first"), PathBuf::from("/second")]
        );
    }

    #[test]
    fn resolves_first_candidate_containing_package() {
        let temp = std::env::temp_dir().join(format!("op-sdk-resolve-{}", std::process::id()));
        let package = temp.join("onepassword");
        std::fs::create_dir_all(&package).expect("create temp package");
        let config = BridgeConfig {
            python_path: vec![PathBuf::from("/definitely/missing"), temp.clone()],
            interpreter: None,
        };
        assert_eq!(config.resolve_sdk_src().ok(), Some(Some(temp.clone())));
        std::fs::remove_dir_all(&temp).ok();
    }

    #[test]
    fn empty_path_means_installed_distribution() {
        let config = BridgeConfig {
            python_path: Vec::new(),
            interpreter: None,
        };
        assert_eq!(config.resolve_sdk_src().ok(), Some(None));
    }

    #[test]
    fn errors_when_configured_candidate_has_no_package() {
        let config = BridgeConfig {
            python_path: vec![PathBuf::from("/definitely/missing")],
            interpreter: None,
        };
        let err = config.resolve_sdk_src().expect_err("must fail");
        assert!(err.contains(SDK_DISTRIBUTION), "{err}");
        assert!(err.contains(SDK_SRC_DIR_ENV_VAR), "{err}");
    }

    #[test]
    fn default_and_explicit_interpreter_are_independent() {
        let config = BridgeConfig::default();
        assert!(config.interpreter.is_none());
    }

    #[test]
    fn supports_both_linux_architectures() {
        assert_eq!(check_architecture("x86_64"), Ok(()));
        assert_eq!(check_architecture("amd64"), Ok(()));
        assert_eq!(check_architecture("aarch64"), Ok(()));
        assert_eq!(check_architecture("arm64"), Ok(()));
    }

    #[test]
    fn architecture_check_is_case_insensitive() {
        assert_eq!(check_architecture("AArch64"), Ok(()));
        assert_eq!(check_architecture("X86_64"), Ok(()));
    }

    #[test]
    fn rejects_unsupported_architectures() {
        for machine in ["i686", "riscv64", "powerpc64", "s390x"] {
            assert_eq!(
                check_architecture(machine),
                Err(machine.to_string()),
                "{machine} must be rejected"
            );
        }
    }
}
