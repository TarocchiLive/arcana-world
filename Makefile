.PHONY: build gui webui overlay overlay-qt tts desktop desktop-native run check check-rust clean

GOOS ?= $(shell go env GOOS)
GOARCH ?= $(shell go env GOARCH)
VERSION ?=
OUT_DIR ?= bin
BUILD = GOOS="$(GOOS)" GOARCH="$(GOARCH)" VERSION="$(VERSION)" OUT_DIR="$(OUT_DIR)" bash scripts/build.sh

# 默认构建保留独立且不依赖 CGO 的主程序；Windows 同时提供显式 WebUI 启动器。
build gui webui overlay overlay-qt tts desktop desktop-native:
	$(BUILD) $@

run:
	go run ./cmd/arcana-world

check:
	go test -race ./...
	go vet ./...
	go vet -tags ttssmoke ./internal/tts

check-rust:
	cargo fmt --all -- --check
	cargo clippy --locked --workspace --all-targets -- -D warnings

clean:
	rm -f "$(OUT_DIR)/arcana-world" "$(OUT_DIR)/arcana-world.exe" "$(OUT_DIR)/arcana-world-webui.exe"
	rm -rf "$(OUT_DIR)/libexec" "$(OUT_DIR)/.overlay-qt-build" "$(OUT_DIR)"/.tts-native-*
