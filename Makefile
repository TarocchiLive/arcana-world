.DEFAULT_GOAL := build
.PHONY: build gui gui-window tray overlay overlay-gpui tts desktop desktop-native run check check-gui check-rust clean

GOOS ?= $(shell go env GOOS)
GOARCH ?= $(shell go env GOARCH)
VERSION ?=
OUT_DIR ?= bin
BUILD = GOOS="$(GOOS)" GOARCH="$(GOARCH)" VERSION="$(VERSION)" OUT_DIR="$(OUT_DIR)" bash scripts/build.sh

# 默认仅构建纯 Go 最小版本；make desktop 构建完整版本。
build gui gui-window tray overlay overlay-gpui tts desktop desktop-native check-gui:
	$(BUILD) $@

run:
	go run ./cmd/arcana-world

check:
	go test -race ./...
	go vet ./...
	go vet -tags ttssmoke ./internal/tts

.PHONY: proto
proto:
	protoc -I protocol --go_out=paths=source_relative:internal/ipc/wire \
		--prost_opt=boxed=.native.OverlayFrame.body.config --prost_out=crates/bridge/src protocol/*.proto

check-rust:
	cargo fmt --all -- --check
	cargo clippy --locked --workspace --all-targets -- -D warnings

clean:
	rm -f "$(OUT_DIR)/arcana-world" "$(OUT_DIR)/arcana-world.exe"
	rm -f "$(OUT_DIR)/share/applications/org.tarocchilive.arcana-world.desktop" \
		"$(OUT_DIR)/share/icons/hicolor/256x256/apps/org.tarocchilive.arcana-world.png"
	rm -rf "$(OUT_DIR)/libexec" "$(OUT_DIR)"/.tts-native-*
