//! What the facade needs from its host: the ports, the settings, the language data and rules,
//! and the device it runs on. The host builds one per call or per session.

use brain_core::credibility::Rules;
use brain_core::freshness::FreshnessPolicy;
use brain_core::lang::Vocabulary;
use brain_core::ports::{BlobPort, ClockPort, FetchPort, PdfTextPort, PermitPort};
use brain_core::settings::Settings;
use brain_sources::archive::Archiver;

#[derive(Clone, Copy)]
pub struct Env<'a> {
    pub permit: &'a dyn PermitPort,
    pub fetch: &'a dyn FetchPort,
    pub pdf: &'a dyn PdfTextPort,
    /// Used only for full copies the user asked for (FR-096).
    pub blobs: &'a dyn BlobPort,
    pub clock: &'a dyn ClockPort,
    pub settings: &'a Settings,
    pub vocabulary: &'a Vocabulary,
    pub freshness: &'a FreshnessPolicy,
    pub rules: &'a Rules,
    /// The device id, registered in `known_devices` before any device-scoped write.
    pub device: &'a str,
}

impl Env<'_> {
    pub(crate) fn archiver(&self) -> Archiver<'_> {
        Archiver {
            permit: self.permit,
            fetch: self.fetch,
            blobs: self.blobs,
            clock: self.clock,
            device: self.device,
        }
    }
}
