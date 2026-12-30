//go:build windows

package main

// Optional read-only adapter for the local Codex rollout format. The caller
// binds this only while a paired phone is online and the user has opted in.
// No settings, database, prompt replies, tool output or history are exported.
// Reference: openai/codex codex-rs/{rollout/src/{policy,session_index},
// protocol/src/{protocol,request_user_input}}. Unsupported records fail closed.
import (
	"bufio"
	"bytes"
	"crypto/sha256"
	"encoding/binary"
	"encoding/json"
	"io"
	"io/fs"
	"os"
	"path/filepath"
	"regexp"
	"runtime"
	"strings"
	"sync"
	"syscall"
	"time"
	"unicode"
	"unicode/utf16"
	"unicode/utf8"
	"unsafe"
)

type codexEmitter = func(kind, title, question string, options []string)
type codexPosition struct {
	end         int64
	created     int64
	skip, agent bool
}
type codexTail struct {
	dir, index string
	enabledAt  time.Time
	pos        map[string]*codexPosition
	seen       map[[32]byte]time.Time
	emit       codexEmitter
	stopped    <-chan struct{}
	scratch    []byte
}

const codexLineLimit = 96 << 10

var codexRollout = regexp.MustCompile("(?i)^[0-9]{4}/[0-9]{2}/[0-9]{2}/rollout-[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}-[0-9]{2}-[0-9]{2}(?:[.][0-9]+)?-([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})[.]jsonl$")
var codexPrivate = regexp.MustCompile("(?i)(?:[a-z]:[\\\\/]|\\\\\\\\|/(?:users|home|root|etc|tmp)/|https?://|authorization:|bearer\\s+|sk-[a-z0-9_-]{12,}|-----BEGIN |(?:token|password|api[_-]?key|passwd)\\s*[:=]|powershell(?:\\.exe)?\\s|cmd(?:\\.exe)?\\s+/|[a-z0-9_+/=-]{48,})")

func codexShort(s string, limit int) string {
	if !utf8.ValidString(s) || strings.ContainsAny(s, "\x60\r\n{}") || codexPrivate.MatchString(s) {
		return ""
	}
	out := make([]rune, 0, limit)
	for _, r := range strings.TrimSpace(s) {
		if unicode.IsControl(r) || unicode.In(r, unicode.Cf, unicode.Zl, unicode.Zp) {
			continue
		}
		if len(out) == limit {
			out[limit-1] = '…'
			break
		}
		out = append(out, r)
	}
	return strings.TrimSpace(string(out))
}
func codexSafePath(path string) bool {
	if !localPath(path) {
		return false
	}
	for p := path; len(p) > 3; p = filepath.Dir(p) {
		a, e := fileAttrs(p)
		if e != nil || a&syscall.FILE_ATTRIBUTE_REPARSE_POINT != 0 {
			return false
		}
	}
	return true
}

