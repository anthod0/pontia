use pontia_core::error::{Error, Result};

use super::RuntimeStartRequest;

pub(super) fn validate_runtime_environment(request: &RuntimeStartRequest) -> Result<()> {
    for name in request.environment.keys() {
        let valid_name = name.bytes().enumerate().all(|(index, byte)| {
            byte == b'_' || byte.is_ascii_alphabetic() || (index > 0 && byte.is_ascii_digit())
        });
        if name.is_empty() || !valid_name || name == "PONTIA_HOME" {
            return Err(Error::Domain(format!(
                "invalid runtime environment variable name: {name}"
            )));
        }
    }
    Ok(())
}
