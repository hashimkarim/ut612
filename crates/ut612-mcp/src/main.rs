//! MCP server for a UNI-T UT612 LCR meter, over stdio. Each call opens the
//! meter and closes it again, so the `ut612` CLI can be used at any time.

use std::time::Duration;

use clap::Parser;
use rmcp::{
    ServerHandler, ServiceExt,
    handler::server::wrapper::Parameters,
    model::{CallToolResult, ContentBlock},
    schemars::{self, JsonSchema},
    tool, tool_handler, tool_router,
    transport::stdio,
};
use serde::Deserialize;
use ut612::{Meter, Reading};

const MAX_COUNT: u32 = 50;

/// MCP server exposing a UNI-T UT612 LCR meter over USB.
#[derive(Parser, Clone)]
#[command(version)]
struct Server {
    /// Path of the meter, e.g. /dev/hidraw3. Only needed if several devices
    /// have its USB ID.
    #[arg(long, short, env = "UT612_DEVICE")]
    device: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct ReadArgs {
    /// How many readings to take in a row, 1 to 50 (default 1). The meter sends
    /// five a second and repeats a value until it has a new one, so 10 takes
    /// 2 seconds and shows whether the value has settled.
    count: Option<u32>,
}

impl Server {
    fn take(&self, count: u32) -> ut612::Result<Vec<Reading>> {
        let mut meter = match &self.device {
            Some(path) => Meter::open_path(path)?,
            None => Meter::open()?,
        };
        // Long enough to notice a silent meter, short enough for a caller.
        meter.set_timeout(Duration::from_secs(3));
        (0..count).map(|_| meter.next_reading()).collect()
    }
}

#[tool_router]
impl Server {
    /// Read the LCR meter's display now. Returns a list of readings, oldest
    /// first. In each, `primary` is the large value (L, C, R or DCR) and
    /// `secondary` the small one (D, Q, ESR, Rp or theta). `value` is in plain
    /// ohms, henries, farads or degrees and null when the display shows no
    /// number; `state` then says what it shows: `overload` is OL, as with
    /// nothing connected. `frequency` is the test frequency in Hz, null for DC
    /// resistance.
    #[tool(annotations(read_only_hint = true))]
    async fn read(
        &self,
        Parameters(args): Parameters<ReadArgs>,
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        let count = args.count.unwrap_or(1);
        if !(1..=MAX_COUNT).contains(&count) {
            return Ok(failure(format!("count must be 1 to {MAX_COUNT}")));
        }
        let server = self.clone();
        let readings = tokio::task::spawn_blocking(move || server.take(count)).await;
        Ok(match readings {
            Ok(Ok(readings)) => CallToolResult::success(vec![ContentBlock::text(
                serde_json::to_string_pretty(&readings).unwrap_or_default(),
            )]),
            Ok(Err(e)) => failure(e.to_string()),
            Err(e) => failure(format!("reading failed: {e}")),
        })
    }
}

fn failure(message: String) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(message)])
}

#[tool_handler(
    name = "ut612-mcp",
    instructions = "Reads a UNI-T UT612 handheld LCR meter over USB. The meter only sends: \
        ask the user to connect the part and to set the mode (FUNC, SER/PAL, D/Q/θ), the test \
        frequency (FREQ) and USB mode (USB, needed again after each power-on) on the meter, \
        then check `quantity` and `frequency` in the reading. Remind them to discharge \
        capacitors first and never to connect a powered circuit. Values jump while the probes \
        make contact: read several in a row and use one only once they agree. With `hold`, \
        `relative`, `calibrating` or `sorting` true, the reading can be something other than \
        the live value of the part."
)]
impl ServerHandler for Server {}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // stdout carries the protocol.
    let server = Server::parse();
    server.serve(stdio()).await?.waiting().await?;
    Ok(())
}
