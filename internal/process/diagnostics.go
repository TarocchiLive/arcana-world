package process

import "strings"

// Diagnostics 由 os/exec 单独写入；Wait 后才读取或重置，只保留最后的诊断。
type Diagnostics struct {
	data  []byte
	Limit int
}

func (b *Diagnostics) Write(p []byte) (int, error) {
	n := len(p)
	limit := b.Limit
	if limit <= 0 {
		limit = 16 << 10
	}
	if n >= limit {
		b.data = append(b.data[:0], p[n-limit:]...)
	} else {
		if extra := len(b.data) + n - limit; extra > 0 {
			b.data = b.data[:copy(b.data, b.data[extra:])]
		}
		b.data = append(b.data, p...)
	}
	return n, nil
}
func (b *Diagnostics) String() string { return strings.TrimSpace(string(b.data)) }
func (b *Diagnostics) Reset()         { b.data = b.data[:0] }