// Rollout writers keep these files open. Share read/write/delete to avoid
// delaying the editor. Validate the final native path and reject hardlinks.
func codexOpen(path string) (*os.File, os.FileInfo) {
	if !codexSafePath(path) {
		return nil, nil
	}
	full := "\\\\?\\" + path
	u, err := syscall.UTF16PtrFromString(full)
	if err != nil {
		return nil, nil
	}
	h, err := syscall.CreateFile(u, syscall.GENERIC_READ, syscall.FILE_SHARE_READ|syscall.FILE_SHARE_WRITE|syscall.FILE_SHARE_DELETE, nil, syscall.OPEN_EXISTING, syscall.FILE_FLAG_OPEN_REPARSE_POINT, 0)
	if err != nil {
		return nil, nil
	}
	var inf syscall.ByHandleFileInformation
	buf := make([]uint16, len(full)+2)
	n, _, _ := finalPath.Call(uintptr(h), uintptr(unsafe.Pointer(&buf[0])), uintptr(len(buf)), 0)
	if n == 0 || int(n) >= len(buf) || !strings.EqualFold(syscall.UTF16ToString(buf[:n]), full) || syscall.GetFileInformationByHandle(h, &inf) != nil || inf.NumberOfLinks != 1 || inf.FileAttributes&(syscall.FILE_ATTRIBUTE_REPARSE_POINT|syscall.FILE_ATTRIBUTE_DIRECTORY) != 0 {
		syscall.CloseHandle(h)
		return nil, nil
	}
	f := os.NewFile(uintptr(h), path)
	if f == nil {
		syscall.CloseHandle(h)
		return nil, nil
	}
	info, e := f.Stat()
	if e != nil || !info.Mode().IsRegular() {
		f.Close()
		return nil, nil
	}
	return f, info
}
func codexCreated(info os.FileInfo) int64 {
	if native, ok := info.Sys().(*syscall.Win32FileAttributeData); ok {
		return native.CreationTime.Nanoseconds()
	}
	return 0
}
func (t *codexTail) closed() bool {
	select {
	case <-t.stopped:
		return true
	default:
		return false
	}
}
func (t *codexTail) title(id string) string {
	f, stat := codexOpen(t.index)
	if f == nil {
		return ""
	}
	defer f.Close()
	// The only historical *metadata* consulted is the specific thread's
	// name in the title index. Never fall back to the user's first prompt.
	offset := max(int64(0), stat.Size()-(4<<20))
	rd := bufio.NewReaderSize(io.NewSectionReader(f, offset, stat.Size()-offset), 16384)
	var title string
	discard := offset > 0
	for !t.closed() {
		line, err := rd.ReadSlice('\n')
		if err == bufio.ErrBufferFull {
			discard = true
			continue
		}
		if !discard && bytes.Contains(line, []byte(id)) {
			var entry struct {
				ID   string `json:"id"`
				Name string `json:"thread_name"`
			}
			if json.Unmarshal(line, &entry) == nil && strings.EqualFold(entry.ID, id) {
				title = codexShort(entry.Name, 60)
			}
		}
		discard = false
		if err != nil {
			break
		}
	}
	return title
}

type codexQuestion struct {
	Title    string            `json:"title"`
	Question string            `json:"question"`
	Secret   bool              `json:"isSecret"`
	Private  bool              `json:"is_secret"`
	Options  []json.RawMessage `json:"options"`
}
type codexQuestions struct {
	Questions []codexQuestion `json:"questions"`
}

