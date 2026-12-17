//! Dataset loading, one strategy per target:
//!   desktop — the bundles are embedded (`include_bytes!`), the app works offline;
//!   web     — the selected dataset's bundle is fetched lazily as an asset.
//! Both decode through the same `coh_data` path; the bytes are gz-sniffed because a
//! static host may transparently gunzip a `.gz` (Content-Encoding) before we see it.

use coh_data::io_acquisition::IoAcquisition;
use coh_data::{DatasetId, PowerDatabase};
use std::sync::Arc;

/// The contract's schema descriptor, embedded from the SAME regen the bundles come
/// from. Asserted at every load edge (not just the roundtrip test): a contract whose
/// atom tuple order drifted from this build's decoder must refuse to load — a
/// tuple-tail reorder of the string-typed fields would otherwise decode cleanly and
/// ship wrong data as authoritative.
const SCHEMA_VERSION_JSON: &str = include_str!("../../../contract/schema-version.json");

pub async fn load(id: DatasetId) -> Result<Arc<PowerDatabase>, String> {
    coh_data::database::assert_schema_version(SCHEMA_VERSION_JSON).map_err(|e| e.to_string())?;
    let bytes = bundle_bytes(id).await?;
    #[cfg(target_arch = "wasm32")]
    loading_card_on_screen().await;
    let db = if bytes.starts_with(&[0x1f, 0x8b]) {
        PowerDatabase::from_gz_bytes(&bytes)
    } else {
        PowerDatabase::from_bundle_json(std::str::from_utf8(&bytes).map_err(|e| e.to_string())?)
    }
    .map_err(|e| e.to_string())?;
    Ok(Arc::new(db))
}

/// Parsing freezes the page, so first wait for index.html to lift its boot screen and the
/// step-2 card to paint. Without this the card is drawn and removed while still hidden.
#[cfg(target_arch = "wasm32")]
async fn loading_card_on_screen() {
    const JS: &str = r#"
        await new Promise(function (done) {
            var start = Date.now(), ended = false;
            function end() { if (!ended) { ended = true; done(); } }
            (function check() {
                if (document.documentElement.classList.contains('sk-styled') || Date.now() - start > 25000) {
                    requestAnimationFrame(function () { requestAnimationFrame(end); });
                    setTimeout(end, 250); // rAF never fires in a background tab
                } else setTimeout(check, 50);
            })();
        });
        return true;
    "#;
    let _ = dioxus::prelude::document::eval(JS).await;
}

/// The IO-acquisition map for one dataset — the routes the dataset's own recipe data states,
/// which the converter ships beside the bundle, never inside it. Loaded lazily by the
/// enhancement list rather than at startup: the bundle is one gzip every session parses, and a
/// map no build reads until it opens a shopping list must not ride that parse.
pub async fn load_io_acquisition(id: DatasetId) -> Result<Arc<IoAcquisition>, String> {
    let bytes = io_acquisition_bytes(id).await?;
    // The same gzip sniff the bundle gets: a static host may transparently gunzip before we
    // see it, and the JSON underneath parses through the same serde shape either way.
    let acquisition = if bytes.starts_with(&[0x1f, 0x8b]) {
        coh_data::io_acquisition::io_acquisition(&bytes)?
    } else {
        serde_json::from_str(std::str::from_utf8(&bytes).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?
    };
    Ok(Arc::new(acquisition))
}

#[cfg(not(target_arch = "wasm32"))]
async fn io_acquisition_bytes(id: DatasetId) -> Result<Vec<u8>, String> {
    Ok(match id {
        DatasetId::Homecoming => {
            include_bytes!("../assets/contract/homecoming/io-acquisition.json.gz").to_vec()
        }
        DatasetId::Rebirth => {
            include_bytes!("../assets/contract/rebirth/io-acquisition.json.gz").to_vec()
        }
        DatasetId::Thunderspy => {
            include_bytes!("../assets/contract/thunderspy/io-acquisition.json.gz").to_vec()
        }
        DatasetId::Brainstorm => {
            include_bytes!("../assets/contract/brainstorm/io-acquisition.json.gz").to_vec()
        }
    })
}

#[cfg(target_arch = "wasm32")]
async fn io_acquisition_bytes(id: DatasetId) -> Result<Vec<u8>, String> {
    use dioxus::prelude::*;
    static HC: Asset = asset!("/assets/contract/homecoming/io-acquisition.json.gz");
    static RB: Asset = asset!("/assets/contract/rebirth/io-acquisition.json.gz");
    static TS: Asset = asset!("/assets/contract/thunderspy/io-acquisition.json.gz");
    static BS: Asset = asset!("/assets/contract/brainstorm/io-acquisition.json.gz");
    let url = match id {
        DatasetId::Homecoming => HC.to_string(),
        DatasetId::Rebirth => RB.to_string(),
        DatasetId::Thunderspy => TS.to_string(),
        DatasetId::Brainstorm => BS.to_string(),
    };
    fetch_asset(&url).await
}

#[cfg(not(target_arch = "wasm32"))]
async fn bundle_bytes(id: DatasetId) -> Result<Vec<u8>, String> {
    Ok(match id {
        DatasetId::Homecoming => {
            include_bytes!("../assets/contract/homecoming/bundle.json.gz").to_vec()
        }
        DatasetId::Rebirth => include_bytes!("../assets/contract/rebirth/bundle.json.gz").to_vec(),
        DatasetId::Thunderspy => {
            include_bytes!("../assets/contract/thunderspy/bundle.json.gz").to_vec()
        }
        DatasetId::Brainstorm => {
            include_bytes!("../assets/contract/brainstorm/bundle.json.gz").to_vec()
        }
    })
}

#[cfg(target_arch = "wasm32")]
async fn bundle_bytes(id: DatasetId) -> Result<Vec<u8>, String> {
    use dioxus::prelude::*;
    static HC: Asset = asset!("/assets/contract/homecoming/bundle.json.gz");
    static RB: Asset = asset!("/assets/contract/rebirth/bundle.json.gz");
    static TS: Asset = asset!("/assets/contract/thunderspy/bundle.json.gz");
    static BS: Asset = asset!("/assets/contract/brainstorm/bundle.json.gz");
    let url = match id {
        DatasetId::Homecoming => HC.to_string(),
        DatasetId::Rebirth => RB.to_string(),
        DatasetId::Thunderspy => TS.to_string(),
        DatasetId::Brainstorm => BS.to_string(),
    };
    fetch_asset(&url).await
}

/// One asset fetch, however many assets there are — the response handling spelled once.
#[cfg(target_arch = "wasm32")]
async fn fetch_asset(url: &str) -> Result<Vec<u8>, String> {
    let resp = gloo_net::http::Request::get(url)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(format!("fetch {url}: HTTP {}", resp.status()));
    }
    resp.binary().await.map_err(|e| e.to_string())
}
