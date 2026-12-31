package tts

import (
	"bytes"
	"context"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"

	"arcana-world/internal/i18n"
	"arcana-world/internal/tts/provider"
)

// 除 base64 音频外，预留协议元数据空间，同时限制异常流的总大小。
const doubaoMaxResponseBytes = 32 << 20

type doubaoSynthesizer struct {
	*cloudSession
	endpoint string
	apiKey   string
	resource string
	voice    string
}

func newDoubao(values map[string]string, proxy string) (cloudSynthesizer, error) {
	label := i18n.T(i18n.TTSDoubaoName)
	if values["api_key"] == "" {
		return nil, fmt.Errorf(i18n.T(i18n.TTSCredentialsRequired), label)
	}
	endpoint, err := provider.DoubaoEndpoint(values["base_url"])
	if err != nil {
		return nil, err
	}
	session, err := newCloudSession(label, proxy)
	if err != nil {
		return nil, err
	}
	return &doubaoSynthesizer{cloudSession: session, endpoint: endpoint, apiKey: values["api_key"], resource: values["resource_id"], voice: values["voice"]}, nil
}

func (s *doubaoSynthesizer) Synthesize(ctx context.Context, text string) ([]byte, error) {
	text, err := validateText(text)
	if err != nil {
		return nil, err
	}
	payload := struct {
		User struct {
			UID string `json:"uid"`
		} `json:"user"`
		Params struct {
			Text    string `json:"text"`
			Speaker string `json:"speaker"`
			Audio   struct {
				Format     string `json:"format"`
				SampleRate int    `json:"sample_rate"`
			} `json:"audio_params"`
		} `json:"req_params"`
	}{}
	payload.User.UID = "arcana"
	payload.Params.Text = text
	payload.Params.Speaker = s.voice
	// 流式 WAV 会重复携带文件头，因此固定请求可直接拼接的 MP3。
	payload.Params.Audio.Format = "mp3"
	payload.Params.Audio.SampleRate = 24000
	body, err := json.Marshal(payload)
	if err != nil {
		s.diagnostic(ctx, "encode_request", err)
		return nil, s.fail(i18n.TTSCloudBadResponse)
	}
	return s.synthesize(ctx, func(ctx context.Context) ([]byte, error) { return s.request(ctx, body) })
}

// request 完成一次流式合成并拼接全部音频块。
func (s *doubaoSynthesizer) request(ctx context.Context, body []byte) ([]byte, error) {
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, s.endpoint, bytes.NewReader(body))
	if err != nil {
		s.diagnostic(ctx, "create_request", err)
		return nil, s.fail(i18n.TTSCloudUnreachable)
	}
	// 重试由 synthesize 统一控制，传输层不自行重放请求。
	req.GetBody = nil
	req.Header.Set("Content-Type", "application/json")
	req.Header.Set("X-Api-Key", s.apiKey)
	req.Header.Set("X-Api-Resource-Id", s.resource)
	response, err := s.requestHTTP(req, "synthesis", provider.DoubaoPath)
	if err != nil {
		// 不透传 URL、服务端消息或底层网络错误，以免泄漏用户配置及凭据。
		return nil, s.failure(ctx, i18n.TTSCloudUnreachable)
	}
	defer response.Body.Close()
	if response.StatusCode != http.StatusOK {
		return nil, s.statusError(response.StatusCode)
	}
	audio, err := s.readAudio(ctx, response.Body)
	if ctx.Err() != nil || s.lifetime.Err() != nil {
		return nil, s.failure(ctx, i18n.TTSCloudInterrupted)
	}
	return audio, err
}

// readAudio 逐条解析流式 JSON 包并解码音频；连接中断与空音频可以重试，协议错误不能。
func (s *doubaoSynthesizer) readAudio(ctx context.Context, reader io.Reader) ([]byte, error) {
	limited := &io.LimitedReader{R: reader, N: doubaoMaxResponseBytes + 1}
	decoder := json.NewDecoder(limited)
	var audio []byte
	finished := false
	for {
		var packet struct {
			Code *int   `json:"code"`
			Data string `json:"data"`
		}
		err := decoder.Decode(&packet)
		if limited.N == 0 {
			s.diagnostic(ctx, "response_size_limit", nil)
			return nil, s.fail(i18n.TTSCloudBadResponse)
		}
		if err == io.EOF {
			if !finished {
				s.diagnostic(ctx, "stream_incomplete", io.EOF)
				return nil, retryableError{s.fail(i18n.TTSCloudInterrupted)}
			}
			if len(audio) == 0 {
				s.diagnostic(ctx, "empty_audio", nil)
				return nil, retryableError{s.fail(i18n.TTSCloudAudioInvalid)}
			}
			return audio, nil
		}
		var syntax *json.SyntaxError
		var mismatch *json.UnmarshalTypeError
		if errors.As(err, &syntax) || errors.As(err, &mismatch) {
			s.diagnostic(ctx, "decode_packet", err)
			return nil, s.fail(i18n.TTSCloudBadResponse)
		}
		if err != nil {
			s.diagnostic(ctx, "read_packet", err)
			return nil, retryableError{s.fail(i18n.TTSCloudInterrupted)}
		}
		if finished || packet.Code == nil {
			s.diagnostic(ctx, "invalid_packet_sequence", nil)
			return nil, s.fail(i18n.TTSCloudBadResponse)
		}
		switch *packet.Code {
		case 0:
		case 20000000:
			finished = true
		default:
			s.diagnostic(ctx, "packet_status", nil, "status", *packet.Code)
			return nil, s.fail(i18n.TTSCloudRejected)
		}
		if packet.Data == "" {
			continue
		}
		// 先检查上限，再为本块扩容；解码直接追加到最终音频，避免额外音频副本。
		remaining := MaxAudioBytes - len(audio)
		if len(packet.Data) > base64.StdEncoding.EncodedLen(remaining) {
			s.diagnostic(ctx, "audio_size_limit", nil)
			return nil, s.fail(i18n.TTSCloudAudioInvalid)
		}
		previous := len(audio)
		audio, err = base64.StdEncoding.Strict().AppendDecode(audio, []byte(packet.Data))
		if err != nil || len(audio) == previous {
			s.diagnostic(ctx, "decode_audio", err, "empty", len(audio) == previous)
			return nil, s.fail(i18n.TTSCloudAudioInvalid)
		}
		if len(audio) > MaxAudioBytes {
			s.diagnostic(ctx, "audio_size_limit", nil)
			return nil, s.fail(i18n.TTSCloudAudioInvalid)
		}
	}
}
