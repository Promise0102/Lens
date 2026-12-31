package main

import (
	"bufio"
	"bytes"
	"context"
	"crypto/sha256"
	"crypto/tls"
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"io"
	"net"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"sync/atomic"
	"time"
	"unicode"
	"unicode/utf8"
)

type Identity struct {
	ID   string `json:"id"`
	Name string `json:"name"`
}
type device struct {
	Identity
	Online bool `json:"online"`
}
type phone struct {
	Identity
	filesOnly bool
	conn      *tls.Conn
	closed    chan struct{}
	files     chan []string
	notes     chan pendingNotice
}
type pendingNotice struct {
	data []byte
	// Disabling a watcher also revokes its unsent notifications.
	epoch      *atomic.Uint64
	generation uint64
}
type hub struct {
	mu         sync.Mutex
	live       map[string]*phone
	history    []Identity
	changed    chan struct{}
	waiting    atomic.Bool
	authSlots  chan struct{}
	heartbeat  time.Duration
	codex      bool
	epoch      atomic.Uint64
	lastNotice map[[32]byte]time.Time
}

func newHub(home string) *hub {
	h := &hub{live: make(map[string]*phone), changed: make(chan struct{}, 1), authSlots: make(chan struct{}, 4),
		heartbeat: 12 * time.Second, lastNotice: make(map[[32]byte]time.Time)}
	var history []Identity
	if b, e := limited(filepath.Join(home, "phones.json"), 4096); e == nil && json.Unmarshal(b, &history) == nil && len(history) <= 2 {
		for _, d := range history {
			if idValid(d.ID) && nameValid(d.Name) && (len(h.history) == 0 || h.history[0].ID != d.ID) {
				h.history = append(h.history, d)
			}
		}
	}
	return h
}
func idValid(id string) bool {
	if len(id) != 32 || strings.ToLower(id) != id {
		return false
	}
	_, e := hex.DecodeString(id)
	return e == nil
}
func (h *hub) signal() {
	select {
	case h.changed <- struct{}{}:
	default:
	}
}
func (h *hub) register(p *phone) bool {
	h.mu.Lock()
	old := h.live[p.ID]
	if old == nil && len(h.live) >= 2 {
		h.mu.Unlock()
		return false
	}
	h.live[p.ID] = p
	newest := []Identity{p.Identity}
	for _, d := range h.history {
		if d.ID != p.ID && h.live[d.ID] != nil {
			newest = append(newest, d)
			break
		}
	}
	if len(newest) == 1 {
		for _, d := range h.history {
			if d.ID != p.ID {
				newest = append(newest, d)
				break
			}
		}
	}
	h.history = newest
	h.mu.Unlock()
	if old != nil {
		close(old.closed)
		old.conn.NetConn().Close()
	}
	h.signal()
	return true
}
func (h *hub) unregister(p *phone) {
	h.mu.Lock()
	if h.live[p.ID] == p {
		delete(h.live, p.ID)
		h.signal()
	}
	h.mu.Unlock()
}
func (h *hub) handle(ctx context.Context, raw net.Conn, config *tls.Config, key [32]byte) {
	defer raw.Close()
	stop := context.AfterFunc(ctx, func() { raw.Close() })
	defer stop()
	c := tls.Server(raw, config)
	d, filesOnly, ok := auth(ctx, c, key)
	<-h.authSlots
	if !ok || ctx.Err() != nil {
		return
	}
	p := &phone{Identity: d, filesOnly: filesOnly, conn: c, closed: make(chan struct{}), files: make(chan []string, 4), notes: make(chan pendingNotice, 24)}
	if !h.register(p) {
		return
	}
	defer h.unregister(p)
	if !write(c, []byte{1}) {
		return
	}
	p.serve(ctx, h.heartbeat)
}
func (h *hub) accept(ctx context.Context, c net.Conn, conf *tls.Config, key [32]byte) {
	select {
	case h.authSlots <- struct{}{}:
		go h.handle(ctx, c, conf, key)
	default:
		c.Close()
	}
}
func save(dir string, rows []Identity) {
	b, e := json.Marshal(rows)
	if e != nil {
		return
	}
	f, e := os.CreateTemp(dir, "phones-*.tmp")
	if e != nil {
		return
	}
	filename := f.Name()
	defer os.Remove(filename)
	_, e = f.Write(b)
	if f.Close() != nil || e != nil {
		return
	}
	os.Rename(filename, filepath.Join(dir, "phones.json"))
}
func (h *hub) state() ([]Identity, []device, bool) {
	h.mu.Lock()
	defer h.mu.Unlock()
	history := append([]Identity{}, h.history...)
	rows := make([]device, 0, len(history))
	for _, d := range history {
		rows = append(rows, device{d, h.live[d.ID] != nil})
	}
	return history, rows, h.codex && h.hasNoticePeer()
}

// Caller holds mu.
func (h *hub) hasNoticePeer() bool {
	for _, p := range h.live {
		if !p.filesOnly {
			return true
		}
	}
	return false
}

