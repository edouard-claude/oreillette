APP := target/Oreillette.app
SIGN_ID ?= $(shell security find-identity -v -p codesigning | awk '/Apple Development:/ {print $$2; exit}')
.PHONY: bundle probe check
bundle:
	cargo build --release
	mkdir -p "$(APP)/Contents/MacOS"
	cp native/Info.plist "$(APP)/Contents/"
	cp target/release/oreillette "$(APP)/Contents/MacOS/"
	test -n "$(SIGN_ID)"
	codesign --force --sign "$(SIGN_ID)" "$(APP)"
	codesign --verify --strict "$(APP)"
probe: bundle
	open -W "$(APP)" --stderr "$(CURDIR)/target/probe.log" --args probe
	cat target/probe.log
check:
	cargo fmt --check
	cargo clippy -- -D warnings
	cargo test

DEST := $(HOME)/Applications/Oreillette.app
BIN := $(DEST)/Contents/MacOS/oreillette
.PHONY: install demo
install: bundle
	mkdir -p "$(HOME)/Applications"
	ditto "$(APP)" "$(DEST)"
	codesign --verify --strict "$(DEST)"
	@echo 'claude mcp add oreillette -- "$(BIN)" mcp'
	@echo '{"mcpServers":{"oreillette":{"command":"$(BIN)","args":["mcp"]}}}'
	@echo 'Allow microphone and system audio access for Oreillette under System Settings > Privacy & Security.'
demo: bundle
	node tests/demo.mjs
