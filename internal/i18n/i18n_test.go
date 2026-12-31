package i18n

import (
	"reflect"
	"regexp"
	"testing"
)

func TestCatalogTranslationsAndFormats(t *testing.T) {
	// 同一个格式串的参数类型、顺序和精度必须兼容；%% 不消耗参数。
	directive := regexp.MustCompile(`%(\[[1-9][0-9]*\])?[-+# 0]*([0-9]+|\*)?(\.([0-9]+|\*))?([a-zA-Z%])`)
	chinese, english := chineseCatalog(), englishCatalog()
	for key, zh := range chinese {
		en, ok := english[key]
		if !ok {
			t.Errorf("English translation missing: %s", key)
			continue
		}
		if !reflect.DeepEqual(directive.FindAllString(zh, -1), directive.FindAllString(en, -1)) {
			t.Errorf("incompatible format arguments: %s", key)
		}
	}
	for key := range english {
		if _, ok := chinese[key]; !ok {
			t.Errorf("Chinese translation missing: %s", key)
		}
	}
}
