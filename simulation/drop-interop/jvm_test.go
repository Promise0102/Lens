package main

import (
	"bufio"
	"bytes"
	"context"
	"encoding/binary"
	"encoding/json"
	"fmt"
	"net"
	"os"
	"os/exec"
	"path/filepath"
	"testing"
	"time"
)

func TestJVMPhone(t *testing.T) {
	root := t.TempDir()
	server, _, key := localTLS(t, root)
	ca, e := os.ReadFile(filepath.Join(root, "fixture-ca.der"))
	check(t, e)
	ln, e := net.Listen("tcp4", "127.0.0.1:0")
	check(t, e)
	defer ln.Close()
	h := newHub(root)
	h.heartbeat = 600 * time.Millisecond
	ctx, cancel := context.WithTimeout(context.Background(), 27*time.Second)
	defer cancel()
	go func() {
		for {
			c, err := ln.Accept()
			if err != nil {
				return
			}
			h.accept(ctx, c, server, key)
		}
	}()
	var input bytes.Buffer
	check(t, binary.Write(&input, binary.BigEndian, int32(ln.Addr().(*net.TCPAddr).Port)))
	check(t, binary.Write(&input, binary.BigEndian, int32(len(ca))))
	input.Write(ca)
	input.Write(key[:])
	j := exec.CommandContext(ctx, "java.exe", "-cp", ".", "Phone")
	j.Stdin = &input
	j.Stderr = os.Stderr
	out, e := j.StdoutPipe()
	check(t, e)
	check(t, j.Start())
	s := bufio.NewScanner(out)
	expect := func(m string) {
		t.Helper()
		if !s.Scan() || s.Text() != m {
			t.Fatal("did not observe", m)
		}
	}
	expect("paired")
	_, peers, _ := h.state()
	ids := map[string]string{}
	for _, p := range peers {
		ids[p.Name] = p.ID
	}
	if len(ids) != 2 || ids["模拟手机11"] == "" || ids["模拟手机22"] == "" {
		t.Fatal("phone ids")
	}
	data := make([]byte, 180001)
	for i := range data {
		data[i] = byte(i % 251)
	}
	send := func(c cmd) {
		line, e := json.Marshal(c)
		check(t, e)
		if !h.command(line) {
			t.Fatal("command")
		}
	}
	for _, job := range []struct {
		name, phone string
		body        []byte
	}{{"空文件.txt", "模拟手机11", nil}, {"图像.bin", "模拟手机22", data}} {
		file := filepath.Join(root, job.name)
		check(t, os.WriteFile(file, job.body, 0600))
		send(cmd{Action: "send", Paths: []string{file}, ID: ids[job.phone]})
	}
	expect("files")
	on := true
	send(cmd{Action: "codex", Enabled: &on})
	h.notify("choice", "Codex", "测试任务", "请选择导出格式", []string{"表格", "图像"}, true)
	privateFile := filepath.Join(root, "仅文件.txt")
	check(t, os.WriteFile(privateFile, data, 0600))
	send(cmd{Action: "send", Paths: []string{privateFile}, ID: ids["模拟手机11"]})
	expect("notified")
	check(t, j.Wait())
	until(t, func() bool {
		_, rows, watch := h.state()
		return len(rows) == 2 && !rows[0].Online && !rows[1].Online && !watch
	})
	fmt.Println("PASS real Go + JVM loopback: CA/SAN localhost, foreground files-only + explicitly enabled background peer, UTF-8, directed 0 + 180001 byte files, Codex title/question/options, ACKs 0/1/2 and disconnect")
}
