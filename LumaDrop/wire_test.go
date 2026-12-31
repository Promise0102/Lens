package main

import (
	"bufio"
	"bytes"
	"context"
	"crypto/ecdsa"
	"crypto/elliptic"
	"crypto/hmac"
	"crypto/rand"
	"crypto/sha256"
	"crypto/tls"
	"crypto/x509"
	"crypto/x509/pkix"
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"encoding/pem"
	"io"
	"math/big"
	"net"
	"net/netip"
	"os"
	"path/filepath"
	"strings"
	"sync/atomic"
	"testing"
	"time"
)

func check(t *testing.T, e error) {
	t.Helper()
	if e != nil {
		t.Fatal(e)
	}
}
func localTLS(t *testing.T, dir string) (*tls.Config, *tls.Config, [32]byte) {
	t.Helper()
	caKey, e := ecdsa.GenerateKey(elliptic.P256(), rand.Reader)
	check(t, e)
	ca := &x509.Certificate{SerialNumber: big.NewInt(1), Subject: pkix.Name{CommonName: "Test-only local CA"}, IsCA: true, BasicConstraintsValid: true, NotBefore: time.Now().Add(-time.Hour), NotAfter: time.Now().Add(time.Hour), KeyUsage: x509.KeyUsageCertSign}
	caDER, e := x509.CreateCertificate(rand.Reader, ca, ca, caKey.Public(), caKey)
	check(t, e)
	root, e := x509.ParseCertificate(caDER)
	check(t, e)
	client := &tls.Config{RootCAs: x509.NewCertPool(), ServerName: "localhost", MinVersion: tls.VersionTLS12}
	client.RootCAs.AddCert(root)
	leafKey, e := ecdsa.GenerateKey(elliptic.P256(), rand.Reader)
	check(t, e)
	leaf := &x509.Certificate{SerialNumber: big.NewInt(2), Subject: pkix.Name{CommonName: "localhost"}, DNSNames: []string{"localhost"}, NotBefore: ca.NotBefore, NotAfter: ca.NotAfter, ExtKeyUsage: []x509.ExtKeyUsage{x509.ExtKeyUsageServerAuth}, KeyUsage: x509.KeyUsageDigitalSignature}
	cert, e := x509.CreateCertificate(rand.Reader, leaf, root, leafKey.Public(), caKey)
	check(t, e)
	keyDER, e := x509.MarshalPKCS8PrivateKey(leafKey)
	check(t, e)
	check(t, os.Mkdir(filepath.Join(dir, "tls"), 0700))
	check(t, os.WriteFile(filepath.Join(dir, "tls", "cert.pem"), pem.EncodeToMemory(&pem.Block{Type: "CERTIFICATE", Bytes: cert}), 0600))
	check(t, os.WriteFile(filepath.Join(dir, "tls", "key.pem"), pem.EncodeToMemory(&pem.Block{Type: "PRIVATE KEY", Bytes: keyDER}), 0600))
	var key [32]byte
	_, e = rand.Read(key[:])
	check(t, e)
	check(t, os.WriteFile(filepath.Join(dir, "config.yaml"), []byte("port: 6779\r\nsecretKeyHex: '"+hex.EncodeToString(key[:])+"' # fixture\n"), 0600))
	server, got, ok := readCredentials(dir)
	if !ok || got != key || server.MinVersion != tls.VersionTLS12 {
		t.Fatal("read credentials")
	}
	return server, client, key
}
func read(t *testing.T, c net.Conn, n int) []byte {
	t.Helper()
	c.SetReadDeadline(time.Now().Add(4 * time.Second))
	b := make([]byte, n)
	_, e := io.ReadFull(c, b)
	check(t, e)
	return b
}
func clientConn(t *testing.T, addr string, client *tls.Config, key [32]byte, marker byte, valid bool) (*tls.Conn, string) {
	t.Helper()
	return clientWithMode(t, addr, client, key, marker, valid, "LumaDrop/1")
}
func clientWithMode(t *testing.T, addr string, client *tls.Config, key [32]byte, marker byte, valid bool, mode string) (*tls.Conn, string) {
	t.Helper()
	name := []byte("模拟手机")
	c, e := tls.Dial("tcp4", addr, client)
	check(t, e)
	t.Cleanup(func() { c.Close() })
	nonce := read(t, c, 32)
	id := bytes.Repeat([]byte{marker}, 32)
	header := append(id, 0, byte(len(name)))
	header = append(header, name...)
	mac := hmac.New(sha256.New, key[:])
	mac.Write([]byte(mode))
	mac.Write(nonce)
	mac.Write(header)
	_, e = c.Write(append(header, mac.Sum(nil)...))
	check(t, e)
	c.SetReadDeadline(time.Now().Add(2 * time.Second))
	var b [1]byte
	_, e = io.ReadFull(c, b[:])
	if valid {
		check(t, e)
		if b[0] != 1 {
			t.Fatal("bad auth reply")
		}
	} else if e == nil {
		t.Fatal("unexpected accepted peer")
	}
	hash := sha256.Sum256(id)
	return c, hex.EncodeToString(hash[:16])
}
func fileFrame(t *testing.T, c net.Conn, name string, expected []byte) {
	t.Helper()
	head := read(t, c, 3)
	if head[0] != 1 {
		t.Fatal("bad file frame")
	}
	if got := string(read(t, c, int(binary.BigEndian.Uint16(head[1:])))); got != name {
		t.Fatalf("file routed to wrong peer: %s", got)
	}
	if int64(binary.BigEndian.Uint64(read(t, c, 8))) != int64(len(expected)) {
		t.Fatal("size")
	}
	if !bytes.Equal(read(t, c, len(expected)), expected) {
		t.Fatal("content")
	}
	_, e := c.Write([]byte{1})
	check(t, e)
}
func getNote(t *testing.T, c net.Conn) notice {
	head := read(t, c, 3)
	if head[0] != 2 {
		t.Fatal("expected notification")
	}
	var msg notice
	check(t, json.Unmarshal(read(t, c, int(binary.BigEndian.Uint16(head[1:]))), &msg))
	_, e := c.Write([]byte{2})
	check(t, e)
	return msg
}
func until(t *testing.T, f func() bool) {
	t.Helper()
	end := time.Now().Add(4 * time.Second)
	for !f() {
		if time.Now().After(end) {
			t.Fatal("timeout")
		}
		time.Sleep(10 * time.Millisecond)
	}
}
func TestLocalTransport(t *testing.T) {
	dir := t.TempDir()
	server, client, key := localTLS(t, dir)
	// The test never calls network() and never opens any non-loopback socket.
	l, e := net.Listen("tcp4", "127.0.0.1:0")
	check(t, e)
	defer l.Close()
	addr := l.Addr().String()
	h := newHub(dir)
	h.heartbeat = time.Minute
	ctx, stop := context.WithCancel(context.Background())
	defer stop()
	go func() {
		for {
			c, e := l.Accept()
			if e != nil {
				return
			}
			h.accept(ctx, c, server, key)
		}
	}()
	var watching atomic.Bool
	var emit func(string, string, string, []string)
	var stdout bytes.Buffer
	ended := make(chan struct{})
	go func() {
		defer close(ended)
		h.pump(ctx, dir, &stdout, func(fn func(string, string, string, []string)) func() {
			emit = fn
			watching.Store(true)
			return func() { watching.Store(false) }
		})
	}()
	cmdR, cmdW := io.Pipe()
	go h.input(cmdR, stop)
	send := func(m any) { t.Helper(); check(t, json.NewEncoder(cmdW).Encode(m)) }
	send(map[string]any{"action": "codex", "enabled": true})
	bad := key
	bad[1] ^= 1
	clientConn(t, addr, client, bad, 3, false)
	if _, rows, _ := h.state(); len(rows) != 0 || watching.Load() {
		t.Fatal("unverified peer received state")
	}
	a, idA := clientConn(t, addr, client, key, 1, true)
	b, idB := clientConn(t, addr, client, key, 2, true)
	clientConn(t, addr, client, key, 3, false)
	until(t, func() bool {
		_, v, _ := h.state()
		return watching.Load() && len(v) == 2 && v[0].ID == idB && v[1].ID == idA
	})
	nameA := filepath.Join(dir, "空文件.txt")
	nameB := filepath.Join(dir, "图像.bin")
	body := bytes.Repeat([]byte("simulated-data"), 20000)
	check(t, os.WriteFile(nameA, nil, 0600))
	check(t, os.WriteFile(nameB, body, 0600))
	send(cmd{Action: "send", ID: idA, Paths: []string{dir}})
	send(cmd{Action: "send", ID: idB, Paths: []string{`\\host\share\forbidden`}})
	send(cmd{Action: "send", ID: idB, Paths: []string{nameB}})
	send(cmd{Action: "send", ID: idA, Paths: []string{nameA}})
	fileFrame(t, b, filepath.Base(nameB), body)
	fileFrame(t, a, filepath.Base(nameA), nil)
	send(cmd{Action: "notify", Kind: "weird", App: "Codex"})
	send(cmd{Action: "notify", Kind: "done", App: `C:\forbidden`})
	send(cmd{Action: "notify", Kind: "done", App: "Codex"})
	for _, c := range []net.Conn{a, b} {
		m := getNote(t, c)
		if m.Kind != "done" || m.App != "Codex" || m.Question != "" {
			t.Fatal("bad notification")
		}
	}
	emit("choice", "演示任务", "选择显示模式", []string{"浅色", "深色"})
	emit("choice", "演示任务", "选择显示模式", []string{"浅色", "深色"})
	emit("choice", "演示任务", "是否继续", []string{"保存", "返回"})
	emit("choice", "其他对话", "是否继续", []string{"保存", "返回"})
	emit("choice", "其他对话", "是否继续", []string{"保留原版", "保存新副本"})
	for _, c := range []net.Conn{a, b} {
		m := getNote(t, c)
		if m.Kind != "choice" || m.App != "Codex" || m.Title != "演示任务" || len(m.Options) != 2 {
			t.Fatal("bad choice")
		}
		for _, want := range [][3]string{{"演示任务", "是否继续", "保存"}, {"其他对话", "是否继续", "保存"}, {"其他对话", "是否继续", "保留原版"}} {
			got := getNote(t, c)
			if got.Kind != "choice" || got.Title != want[0] || got.Question != want[1] || len(got.Options) != 2 || got.Options[0] != want[2] {
				t.Fatal("multi-question sequence was lost or reordered")
			}
		}
	}
	send(map[string]any{"action": "codex", "enabled": false})
	until(t, func() bool { return !watching.Load() })
	check(t, cmdW.Close())
	select {
	case <-ended:
	case <-time.After(2 * time.Second):
		t.Fatal("stdin EOF not honored")
	}
	scan := bufio.NewScanner(&stdout)
	for scan.Scan() {
		var snapshot struct {
			Type   string   `json:"type"`
			Phones []device `json:"phones"`
		}
		check(t, json.Unmarshal(scan.Bytes(), &snapshot))
		if snapshot.Type != "devices" || len(snapshot.Phones) > 2 {
			t.Fatal("invalid IPC output")
		}
	}
	disk, e := limited(filepath.Join(dir, "phones.json"), 4096)
	check(t, e)
	if bytes.Contains(disk, []byte("online")) || bytes.Contains(disk, []byte("secret")) {
		t.Fatal("private state persisted")
	}
	_, restored, _ := newHub(dir).state()
	if len(restored) != 2 || restored[0].Online || restored[1].Online {
		t.Fatal("unexpected persisted status")
	}
}
func TestGuardrails(t *testing.T) {
	for _, ip := range []string{"127.0.0.1", "169.254.10.10", "8.8.8.8", "0.0.0.0", "::1", "100.128.0.1"} {
		if localIP(netip.MustParseAddr(ip)) {
			t.Fatal("forbidden address admitted")
		}
	}
	for _, ip := range []string{"10.5.6.7", "172.17.0.1", "192.168.0.20", "100.64.2.9"} {
		if !localIP(netip.MustParseAddr(ip)) {
			t.Fatal("private address rejected")
		}
	}
	for _, name := range []string{`\\host\share\x`, `\\?\C:\x`, `C:\dir\..\x`, `C:\test:secret`, `C:\nul`, `C:relative`, "relative"} {
		if localPath(name) {
			t.Fatal("invalid local path admitted")
		}
	}
	good := "secretKeyHex: " + strings.Repeat("ab", 32)
	for _, raw := range []string{good + "\n" + good, " " + good, "secretKeyHex: 1234"} {
		if _, ok := keyFrom([]byte(raw)); ok {
			t.Fatal("accepted invalid config")
		}
	}
	if _, ok := keyFrom([]byte(good)); !ok {
		t.Fatal("plain key rejected")
	}
	h := newHub(t.TempDir())
	if h.command([]byte(`{"action":"stop"}`)) {
		t.Fatal("stop not honored")
	}
}
func TestHeartbeatAndDisconnect(t *testing.T) {
	dir := t.TempDir()
	server, client, key := localTLS(t, dir)
	listener, e := net.Listen("tcp4", "127.0.0.1:0")
	check(t, e)
	defer listener.Close()
	ctx, stop := context.WithCancel(context.Background())
	defer stop()
	h := newHub(dir)
	h.heartbeat = 50 * time.Millisecond
	go func() {
		if c, err := listener.Accept(); err == nil {
			h.accept(ctx, c, server, key)
		}
	}()
	c, _ := clientConn(t, listener.Addr().String(), client, key, 42, true)
	if read(t, c, 1)[0] != 0 {
		t.Fatal("expected heartbeat")
	}
	_, e = c.Write([]byte{0})
	check(t, e)
	if read(t, c, 1)[0] != 0 {
		t.Fatal("expected repeated heartbeat")
	}
	_, e = c.Write([]byte{1})
	check(t, e)
	until(t, func() bool { _, rows, _ := h.state(); return len(rows) == 1 && !rows[0].Online })
}
func TestRevocationAndBurst(t *testing.T) {
	h := newHub(t.TempDir())
	p := &phone{Identity: Identity{strings.Repeat("a", 32), "test"}, notes: make(chan pendingNotice, 4)}
	h.register(p)
	h.command([]byte(`{"action":"codex","enabled":true}`))
	for i := 0; i < 20; i++ {
		h.notify("choice", "Codex", "test", "mock", nil, true)
	}
	if len(p.notes) != 1 {
		t.Fatal("notification flood")
	}
	h.command([]byte(`{"action":"codex","enabled":false}`))
	msg := <-p.notes
	if msg.epoch == nil || msg.epoch.Load() == msg.generation {
		t.Fatal("queued notification was not revoked")
	}
	h.notify("done", "Codex", "test", "", nil, true)
	if len(p.notes) != 0 {
		t.Fatal("disabled watcher emitted a notification")
	}
}

