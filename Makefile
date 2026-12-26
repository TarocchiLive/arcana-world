.DEFAULT_GOAL := build
.PHONY: build gui overlay overlay-qt tts desktop desktop-native run check check-gui check-rust clean

GOOS ?= $(shell go env GOOS)
GOARCH ?= $(shell go env GOARCH)
VERSION ?=
OUT_DIR ?= bin
BUILD = GOOS="$(GOOS)" GOARCH="$(GOARCH)" VERSION="$(VERSION)" OUT_DIR="$(OUT_DIR)" bash scripts/build.sh

# 默认仅构建纯 Go 最小版本；make desktop 构建完整版本。
build gui overlay overlay-qt tts desktop desktop-native check-gui:
	$(BUILD) $@

run:
	go run ./cmd/arcana-world

check:
	go test -race ./...
	go vet ./...
	go vet -tags ttssmoke ./internal/tts

.PHONY: proto
proto:
	protoc -I internal/native/wire --go_out=paths=source_relative:internal/native/wire --prost_out=crates/engine/src native.proto

check-rust:
	cargo fmt --all -- --check
	cargo clippy --locked --workspace --all-targets -- -D warnings

clean:
	rm -f "$(OUT_DIR)/arcana-world" "$(OUT_DIR)/arcana-world.exe"
	rm -rf "$(OUT_DIR)/libexec" "$(OUT_DIR)/.overlay-qt-build" "$(OUT_DIR)"/.tts-native-*
