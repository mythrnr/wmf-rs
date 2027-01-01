#![no_std]

extern crate alloc;

use alloc::string::{String, ToString};

use wasm_bindgen::prelude::*;

/// Converts WMF binary data to an SVG string.
///
/// # Arguments
///
/// - `buf` - Byte array of a WMF file
///
/// # Returns
///
/// - SVG string (UTF-8)
/// - On failure, returns a JsValue containing error details
///
/// # Example
///
/// ```js
/// import { convertWmf2Svg } from "wmf-wasm";
///
/// // svg is a string containing SVG data
/// const svg = convertWmf2Svg(wmfBytes);
/// ```
#[wasm_bindgen(js_name = convertWmf2Svg)]
pub fn convert_wmf_to_svg(buf: &[u8]) -> Result<String, JsValue> {
    // When the `console_error_panic_hook` feature is enabled, we can call
    // the `set_panic_hook` function at least once during
    // initialization, and then we will get better error messages if
    // our code ever panics.
    //
    // For more details see
    // https://github.com/rustwasm/console_error_panic_hook#readme
    #[cfg(feature = "console_error_panic_hook")]
    console_error_panic_hook::set_once();

    set_log_level("info");

    let output = wmf_core::converter::convert_to_svg(buf)
        .map_err(|err| JsValue::from(err.to_string()))?;

    Ok(String::from_utf8_lossy(&output).to_string())
}

/// Returns the configuration for the log level `level`, or for "info" if that
/// is not a level.
#[cfg(feature = "tracing")]
fn layer_config(level: &str) -> tracing_wasm::WASMLayerConfig {
    let level = level
        .parse()
        .or_else(|_| "info".parse())
        .expect("\"info\" should be a level");

    tracing_wasm::WASMLayerConfigBuilder::new().set_max_level(level).build()
}

/// Sets the log level (only when the `tracing` feature is enabled).
///
/// Only the first call has an effect, and only before the first call of
/// `convertWmf2Svg`, which sets the level to "info" if none is set.
///
/// # Arguments
///
/// - `level` - "trace", "debug", "info", "warn" or "error". An unknown level
///   stands for "info".
///
/// # Example
///
/// ```js
/// import { setLogLevel } from "wmf-wasm";
/// setLogLevel("debug");
/// // Now debug logs will be shown in the browser console (if tracing feature is enabled)
/// ```
#[cfg(feature = "tracing")]
#[wasm_bindgen(js_name = setLogLevel)]
pub fn set_log_level(level: &str) {
    static INITIALIZED: core::sync::atomic::AtomicBool =
        core::sync::atomic::AtomicBool::new(false);

    if INITIALIZED.load(core::sync::atomic::Ordering::Acquire) {
        return;
    }

    INITIALIZED.store(true, core::sync::atomic::Ordering::Release);

    tracing_wasm::set_as_global_default_with_config(layer_config(level));
}

/// Sets the log level (no-op if `tracing` feature is disabled).
#[cfg(not(feature = "tracing"))]
#[wasm_bindgen(js_name = setLogLevel)]
pub fn set_log_level(_: &str) {
    // NOOP
}

#[cfg(all(test, feature = "tracing"))]
mod tests {
    /// `convert_wmf_to_svg` sets the level, too, and setting it twice in
    /// `tracing_wasm` panics.
    #[test]
    fn log_level_is_set_only_once() {
        for level in ["unknown", "debug"] {
            super::set_log_level(level);
        }

        assert!(tracing_wasm::try_set_as_global_default().is_err());
    }

    #[test]
    fn unknown_log_levels_stand_for_info() {
        for (level, expected) in [
            ("trace", "Trace"),
            ("debug", "Debug"),
            ("info", "Info"),
            ("warn", "Warn"),
            ("error", "Error"),
            ("WARN", "Warn"),
            ("1", "Error"),
            ("5", "Trace"),
            ("0", "Info"),
            ("6", "Info"),
            ("warning", "Info"),
            ("off", "Info"),
            (" warn", "Info"),
            ("", "Info"),
        ] {
            let config = alloc::format!("{:?}", super::layer_config(level));

            assert!(
                config.contains(&alloc::format!("Level({expected})")),
                "{level:?}: {config}",
            );
        }
    }
}