func TestForegroundFileSession(t *testing.T) {
	dir := t.TempDir()
	server, client, key := localTLS(t, dir)
	l, e := net.Listen("tcp4", "127.0.0.1:0")
	check(t, e)
	defer l.Close()
	h := newHub(dir)
	h.heartbeat = time.Minute
	ctx, stop := context.WithCancel(context.Background())
	defer stop()
	go func() {
		for {
			c, e := l.Accept()
			if e != nil {
				return
			}
			h.accept(ctx, c, server, key)
		}
	}()
	h.command([]byte(`{"action":"codex","enabled":true}`))
	clientWithMode(t, l.Addr().String(), client, key, 18, false, "unknown")
	c, id := clientWithMode(t, l.Addr().String(), client, key, 18, true, "LumaDrop/1-files")
	_, rows, watch := h.state()
	if watch || len(rows) != 1 || !rows[0].Online || rows[0].ID != id {
		t.Fatal("foreground authentication/permissions")
	}
	full, _ := clientConn(t, l.Addr().String(), client, key, 21, true)
	if _, _, w := h.state(); !w {
		t.Fatal("full subscription not started")
	}
	h.notify("done", "Codex", "private", "", nil, true)
	if got := getNote(t, full); got.Title != "private" {
		t.Fatal("background notice missing")
	}
	path := filepath.Join(dir, "foreground.txt")
	check(t, os.WriteFile(path, []byte("hello"), 0600))
	b, e := json.Marshal(cmd{Action: "send", ID: id, Paths: []string{path}})
	check(t, e)
	h.command(b)
	fileFrame(t, c, "foreground.txt", []byte("hello"))
	reconnected, same := clientConn(t, l.Addr().String(), client, key, 18, true)
	if same != id {
		t.Fatal("scope switch must keep the same identity")
	}
	h.notify("progress", "Test", "", "", nil, false)
	if got := getNote(t, reconnected); got.App != "Test" {
		t.Fatal("upgraded phone did not receive notice")
	}
}

func TestWaitingRecovery(t *testing.T) {
	h := newHub(t.TempDir())
	h.setWaiting(true)
	ctx, stop := context.WithCancel(context.Background())
	defer stop()
	r, w := io.Pipe()
	defer r.Close()
	defer w.Close()
	go h.pump(ctx, t.TempDir(), w, nil)
	dec := json.NewDecoder(r)
	// Startup and retrying use the same process, not a restart loop.
	var msg map[string]any
	check(t, dec.Decode(&msg))
	if msg["type"] != "waiting" || len(msg) != 1 {
		t.Fatal("invalid waiting frame")
	}
	h.command([]byte(`{"action":"codex","enabled":true}`))
	h.setWaiting(false)
	for i := 0; i < 3; i++ {
		msg = nil
		check(t, dec.Decode(&msg))
		if msg["type"] == "devices" {
			h.mu.Lock()
			enabled := h.codex
			h.mu.Unlock()
			if !enabled || msg["phones"] == nil {
				t.Fatal("lost subscription or empty array")
			}
			return
		}
	}
	t.Fatal("device list did not resume")
}
