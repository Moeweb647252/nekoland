//! Input-method service state owned by `Nekoland` (U0-5).

#[derive(Default)]
pub struct ImeRuntime {
    pub fcitx_online: bool,
    pub fcitx_service_owned: bool,
    pub fcitx_osk_mode_requested: bool,
    pub password_focus_pending: bool,
}
