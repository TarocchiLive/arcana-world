.DEFAULT_GOAL := all
.PHONY: all gui overlay tts tts-graphs check check-rust proto overlay-demo clean

OUT_DIR ?= bin

all gui overlay tts:
	bash scripts/build.sh $@

check:
	go test -race ./...
	go vet ./...
	go vet -tags ttssmoke ./internal/tts
	CGO_ENABLED=1 go vet -tags nativegui ./cmd/arcana-world ./internal/desktop ./internal/tray
	@demo=$$(mktemp -d) && trap 'rm -rf "$$demo"' EXIT && \
		CGO_ENABLED=0 go run crates/overlay/preview.go "$$demo" && \
		{ diff -r "$$demo" crates/overlay/demo || \
		{ echo 'crates/overlay/demo is stale; run make overlay-demo' >&2; exit 1; }; }

proto:
	protoc -I protocol --go_out=paths=source_relative:internal/ipc/wire \
		--prost_opt=boxed=.native.OverlayFrame.body.config \
		--prost_opt=boxed=.native.HostFrame.body.launch \
		--prost_opt=boxed=.native.HostFrame.body.reply \
		--prost_opt=boxed=.native.Push.body.job \
		--prost_opt=boxed=.native.Push.body.outputs \
		--prost_out=crates/bridge/src protocol/*.proto

overlay-demo:
	CGO_ENABLED=0 go run crates/overlay/preview.go crates/overlay/demo

tts-graphs:
	python3 scripts/fetch-tts-graphs.py

check-rust: tts-graphs
	cargo fmt --all -- --check
	cargo clippy --locked --workspace --all-targets -- -D warnings

clean:
	rm -f "$(OUT_DIR)/arcana-world" "$(OUT_DIR)/arcana-world.exe" "$(OUT_DIR)/arcana-world-gui.exe"
	rm -f "$(OUT_DIR)/share/applications/org.tarocchilive.arcana-world.desktop" \
		"$(OUT_DIR)/share/icons/hicolor/256x256/apps/org.tarocchilive.arcana-world.png"
	rm -rf "$(OUT_DIR)/libexec"
