package main

import (
	"context"
	"crypto/hmac"
	"crypto/rand"
	"crypto/sha256"
	"crypto/tls"
	"encoding/binary"
	"encoding/hex"
	"io"
	"net"
	"path/filepath"
	"strings"
	"time"
	"unicode"
	"unicode/utf8"
)

const fileLimit int64 = 4 << 30
const deadline = 30 * time.Second

func nameValid(name string) bool {
	if !utf8.ValidString(name) || len(name) > 120 || strings.TrimSpace(name) == "" {
		return false
	}
	for _, r := range name {
		if unicode.IsControl(r) || (r >= 0x202a && r <= 0x202e) || (r >= 0x2066 && r <= 0x2069) {
			return false
		}
	}
	return true
}
func auth(ctx context.Context, c *tls.Conn, key [32]byte) (Identity, bool, bool) {
	var id Identity
	if c.SetDeadline(time.Now().Add(10*time.Second)) != nil || c.HandshakeContext(ctx) != nil {
		return id, false, false
	}
	nonce := make([]byte, 32)
	if _, e := rand.Read(nonce); e != nil {
		return id, false, false
	}
	if _, e := c.Write(nonce); e != nil {
		return id, false, false
	}
	var header [34]byte
	if _, e := io.ReadFull(c, header[:]); e != nil {
		return id, false, false
	}
	length := binary.BigEndian.Uint16(header[32:])
	if length == 0 || length > 120 {
		return id, false, false
	}
	payload := make([]byte, int(length)+sha256.Size)
	if _, e := io.ReadFull(c, payload); e != nil {
		return id, false, false
	}
	// Both modes require the original WindSend key and TLS. The MAC binds
	// the session scope, so an untrusted name can never grant notice access.
	matches := func(domain string) bool {
		mac := hmac.New(sha256.New, key[:])
		mac.Write([]byte(domain))
		mac.Write(nonce)
		mac.Write(header[:])
		mac.Write(payload[:length])
		return hmac.Equal(payload[length:], mac.Sum(nil))
	}
	filesOnly := !matches("LumaDrop/1")
	if (filesOnly && !matches("LumaDrop/1-files")) || !nameValid(string(payload[:length])) {
		return id, false, false
	}
	hash := sha256.Sum256(header[:32])
	return Identity{hex.EncodeToString(hash[:16]), string(payload[:length])}, filesOnly, true
}
func ack(c net.Conn, want byte, limit time.Duration) bool {
	var b [1]byte
	if c.SetReadDeadline(time.Now().Add(limit)) != nil {
		return false
	}
	_, e := io.ReadFull(c, b[:])
	return e == nil && b[0] == want
}
func write(c net.Conn, b []byte) bool {
	if c.SetWriteDeadline(time.Now().Add(deadline)) != nil {
		return false
	}
	n, e := c.Write(b)
	return n == len(b) && e == nil
}
func sendFile(c net.Conn, path string, buf []byte) bool {
	// Only a local user command supplies path. A phone can only acknowledge.
	f, size, e := openLocal(path, fileLimit)
	if e != nil {
		return true
	} // invalid or vanished items never enter the wire
	defer f.Close()
	name := filepath.Base(path)
	header := make([]byte, 3+len(name)+8)
	header[0] = 1
	binary.BigEndian.PutUint16(header[1:], uint16(len(name)))
	copy(header[3:], name)
	binary.BigEndian.PutUint64(header[3+len(name):], uint64(size))
	if !write(c, header) {
		return false
	}
	for size > 0 {
		count := min(size, int64(len(buf)))
		data := buf[:count]
		if _, e := io.ReadFull(f, data); e != nil || !write(c, data) {
			return false
		}
		size -= count
	}
	return ack(c, 1, 90*time.Second)
}
func (p *phone) serve(ctx context.Context, heartbeat time.Duration) {
	ticker := time.NewTicker(heartbeat)
	defer ticker.Stop()
	for {
		select {
		case <-ctx.Done():
			return
		case <-p.closed:
			return
		case <-ticker.C:
			if !write(p.conn, []byte{0}) || !ack(p.conn, 0, 8*time.Second) {
				return
			}
		case note := <-p.notes:
			if note.epoch != nil && note.epoch.Load() != note.generation {
				continue
			}
			if !write(p.conn, note.data) || !ack(p.conn, 2, 10*time.Second) {
				return
			}
			ticker.Reset(heartbeat)
		case batch := <-p.files:
			buf := make([]byte, 64<<10)
			for _, path := range batch {
				select {
				case <-ctx.Done():
					return
				case <-p.closed:
					return
				default:
				}
				if !sendFile(p.conn, path, buf) {
					return
				}
			}
			ticker.Reset(heartbeat)
		}
	}
}