func codexQuestionArgs(raw json.RawMessage) (result []codexQuestion) {
	if len(raw) == 0 || len(raw) > 48<<10 {
		return
	}
	if raw[0] == '"' {
		var data string
		if json.Unmarshal(raw, &data) != nil {
			return
		}
		raw = []byte(data)
	}
	var args codexQuestions
	if json.Unmarshal(raw, &args) == nil {
		return args.Questions
	}
	return
}
func (t *codexTail) once(id, kind, key string) bool {
	digest := sha256.Sum256([]byte(id + "\x00" + kind + "\x00" + key))
	now := time.Now()
	if at, ok := t.seen[digest]; ok && now.Sub(at) < 5*time.Minute {
		return false
	}
	if len(t.seen) >= 512 {
		for k, at := range t.seen {
			if now.Sub(at) > time.Minute {
				delete(t.seen, k)
			}
		}
		if len(t.seen) >= 512 {
			clear(t.seen)
		}
	}
	t.seen[digest] = now
	return true
}
func (t *codexTail) line(id string, p *codexPosition, b []byte) {
	if p.agent || t.closed() || len(b) > codexLineLimit {
		return
	}
	if !bytes.Contains(b, []byte("task_complete")) && !bytes.Contains(b, []byte("turn_complete")) && !bytes.Contains(b, []byte("request_user_input")) && !bytes.Contains(b, []byte("session_meta")) {
		return
	}
	// Decode only the small allow-listed fields. In particular no role,
	// message, last_agent_message, tool output or response object is retained.
	var rec struct {
		Time    string `json:"timestamp"`
		Type    string `json:"type"`
		Payload struct {
			Type      string          `json:"type"`
			Name      string          `json:"name"`
			Turn      string          `json:"turn_id"`
			Call      string          `json:"call_id"`
			Source    json.RawMessage `json:"source"`
			Error     json.RawMessage `json:"error"`
			Arguments json.RawMessage `json:"arguments"`
			Questions []codexQuestion `json:"questions"`
		} `json:"payload"`
	}
	if json.Unmarshal(b, &rec) != nil {
		return
	}
	v := rec.Payload
	if rec.Type == "session_meta" {
		p.agent = bytes.Contains(v.Source, []byte("subagent"))
		return
	}
	// A rewritten or compacted rollout may contain copies of old records.
	if rec.Time != "" {
		stamp, err := time.Parse(time.RFC3339Nano, rec.Time)
		if err != nil || stamp.Before(t.enabledAt.Add(-1*time.Second)) || time.Since(stamp) > 3*time.Minute || stamp.After(time.Now().Add(2*time.Minute)) {
			return
		}
	}
	if rec.Type == "event_msg" && (v.Type == "task_complete" || v.Type == "turn_complete") {
		if len(v.Error) > 0 && string(v.Error) != "null" {
			return
		}
		key := v.Turn
		if key == "" {
			key = rec.Time
		}
		if key == "" || !t.once(id, "done", key) {
			return
		}
		title := t.title(id)
		if title == "" {
			title = "未命名对话"
		}
		if !t.closed() {
			t.emit("done", title, "", nil)
		}
		return
	}
	var questions []codexQuestion
	if rec.Type == "response_item" && v.Type == "function_call" {
		switch v.Name {
		case "request_user_input", "request_user_input_async", "functions.request_user_input", "functions.request_user_input_async":
			questions = codexQuestionArgs(v.Arguments)
		default:
			return
		}
	} else if rec.Type == "event_msg" && (v.Type == "request_user_input" || v.Type == "request_user_input_async") {
		questions = v.Questions
	} else {
		return
	}
	if len(questions) == 0 || len(questions) > 8 {
		return
	}
	title := t.title(id)
	if title == "" {
		title = "未命名对话"
	}
	for _, q := range questions {
		if q.Secret || q.Private {
			continue
		}
		text := q.Question
		if text == "" {
			text = q.Title
		}
		text = codexShort(text, 160)
		if text == "" {
			continue
		}
		labels := make([]string, 0, min(len(q.Options), 6))
		for _, raw := range q.Options {
			var label string
			if json.Unmarshal(raw, &label) != nil {
				var opt struct {
					Label string `json:"label"`
				}
				if json.Unmarshal(raw, &opt) != nil {
					continue
				}
				label = opt.Label
			}
			if safe := codexShort(label, 64); safe != "" {
				labels = append(labels, safe)
			}
			if len(labels) == 6 {
				break
			}
		}
		if t.once(id, "choice", v.Call+"\x00"+text) && !t.closed() {
			t.emit("choice", title, text, labels)
		}
	}
}
func (t *codexTail) update(rel string) {
	if t.closed() || len(rel) > 180 {
		return
	}
	key := filepath.ToSlash(rel)
	matches := codexRollout.FindStringSubmatch(key)
	if matches == nil {
		return
	}
	file := filepath.Join(t.dir, rel)
	pos := t.pos[key]
	f, info := codexOpen(file)
	if f == nil {
		return
	}
	defer f.Close()
	created := codexCreated(info)
	if pos == nil || created != pos.created || info.Size() < pos.end {
		pos = &codexPosition{created: created}
		t.pos[key] = pos
		if created == 0 || created < t.enabledAt.UnixNano() {
			pos.end = info.Size()
			return
		}
	}
	if pos.agent || info.Size() == pos.end {
		return
	}
	// Avoid memory spikes on embedded screenshots or very large tool results.
	// Read at most 4 MiB per change; skip a partial first line after a jump.
	if info.Size()-pos.end > 4<<20 {
		pos.end = info.Size() - (4 << 20)
		pos.skip = true
	}
	if t.scratch == nil {
		t.scratch = make([]byte, codexLineLimit)
	}
	defer clear(t.scratch)
	id := strings.ToLower(matches[1])
	start := pos.end
	for start < info.Size() && !pos.agent && !t.closed() {
		count, err := f.ReadAt(t.scratch[:min(int64(len(t.scratch)), info.Size()-start)], start)
		if count == 0 {
			return
		}
		chunk := t.scratch[:count]
		for len(chunk) > 0 {
			end := bytes.IndexByte(chunk, '\n')
			if end < 0 {
				if pos.skip || len(chunk) == len(t.scratch) {
					pos.skip = true
					pos.end = start + int64(len(chunk))
					start = pos.end
					break
				}
				if start+int64(len(chunk)) == info.Size() {
					return
				}
				break
			}
			if !pos.skip {
				t.line(id, pos, chunk[:end])
			}
			start += int64(end + 1)
			pos.end = start
			pos.skip = false
			chunk = chunk[end+1:]
		}
		if err != nil {
			return
		}
	}
}
func (t *codexTail) scan(initial bool) {
	filepath.WalkDir(t.dir, func(path string, entry fs.DirEntry, err error) error {
		if t.closed() {
			return fs.SkipAll
		}
		if err != nil {
			return nil
		}
		rel, e := filepath.Rel(t.dir, path)
		if e != nil {
			return nil
		}
		if entry.IsDir() {
			if rel == "." {
				return nil
			}
			width := 2
			if !strings.Contains(rel, "\\") {
				width = 4
			}
			if len(entry.Name()) != width || strings.Trim(entry.Name(), "0123456789") != "" || strings.Count(rel, "\\") >= 3 || !codexSafePath(path) {
				return filepath.SkipDir
			}
		} else if strings.HasSuffix(entry.Name(), ".jsonl") {
			if !initial {
				t.update(rel)
				return nil
			}
			// Windows supplies size and creation time in the directory entry.
			// Establish the initial EOF without opening historical transcripts.
			key := filepath.ToSlash(rel)
			if !codexRollout.MatchString(key) {
				return nil
			}
			info, err := entry.Info()
			if err == nil && info.Mode().IsRegular() {
				t.pos[key] = &codexPosition{end: info.Size(), created: codexCreated(info)}
			}
		}
		return nil
	})
}

