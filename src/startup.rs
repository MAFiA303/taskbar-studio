use crate::theme::{reg_delete_value, reg_read_string, reg_write_string};
use crate::win32::current_exe_path;

pub const MINIMIZED_ARG: &str = "--minimized";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "TaskbarStudio";

fn command() -> String {
    format!("\"{}\" {}", current_exe_path(), MINIMIZED_ARG)
}

pub fn is_enabled() -> bool {
    match reg_read_string(RUN_KEY, VALUE_NAME) {
        Some(v) => v.eq_ignore_ascii_case(&command()),
        None => false,
    }
}

pub fn set_enabled(enabled: bool) -> Result<(), String> {
    if enabled {
        reg_write_string(RUN_KEY, VALUE_NAME, &command()).map_err(|e| format!("Could not update sign-in startup ({}).", e))
    } else {
        reg_delete_value(RUN_KEY, VALUE_NAME);
        Ok(())
    }
}
