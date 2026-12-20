# PolyScope

Static Polymarket dashboard. Serve this directory over HTTP or publish the root on GitHub Pages. Keep index.html and polyscope.wasm together.

Rust owns the grid data, cursor pagination, profile matching, chart ranges and account scans. JavaScript handles browser networking, rendering and input. Data comes from Polymarket Gamma and Data API v2. The dashboard needs no credentials.

## Rebuild after Rust changes

With stable Rust installed, run from the project root:

    rustup target add wasm32-unknown-unknown
    cargo test --locked
    cargo build --locked --release --target wasm32-unknown-unknown
    cp target/wasm32-unknown-unknown/release/polyscope.wasm .
    python3 -m http.server 3000

Open http://localhost:3000 and commit the rebuilt module with the source. GitHub Pages serves the committed binary directly.

Win rate counts positive closed positions over positive plus negative closed positions. Break-even records are excluded. A scan pauses after ten API pages. Select Continue to resume. Funding totals marked with an asterisk are partial. First deposit means the earliest recorded deposit in the returned history.
