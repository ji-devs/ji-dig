//! JI Dig. The page (`page`) owns the DOM, input and settings; a worker
//! (`game`) owns the renderer and the whole game. They only exchange messages
//! (`protocol`) and share no memory, so any static host can serve this.

mod artifacts;
mod audio;
mod birds;
mod bootstrap;
mod dunes;
mod dust;
mod finds;
mod game;
mod gpu;
mod grains;
mod hud;
mod input;
mod materials;
mod page;
mod player;
mod props;
mod protocol;
mod rng;
mod sand;
mod terrain;
mod tools;

use wasm_bindgen::prelude::*;

/// Runs on the page and again in the worker, which waits for its own start call.
#[wasm_bindgen(start)]
pub fn boot() -> Result<(), JsValue> {
    install_logging();
    let in_worker = js_sys::global()
        .dyn_into::<web_sys::DedicatedWorkerGlobalScope>()
        .is_ok();
    if in_worker {
        Ok(())
    } else {
        page::start()
    }
}

/// Called by the worker's bootstrap script (see `bootstrap`).
#[wasm_bindgen]
pub fn game_worker_start(payload: JsValue) -> Result<(), JsValue> {
    game::start(payload)
}

fn install_logging() {
    use tracing_subscriber::prelude::*;
    std::panic::set_hook(Box::new(|info| {
        web_sys::console::error_1(&JsValue::from_str(&format!("PANIC: {info}")));
    }));
    let lines = tracing_subscriber::fmt::layer()
        .with_ansi(false)
        .without_time()
        .with_writer(tracing_web::MakeWebConsoleWriter::new());
    let _ = tracing_subscriber::registry()
        .with(tracing_subscriber::EnvFilter::new("info"))
        .with(lines)
        .try_init();
}

#[cfg(test)]
mod tests {
    pub fn validate(source: &str) {
        let module = naga::front::wgsl::parse_str(source)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
    }
}
