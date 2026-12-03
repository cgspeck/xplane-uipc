//! The user aircraft's `.acf` file, used by diagnostics and by mapping
//! resolution to choose an aircraft layer. Main thread only.

#[allow(non_upper_case_globals)]
#[allow(non_camel_case_types)]
#[allow(non_snake_case)]
#[allow(dead_code)]
mod bindings {
    include!(concat!(env!("OUT_DIR"), "/bindings.rs"));
}
use bindings::*;

use std::ffi::c_char;

/// The user aircraft's `.acf` file name and full path, as X-Plane gives them
/// (the path may mix `\` and `/`). Empty strings if X-Plane gives nothing.
pub fn user_aircraft_model() -> (String, String) {
    let mut file = [0u8; 256];
    let mut path = [0u8; 512];
    unsafe {
        XPLMGetNthAircraftModel(
            0,
            file.as_mut_ptr() as *mut c_char,
            path.as_mut_ptr() as *mut c_char,
        )
    };
    (c_buf_to_string(&file), c_buf_to_string(&path))
}

/// Text up to the first NUL, with invalid UTF-8 replaced.
pub fn c_buf_to_string(buf: &[u8]) -> String {
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn c_buf_stops_at_nul() {
        assert_eq!(c_buf_to_string(b"b738.acf\0junk"), "b738.acf");
        assert_eq!(c_buf_to_string(b"no nul"), "no nul");
        assert_eq!(c_buf_to_string(b"\0"), "");
    }
}
