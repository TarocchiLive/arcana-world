package overlay

import "path/filepath"

func bundledHelperName(name string, backend Backend) string {
	if backend == BackendGPUI {
		return filepath.Join("Arcana World Elegant Overlay.app", "Contents", "MacOS", name)
	}
	return name
}