type cmd struct {
	Action  string   `json:"action"`
	ID      string   `json:"id,omitempty"`
	Paths   []string `json:"paths,omitempty"`
	Kind    string   `json:"kind,omitempty"`
	App     string   `json:"app,omitempty"`
	Enabled *bool    `json:"enabled,omitempty"`
}

func (h *hub) command(line []byte) bool {
	if len(line) > 256<<10 || !utf8.Valid(line) {
		return true
	}
	var job cmd
	d := json.NewDecoder(bytes.NewReader(line))
	d.DisallowUnknownFields()
	if d.Decode(&job) != nil || d.Decode(new(any)) != io.EOF {
		return true
	}
	switch job.Action {
	case "stop":
		return false
	case "send":
		if !idValid(job.ID) || len(job.Paths) < 1 || len(job.Paths) > 32 {
			return true
		}
		for _, s := range job.Paths {
			if !localPath(s) {
				return true
			}
		}
		h.mu.Lock()
		if p := h.live[job.ID]; p != nil {
			select {
			case p.files <- job.Paths:
			default:
			}
		}
		h.mu.Unlock()
	case "notify":
		h.notify(job.Kind, job.App, "", "", nil, false)
	case "codex":
		if job.Enabled != nil {
			h.mu.Lock()
			if h.codex != *job.Enabled {
				h.codex = *job.Enabled
				h.epoch.Add(1)
				clear(h.lastNotice)
			}
			h.mu.Unlock()
			h.signal()
		}
	}
	return true
}
func (h *hub) input(in io.Reader, stop context.CancelFunc) {
	defer stop()
	scanner := bufio.NewScanner(in)
	scanner.Buffer(make([]byte, 4096), 256<<10)
	for scanner.Scan() {
		if !h.command(scanner.Bytes()) {
			return
		}
	}
}
func short(s string, limit int) string {
	runes := []rune(strings.TrimSpace(s))
	if len(runes) > limit {
		runes = runes[:limit]
	}
	for i, r := range runes {
		if unicode.IsControl(r) || (r >= 0x202a && r <= 0x202e) || (r >= 0x2066 && r <= 0x2069) {
			runes[i] = ' '
		}
	}
	return string(runes)
}

type notice struct {
	Kind     string   `json:"kind"`
	App      string   `json:"app"`
	Title    string   `json:"title,omitempty"`
	Question string   `json:"question,omitempty"`
	Options  []string `json:"options,omitempty"`
}

func (h *hub) notify(kind, app, title, question string, options []string, internal bool) {
	if kind != "progress" && kind != "done" && kind != "choice" {
		return
	}
	app = strings.TrimSpace(app)
	if app == "" || len(app) > 64 || utf8.RuneCountInString(app) > 32 {
		return
	}
	for _, r := range app {
		if !unicode.IsLetter(r) && !unicode.IsDigit(r) && !strings.ContainsRune(" -_+", r) {
			return
		}
	}
	msg := notice{Kind: kind, App: app}
	if internal {
		if app != "Codex" {
			return
		}
		msg.Title = short(title, 60)
		if kind == "choice" {
			msg.Question = short(question, 160)
			for _, v := range options {
				if len(msg.Options) == 6 {
					break
				}
				if s := short(v, 64); s != "" {
					msg.Options = append(msg.Options, s)
				}
			}
		}
	}
	b, e := json.Marshal(msg)
	if e != nil || len(b) > 8192 {
		return
	}
	frame := make([]byte, 3+len(b))
	frame[0] = 2
	binary.BigEndian.PutUint16(frame[1:3], uint16(len(b)))
	copy(frame[3:], b)
	h.mu.Lock()
	defer h.mu.Unlock()
	if !h.hasNoticePeer() || (internal && !h.codex) {
		return
	}
	now := time.Now()
	interval := time.Second
	if kind == "progress" {
		interval = 10 * time.Second
	}
	// Deduplicate the exact payload, never a category. Simultaneous
	// conversations and multi-question choices must all reach the phone.
	digest := sha256.Sum256(b)
	if now.Sub(h.lastNotice[digest]) < interval {
		return
	}
	if len(h.lastNotice) >= 128 {
		var oldest [32]byte
		var timestamp time.Time
		for id, seen := range h.lastNotice {
			if now.Sub(seen) >= 10*time.Second {
				delete(h.lastNotice, id)
				continue
			}
			if timestamp.IsZero() || seen.Before(timestamp) {
				oldest, timestamp = id, seen
			}
		}
		if len(h.lastNotice) >= 128 {
			delete(h.lastNotice, oldest)
		}
	}
	h.lastNotice[digest] = now
	item := pendingNotice{data: frame}
	if internal {
		item.epoch = &h.epoch
		item.generation = h.epoch.Load()
	}
	for _, p := range h.live {
		if p.filesOnly {
			continue
		}
		select {
		case p.notes <- item:
		default:
		}
	}
}
