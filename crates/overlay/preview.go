//go:build ignore

// 构建时只读取内置数据和模板，不访问用户配置或网络。
package main

import (
	"errors"
	"log"
	"os"
	"path/filepath"

	"arcana-world/internal/presentation"
)

func main() {
	for _, lang := range []string{"zh-CN", "en"} {
		file, err := os.Create(filepath.Join(os.Args[1], lang+".bin"))
		if err != nil {
			log.Fatal(err)
		}
		if err := errors.Join(presentation.WriteOverlayDemo(file, lang == "en"), file.Close()); err != nil {
			log.Fatal(err)
		}
	}
}
