//go:build windows

package main

import (
	"encoding/json"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"
	"time"
)

type cxNotice struct {
	k, title, q string
	opts        []string
}

func cxWait(t *testing.T, ch <-chan cxNotice) cxNotice {
	t.Helper()
	select {
	case n := <-ch:
		return n
	case <-time.After(4 * time.Second):
		t.Fatal("fixture event timed out")
		return cxNotice{}
	}
}
func cxNone(t *testing.T, ch <-chan cxNotice) {
	t.Helper()
	select {
	case n := <-ch:
		t.Fatalf("unexpected notice %+v", n)
	case <-time.After(140 * time.Millisecond):
	}
}
func cxAppend(t *testing.T, path, line string) {
	t.Helper()
	f, e := os.OpenFile(path, os.O_CREATE|os.O_APPEND|os.O_WRONLY, 0600)
	if e != nil {
		t.Fatal(e)
	}
	if _, e := f.WriteString(line); e != nil {
		t.Fatal(e)
	}
	if e := f.Close(); e != nil {
		t.Fatal(e)
	}
}
func TestCodexOptInTailOnly(t *testing.T) {
	home := t.TempDir()
	t.Setenv("CODEX_HOME", home)
	base := filepath.Join(home, "sessions", "2026", "01", "01")
	if e := os.MkdirAll(base, 0700); e != nil {
		t.Fatal(e)
	}
	id := "12345678-0000-4000-8000-100000000001"
	fixture := filepath.Join(base, "rollout-2026-01-01T01-02-03-"+id+".jsonl")
	index := filepath.Join(home, "session_index.jsonl")
	cxAppend(t, index, "{\"id\":\""+id+"\",\"thread_name\":\"初始名称\"}\n")
	cxAppend(t, fixture, "{\"type\":\"event_msg\",\"payload\":{\"type\":\"task_complete\",\"turn_id\":\"obsolete\"}}\n")
	out := make(chan cxNotice, 32)
	stop, ready := codexWatchAt(home, func(k, title, q string, o []string) { out <- cxNotice{k, title, q, o} })
	defer stop()
	select {
	case <-ready:
	case <-time.After(3 * time.Second):
		t.Fatal("startup")
	}
	cxNone(t, out)
	cxAppend(t, fixture, "{\"type\":\"response_item\",\"payload\":{\"type\":\"function_call_output\",\"call_id\":\"r\",\"output\":\"task_complete secret\"}}\n")
	cxAppend(t, fixture, "{\"type\":\"event_msg\",\"payload\":{\"type\":\"turn_aborted\"}}\n")
	cxAppend(t, fixture, "{\"type\":\"event_msg\",\"payload\":{\"type\":\"task_complete\",\"turn_id\":\"err\",\"error\":{\"message\":\"failed\"}}}\n")
	cxAppend(t, fixture, "{\"type\":\"response_item\",\"payload\":{\"type\":\"function_call\",\"name\":\"exec_command\",\"arguments\":\"request_user_input_async\"}}\n")
	cxAppend(t, fixture, "{\"type\":\"event_msg\",\"payload\":{\"type\":\"request_user_input\",\"questions\":[{\"question\":\"PIN?\",\"isSecret\":true}]}}\n")
	cxAppend(t, fixture, "{\"type\":\"event_msg\",\"payload\":{\"type\":\"request_user_input\",\"questions\":[{\"question\":\"Bearer private test\"}]}}\n")
	cxAppend(t, fixture, "{\"type\":\"event_msg\",\"payload\":{\"type\":\"request_user_input\",\"questions\":[{\"question\":\"C:\\\\test\\\\never.txt\"}]}}\n")
	cxAppend(t, fixture, "{\"timestamp\":\"2020-01-01T00:00:00Z\",\"type\":\"event_msg\",\"payload\":{\"type\":\"task_complete\",\"turn_id\":\"replay\"}}\n")
	cxAppend(t, filepath.Join(base, "other.jsonl"), "{\"type\":\"event_msg\",\"payload\":{\"type\":\"task_complete\",\"turn_id\":\"other\"}}\n")
	cxAppend(t, fixture, strings.Repeat("noise", 40000)+"\n")
	cxNone(t, out)
	args := map[string]any{"questions": []any{map[string]any{"title": "选择导出格式", "options": []string{"表格", "图像"}}}}
	encoded, _ := json.Marshal(args)
	req, _ := json.Marshal(map[string]any{"type": "response_item", "payload": map[string]any{"type": "function_call", "name": "request_user_input_async", "call_id": "ask", "arguments": string(encoded)}})
	cxAppend(t, fixture, string(req[:len(req)/2]))
	cxNone(t, out)
	cxAppend(t, fixture, string(req[len(req)/2:])+"\n")
	if n := cxWait(t, out); !reflect.DeepEqual(n, cxNotice{"choice", "初始名称", "选择导出格式", []string{"表格", "图像"}}) {
		t.Fatalf("mismatch %+v", n)
	}
	cxAppend(t, fixture, string(req)+"\n")
	cxAppend(t, index, "{\"id\":\""+id+"\",\"thread_name\":\"新标题\"}\n")
	cxAppend(t, fixture, "{\"type\":\"event_msg\",\"payload\":{\"type\":\"request_user_input\",\"call_id\":\"other\",\"questions\":[{\"question\":\"开关状态？\",\"options\":[{\"label\":\"开启\",\"description\":\"no\"},{\"label\":\"关闭\"}]}]}}\n")
	if n := cxWait(t, out); !reflect.DeepEqual(n, cxNotice{"choice", "新标题", "开关状态？", []string{"开启", "关闭"}}) {
		t.Fatalf("mismatch %+v", n)
	}
	cxAppend(t, fixture, "{\"type\":\"event_msg\",\"payload\":{\"type\":\"task_complete\",\"turn_id\":\"ok\",\"last_agent_message\":\"never forward this\"}}\n")
	cxAppend(t, fixture, "{\"type\":\"event_msg\",\"payload\":{\"type\":\"turn_complete\",\"turn_id\":\"ok\"}}\n")
	if n := cxWait(t, out); !reflect.DeepEqual(n, cxNotice{"done", "新标题", "", nil}) {
		t.Fatalf("mismatch %+v", n)
	}
	other := strings.Replace(fixture, "00000001.jsonl", "00000002.jsonl", 1)
	cxAppend(t, other, "{\"type\":\"session_meta\",\"payload\":{\"source\":{\"subagent\":\"task\"}}}\n{\"type\":\"event_msg\",\"payload\":{\"type\":\"task_complete\",\"turn_id\":\"child\"}}\n")
	cxNone(t, out)
	newFile := strings.Replace(fixture, "00000001.jsonl", "00000003.jsonl", 1)
	cxAppend(t, newFile, "{\"type\":\"event_msg\",\"payload\":{\"type\":\"task_complete\",\"turn_id\":\"new\"}}\n")
	if n := cxWait(t, out); n.k != "done" || n.title != "未命名对话" {
		t.Fatalf("new file %+v", n)
	}
	done := make(chan struct{})
	go func() { stop(); stop(); close(done) }()
	select {
	case <-done:
	case <-time.After(2 * time.Second):
		t.Fatal("stop blocked")
	}
	cxAppend(t, fixture, "{\"type\":\"event_msg\",\"payload\":{\"type\":\"task_complete\",\"turn_id\":\"offline\"}}\n")
	cxNone(t, out)
	stopAgain := startCodexWatch(func(k, title, q string, o []string) { out <- cxNotice{k, title, q, o} })
	cxNone(t, out)
	stopAgain()
}
func TestCodexLimits(t *testing.T) {
	for _, s := range []string{"https://example.test/a", "x\nmore", "token=hello", "cmd /c hello", "C:\\Hidden\\file", "/home/alice", "api_key = pretend"} {
		if codexShort(s, 60) != "" {
			t.Fatalf("sensitive field accepted")
		}
	}
	if len([]rune(codexShort(strings.Repeat("中", 200), 60))) != 60 {
		t.Fatal("length")
	}
	if codexShort("含\u202e方向控制", 60) != "含方向控制" {
		t.Fatal("direction")
	}
}