// Watch only the session directory. Overlapped I/O permits immediate shutdown
// even during a long period with no Codex activity. No busy loop or shell hook.
var codexNative = syscall.NewLazyDLL("kernel32.dll")
var codexCreateEvent = codexNative.NewProc("CreateEventW")
var codexResult = codexNative.NewProc("GetOverlappedResult")

func (t *codexTail) run(ready chan struct{}) {
	signaled := false
	defer func() {
		if !signaled {
			close(ready)
		}
	}()
	if !codexSafePath(t.dir) {
		return
	}
	p, err := syscall.UTF16PtrFromString(t.dir)
	if err != nil {
		return
	}
	h, err := syscall.CreateFile(p, syscall.FILE_LIST_DIRECTORY, syscall.FILE_SHARE_READ|syscall.FILE_SHARE_WRITE|syscall.FILE_SHARE_DELETE, nil, syscall.OPEN_EXISTING, syscall.FILE_FLAG_BACKUP_SEMANTICS|syscall.FILE_FLAG_OPEN_REPARSE_POINT|syscall.FILE_FLAG_OVERLAPPED, 0)
	if err != nil {
		return
	}
	defer syscall.CloseHandle(h)
	evt, _, _ := codexCreateEvent.Call(0, 1, 0, 0)
	if evt == 0 {
		return
	}
	defer syscall.CloseHandle(syscall.Handle(evt))
	result := new(syscall.Overlapped)
	result.HEvent = syscall.Handle(evt)
	data := make([]byte, 32<<10)
	var pin runtime.Pinner
	pin.Pin(result)
	pin.Pin(&data[0])
	defer pin.Unpin()
	var gate sync.Mutex
	stop := false
	finish := make(chan struct{})
	joined := make(chan struct{})
	go func() {
		defer close(joined)
		select {
		case <-t.stopped:
			gate.Lock()
			stop = true
			syscall.CancelIoEx(h, result)
			gate.Unlock()
		case <-finish:
		}
	}()
	defer func() { close(finish); <-joined }()
	first := true
	for !t.closed() {
		gate.Lock()
		if stop {
			gate.Unlock()
			return
		}
		*result = syscall.Overlapped{HEvent: syscall.Handle(evt)}
		err = syscall.ReadDirectoryChanges(h, &data[0], uint32(len(data)), true, syscall.FILE_NOTIFY_CHANGE_FILE_NAME|syscall.FILE_NOTIFY_CHANGE_SIZE|syscall.FILE_NOTIFY_CHANGE_LAST_WRITE, nil, result, 0)
		gate.Unlock()
		if err != nil && err != syscall.ERROR_IO_PENDING {
			return
		}
		if first {
			t.scan(true)
			first = false
			close(ready)
			signaled = true
		}
		var n uint32
		ok, _, _ := codexResult.Call(uintptr(h), uintptr(unsafe.Pointer(result)), uintptr(unsafe.Pointer(&n)), 1)
		if ok == 0 || t.closed() {
			return
		}
		if n == 0 || int(n) > len(data) {
			t.scan(false)
			continue
		}
		items := map[string]bool{}
		for buf := data[:n]; len(buf) >= 12; {
			next, action, size := int(binary.LittleEndian.Uint32(buf)), binary.LittleEndian.Uint32(buf[4:]), int(binary.LittleEndian.Uint32(buf[8:]))
			if size < 2 || size > len(buf)-12 || size%2 != 0 {
				break
			}
			if size <= 360 && (action == syscall.FILE_ACTION_MODIFIED || action == syscall.FILE_ACTION_ADDED || action == syscall.FILE_ACTION_RENAMED_NEW_NAME) {
				name := make([]uint16, size/2)
				for i := range name {
					name[i] = binary.LittleEndian.Uint16(buf[12+2*i:])
				}
				items[string(utf16.Decode(name))] = true
			}
			if next < 12+size || next > len(buf) {
				break
			}
			buf = buf[next:]
		}
		for item := range items {
			t.update(item)
		}
	}
}

func codexWatchAt(home string, emit codexEmitter) (func(), <-chan struct{}) {
	ready := make(chan struct{})
	stop := make(chan struct{})
	done := make(chan struct{})
	var once sync.Once
	tail := &codexTail{dir: filepath.Join(home, "sessions"), index: filepath.Join(home, "session_index.jsonl"), enabledAt: time.Now(), pos: make(map[string]*codexPosition), seen: make(map[[32]byte]time.Time), emit: emit, stopped: stop}
	go func() { defer close(done); tail.run(ready) }()
	return func() { once.Do(func() { close(stop) }); <-done }, ready
}
func startCodexWatch(emit func(kind, title, question string, options []string)) func() {
	home := os.Getenv("CODEX_HOME")
	if home == "" {
		user, err := os.UserHomeDir()
		if err != nil {
			return func() {}
		}
		home = filepath.Join(user, ".codex")
	}
	if emit == nil || !filepath.IsAbs(home) {
		return func() {}
	}
	closeWatch, _ := codexWatchAt(filepath.Clean(home), emit)
	return closeWatch
}
