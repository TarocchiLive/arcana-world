package main

import (
	"context"
	"time"

	"arcana-world/internal/overlay"
	"arcana-world/internal/presentation"
)

func setDemoChat(cfg *overlay.Config, preview *presentation.ChatPreview) error {
	if err := preview.Apply(cfg, time.Now(), nil); err != nil {
		return err
	}
	text, err := cfg.NativeText()
	if err != nil {
		return err
	}
	cfg.Text, cfg.ChatMessages = text, nil
	return nil
}

func streamDemo(ctx context.Context, cfg overlay.Config, preview *presentation.ChatPreview, updates chan<- overlay.Config) error {
	defer close(updates)
	timer := time.NewTimer(time.Until(preview.Next()))
	defer timer.Stop()
	for {
		select {
		case <-ctx.Done():
			return nil
		case <-timer.C:
			if err := setDemoChat(&cfg, preview); err != nil {
				return err
			}
			select {
			case updates <- cfg:
				timer.Reset(time.Until(preview.Next()))
			case <-ctx.Done():
				return nil
			}
		}
	}
}
