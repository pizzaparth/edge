.PHONY: setup check rust web engine lab dev test-browser bench clean

WASM := target/wasm32-unknown-unknown/release/edge_web.wasm

setup:         ## install the packages for the website
	npm --prefix web ci

check: rust web    ## everything to run before a push

rust:          ## format, lint, and test the engine
	cargo fmt --check
	cargo clippy --all-targets -- -D warnings
	cargo test --quiet

web:           ## lint, type check, and build the website
	npm --prefix web run check
	npm --prefix web run build

engine:        ## rebuild the engine that the website uses
	RUSTFLAGS="-C target-feature=+simd128" cargo build -p edge-web --release --target wasm32-unknown-unknown
	cp $(WASM) web/src/engine/engine.wasm

lab: web/dist  ## run the lab on this computer, and keep experiments in ./runs
	cargo run --release --quiet -p edge-cli -- lab

web/dist: $(shell find web/src web/public web/*.html -type f 2>/dev/null)
	npm --prefix web run build
	@touch web/dist

dev:           ## work on the website with live reload
	npm --prefix web run dev

test-browser:  ## test the website in a real browser
	npm --prefix web run test

bench:         ## regenerate every published number
	cargo run --release --quiet -p edge-bench
	cd bench/results && cp calibration.json evidence.json showcase.json speed.json ../../web/src/results/

clean:
	rm -rf target web/dist
