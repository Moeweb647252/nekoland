//! System-service runtime state owned by `Nekoland` (U0-5).

#[derive(Default)]
pub struct SystemRuntime {
    pub accelerometer_claimed: bool,
}
