package provider

import (
	"errors"
	"fmt"
	"net/url"
	"strings"
	"unicode/utf8"

	"arcana-world/internal/i18n"
)

// 固定的接口路径，也用于日志，避免记录用户填写的地址。
const (
	QwenPath   = "/services/aigc/multimodal-generation/generation"
	DoubaoPath = "/api/v3/tts/unidirectional"
)

// QwenEndpoint 支持站点根、/api/v1 前缀、自定义 API 前缀及完整接口地址。
func QwenEndpoint(value string) (string, error) {
	u, err := url.Parse(value)
	if err != nil || len(value) > 4096 || u == nil || u.Hostname() == "" ||
		(u.Scheme != "https" && u.Scheme != "http") || u.User != nil ||
		u.Opaque != "" || u.RawQuery != "" || u.ForceQuery || u.Fragment != "" {
		return "", fmt.Errorf(i18n.T(i18n.TTSBaseURLInvalid), i18n.T(i18n.TTSQwenName))
	}
	path := strings.TrimRight(u.Path, "/")
	if path == "" {
		path = "/api/v1"
	}
	if !strings.HasSuffix(path, QwenPath) {
		path += QwenPath
	}
	u.Path, u.RawPath = path, ""
	return u.String(), nil
}

func validateQwen(values map[string]string) error {
	if value := values["base_url"]; value != "" {
		if _, err := QwenEndpoint(value); err != nil {
			return err
		}
	}
	if key := values["api_key"]; len(key) > 4096 || strings.IndexFunc(key, func(r rune) bool { return r <= 0x20 || r >= 0x7f }) >= 0 {
		return fmt.Errorf(i18n.T(i18n.TTSAPIKeyInvalid), i18n.T(i18n.TTSQwenName))
	}
	for _, field := range []struct {
		id    string
		label i18n.Key
	}{{"model", i18n.TTSCloudModel}, {"voice", i18n.OutputVoice}, {"language", i18n.TTSLanguage}} {
		value := values[field.id]
		if len(value) > 256 || !utf8.ValidString(value) || strings.TrimSpace(value) != value || strings.IndexFunc(value, func(r rune) bool { return r < 0x20 || r == 0x7f }) >= 0 {
			return fmt.Errorf(i18n.T(i18n.TTSFieldInvalid), i18n.T(i18n.TTSQwenName), i18n.T(field.label))
		}
	}
	return nil
}

func DoubaoEndpoint(value string) (string, error) {
	u, err := url.Parse(value)
	if err != nil || len(value) > 4096 || u == nil || (u.Scheme != "http" && u.Scheme != "https") || u.Hostname() == "" || u.User != nil || u.RawQuery != "" || u.ForceQuery || u.Fragment != "" || u.Opaque != "" {
		return "", fmt.Errorf(i18n.T(i18n.TTSBaseURLInvalid), i18n.T(i18n.TTSDoubaoName))
	}
	path := strings.TrimRight(u.Path, "/")
	switch path {
	case "", "/api/v3", "/api/v3/tts":
		u.Path = DoubaoPath
		u.RawPath = ""
	default:
		if strings.HasSuffix(path, "/sse") {
			return "", errors.New(i18n.T(i18n.TTSDoubaoSSE))
		}
		// 自定义网关路径按完整接口地址使用，不猜测或重写其前缀。
		u.Path = path
		u.RawPath = ""
	}
	return u.String(), nil
}

func validateDoubao(values map[string]string) error {
	if value := values["base_url"]; value != "" {
		if _, err := DoubaoEndpoint(value); err != nil {
			return err
		}
	}
	for _, name := range []struct {
		id    string
		label i18n.Key
	}{{"api_key", i18n.TTSAPIKey}, {"resource_id", i18n.TTSResourceID}, {"voice", i18n.OutputVoice}} {
		value := values[name.id]
		if len(value) > 4096 || strings.IndexFunc(value, func(r rune) bool { return r <= 0x20 || r >= 0x7f }) >= 0 {
			return fmt.Errorf(i18n.T(i18n.TTSFieldInvalid), i18n.T(i18n.TTSDoubaoName), i18n.T(name.label))
		}
	}
	return nil
}
