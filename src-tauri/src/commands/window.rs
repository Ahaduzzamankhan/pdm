//! Window chrome commands used by the custom title bar.
//!
//! Delegating to Rust keeps the webview free of window permissions beyond
//! dragging.

use tauri::WebviewWindow;

use crate::error::AppError;

#[tauri::command]
pub fn window_minimize(window: WebviewWindow) -> Result<(), AppError> {
    window.minimize()?;
    Ok(())
}

#[tauri::command]
pub fn window_toggle_maximize(window: WebviewWindow) -> Result<bool, AppError> {
    let maximized = window.is_maximized()?;
    if maximized {
        window.unmaximize()?;
    } else {
        window.maximize()?;
    }
    Ok(!maximized)
}

#[tauri::command]
pub fn window_is_maximized(window: WebviewWindow) -> Result<bool, AppError> {
    Ok(window.is_maximized()?)
}

#[tauri::command]
pub fn window_close(window: WebviewWindow) -> Result<(), AppError> {
    window.close()?;
    Ok(())
}
