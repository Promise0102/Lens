package main

import (
	"bytes"
	"crypto/tls"
	"encoding/hex"
	"io"
	"os"
	"path/filepath"
	"strings"
)

func limited(path string, max int64) ([]byte, error) {
	f, size, e := openLocal(path, max)
	if e != nil {
		return nil, e
	}
	defer f.Close()
	p := make([]byte, size)
	_, e = io.ReadFull(f, p)
	return p, e
}

// WindSend emits a scalar top-level hex field. Reject duplicate or nested
// fields, multiline forms, aliases and malformed quoting rather than guessing.
func keyFrom(b []byte) (out [32]byte, ok bool) {
	b = bytes.TrimPrefix(b, []byte{0xef, 0xbb, 0xbf})
	for _, line := range bytes.Split(b, []byte{'\n'}) {
		raw := strings.TrimSuffix(string(line), "\r")
		if raw == "" || raw[0] == ' ' || raw[0] == '\t' {
			continue
		}
		k, v, found := strings.Cut(raw, ":")
		if !found || strings.TrimSpace(k) != "secretKeyHex" {
			continue
		}
		if ok {
			return [32]byte{}, false
		}
		v, _, _ = strings.Cut(v, "#")
		v = strings.TrimSpace(v)
		if len(v) == 66 && (v[0] == '\'' || v[0] == '"') && v[0] == v[65] {
			v = v[1:65]
		}
		if len(v) != 64 {
			return [32]byte{}, false
		}
		if _, e := hex.Decode(out[:], []byte(v)); e != nil {
			return [32]byte{}, false
		}
		ok = true
	}
	return
}
func readCredentials(home string) (*tls.Config, [32]byte, bool) {
	var empty [32]byte
	y, e := limited(filepath.Join(home, "config.yaml"), 512<<10)
	if e != nil {
		return nil, empty, false
	}
	key, ok := keyFrom(y)
	clear(y)
	if !ok {
		return nil, empty, false
	}
	certPath, keyPath := filepath.Join(home, "tls", "cert.pem"), filepath.Join(home, "tls", "key.pem")
	for _, path := range []string{certPath, keyPath} {
		f, _, e := openLocal(path, 256<<10)
		if e != nil {
			return nil, empty, false
		}
		f.Close()
	}
	pair, e := tls.LoadX509KeyPair(certPath, keyPath)
	if e != nil {
		return nil, empty, false
	}
	return &tls.Config{Certificates: []tls.Certificate{pair}, MinVersion: tls.VersionTLS12, SessionTicketsDisabled: true}, key, true
}

// Most polls only inspect file metadata. Ignore changes to other settings
// (e.g. receive folder) when the actual pairing and certificate are unchanged.
type fileStamp struct{ size, modified int64 }
type credentialStamp [3]fileStamp

func stampCredentials(dir string) (s credentialStamp, ok bool) {
	for i, name := range []string{"config.yaml", filepath.Join("tls", "cert.pem"), filepath.Join("tls", "key.pem")} {
		info, err := os.Lstat(filepath.Join(dir, name))
		if err != nil || !info.Mode().IsRegular() || info.Size() <= 0 {
			return s, false
		}
		s[i] = fileStamp{info.Size(), info.ModTime().UnixNano()}
	}
	return s, true
}
