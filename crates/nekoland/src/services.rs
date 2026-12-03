//! Handles to the auxiliary threads started by the compositor (U0-5).

use std::sync::mpsc::Sender;

use crate::loader::LoaderRequest;

#[derive(Default)]
pub struct ServiceHandles {
    pub loader: Option<Sender<LoaderRequest>>,
    pub dbus: Option<async_channel::Sender<crate::dbus::DbusRequest>>,
}
