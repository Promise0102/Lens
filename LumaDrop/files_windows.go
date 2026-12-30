package main

import (
	"errors"
	"os"
	"path/filepath"
	"strings"
	"syscall"
	"unicode"
	"unicode/utf8"
	"unsafe"
)

var invalid = errors.New("not a plain local file")
var kernel = syscall.NewLazyDLL("kernel32.dll")
var getDriveType = kernel.NewProc("GetDriveTypeW")
var finalPath = kernel.NewProc("GetFinalPathNameByHandleW")

func normalName(name string) bool {
	if name == "" || !utf8.ValidString(name) || strings.TrimSpace(name) == "" ||
		strings.TrimRight(name, " .") != name || strings.ContainsAny(name, `<>:"/\|?*`) || !filepath.IsLocal(name) {
		return false
	}
	for _, r := range name {
		if unicode.IsControl(r) || (r >= 0x202a && r <= 0x202e) || (r >= 0x2066 && r <= 0x2069) {
			return false
		}
	}
	return true
}
func localPath(path string) bool {
	if len(path) < 4 || len(path) > 32767*4 || path[1] != ':' || path[2] != '\\' ||
		!(path[0] >= 'a' && path[0] <= 'z' || path[0] >= 'A' && path[0] <= 'Z') ||
		strings.ContainsAny(path[3:], ":/") || filepath.Clean(path) != path {
		return false
	}
	for _, part := range strings.Split(path[3:], "\\") {
		if !normalName(part) {
			return false
		}
	}
	drive, err := syscall.UTF16PtrFromString(path[:3])
	if err != nil {
		return false
	}
	// Reject UNC, device aliases, mapped network drives and unknown volumes.
	kind, _, _ := getDriveType.Call(uintptr(unsafe.Pointer(drive)))
	return kind == 2 || kind == 3 || kind == 5 || kind == 6
}
func fileAttrs(path string) (uint32, error) {
	p, e := syscall.UTF16PtrFromString(`\\?\` + path)
	if e != nil {
		return 0, e
	}
	return syscall.GetFileAttributes(p)
}

// No data is read until the final opened handle has passed every check.
// Reject any directory junction/symlink and validate again by kernel path to
// avoid following a substituted parent directory between check and open.
func openLocal(path string, limit int64) (*os.File, int64, error) {
	if !localPath(path) || len(filepath.Base(path)) > 1024 || strings.TrimSpace(filepath.Base(path)) != filepath.Base(path) {
		return nil, 0, invalid
	}
	for i := 3; i <= len(path); i++ {
		if i != len(path) && path[i] != '\\' {
			continue
		}
		attrs, e := fileAttrs(path[:i])
		if e != nil || attrs&syscall.FILE_ATTRIBUTE_REPARSE_POINT != 0 ||
			(attrs&syscall.FILE_ATTRIBUTE_DIRECTORY != 0) != (i != len(path)) {
			return nil, 0, invalid
		}
	}
	full := `\\?\` + path
	wide, e := syscall.UTF16PtrFromString(full)
	if e != nil {
		return nil, 0, invalid
	}
	h, e := syscall.CreateFile(wide, syscall.GENERIC_READ, syscall.FILE_SHARE_READ, nil,
		syscall.OPEN_EXISTING, syscall.FILE_FLAG_OPEN_REPARSE_POINT|0x08000000, 0)
	if e != nil {
		return nil, 0, invalid
	}
	f := os.NewFile(uintptr(h), path)
	if f == nil {
		syscall.CloseHandle(h)
		return nil, 0, invalid
	}
	valid := false
	defer func() {
		if !valid {
			f.Close()
		}
	}()
	kind, e := syscall.GetFileType(h)
	if e != nil || kind != syscall.FILE_TYPE_DISK {
		return nil, 0, invalid
	}
	var info syscall.ByHandleFileInformation
	if syscall.GetFileInformationByHandle(h, &info) != nil ||
		info.FileAttributes&(syscall.FILE_ATTRIBUTE_REPARSE_POINT|syscall.FILE_ATTRIBUTE_DIRECTORY) != 0 {
		return nil, 0, invalid
	}
	buffer := make([]uint16, len(full)+2)
	n, _, _ := finalPath.Call(uintptr(h), uintptr(unsafe.Pointer(&buffer[0])), uintptr(len(buffer)), 0)
	if n == 0 || int(n) >= len(buffer) || !strings.EqualFold(syscall.UTF16ToString(buffer[:n]), full) {
		return nil, 0, invalid
	}
	stat, e := f.Stat()
	if e != nil || !stat.Mode().IsRegular() || stat.Size() < 0 || stat.Size() > limit {
		return nil, 0, invalid
	}
	valid = true
	return f, stat.Size(), nil
}
