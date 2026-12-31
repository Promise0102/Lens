package main

import (
	"bytes"
	"context"
	"crypto/tls"
	"encoding/json"
	"io"
	"net"
	"net/netip"
	"os"
	"slices"
	"time"
)

var carrier = netip.MustParsePrefix("100.64.0.0/10")

func localIP(ip netip.Addr) bool {
	return ip.Is4() && (ip.IsPrivate() || carrier.Contains(ip))
}
func privateAddresses() map[netip.Addr]bool {
	found := map[netip.Addr]bool{}
	addrs, e := net.InterfaceAddrs()
	if e != nil {
		return found
	}
	for _, a := range addrs {
		if p, ok := a.(*net.IPNet); ok {
			if ip, ok := netip.AddrFromSlice(p.IP); ok && localIP(ip.Unmap()) {
				found[ip.Unmap()] = true
			}
		}
	}
	return found
}
func (h *hub) listen(ctx context.Context, l net.Listener, conf *tls.Config, key [32]byte) {
	for {
		c, e := l.Accept()
		if e != nil {
			return
		}
		a, ok := c.RemoteAddr().(*net.TCPAddr)
		if !ok || !localIP(a.AddrPort().Addr().Unmap()) || ctx.Err() != nil {
			c.Close()
			continue
		}
		h.accept(ctx, c, conf, key)
	}
}
func (h *hub) setWaiting(value bool) {
	if h.waiting.Swap(value) != value {
		h.signal()
	}
}

// Keep stdin, credentials and the private listeners on separate lifetimes.
// WindSend may create its config well after Lens starts, and the LAN can
// disappear while the computer sleeps. Retry without respawning the helper.
func (h *hub) network(ctx context.Context, home string) {
	type socket struct {
		l    net.Listener
		done chan struct{}
		stop context.CancelFunc
	}
	ls := map[netip.Addr]socket{}
	closeOne := func(ip netip.Addr) {
		item := ls[ip]
		item.stop()
		item.l.Close()
		delete(ls, ip)
	}
	closeAll := func() {
		for ip := range ls {
			closeOne(ip)
		}
	}
	defer closeAll()
	var conf *tls.Config
	var key [32]byte
	var stamp credentialStamp
	delay := time.Second
	for ctx.Err() == nil {
		next, ok := stampCredentials(home)
		if !ok || conf == nil || next != stamp {
			var fresh *tls.Config
			var secret [32]byte
			if ok {
				fresh, secret, ok = readCredentials(home)
			}
			if !ok || conf == nil || secret != key ||
				!bytes.Equal(conf.Certificates[0].Certificate[0], fresh.Certificates[0].Certificate[0]) {
				closeAll()
			}
			conf, key, stamp = fresh, secret, next
		}
		if conf != nil {
			found := privateAddresses()
			for ip, listener := range ls {
				if !found[ip] {
					closeOne(ip)
					continue
				}
				select {
				case <-listener.done:
					closeOne(ip)
				default:
				}
			}
			for ip := range found {
				if _, exists := ls[ip]; exists {
					continue
				}
				l, e := net.ListenTCP("tcp4", net.TCPAddrFromAddrPort(netip.AddrPortFrom(ip, 6780)))
				if e != nil {
					continue
				}
				child, cancel := context.WithCancel(ctx)
				done := make(chan struct{})
				ls[ip] = socket{l, done, cancel}
				go func(config *tls.Config, k [32]byte) {
					defer close(done)
					h.listen(child, l, config, k)
				}(conf, key)
			}
		}
		if len(ls) > 0 {
			delay = 10 * time.Second
		} else if !h.waiting.Load() {
			delay = time.Second
		}
		h.setWaiting(len(ls) == 0)
		select {
		case <-ctx.Done():
			return
		case <-time.After(delay):
		}
		if len(ls) == 0 {
			delay = min(8*time.Second, delay*2)
		}
	}
}

type watchFunc func(func(string, string, string, []string)) func()

func (h *hub) pump(ctx context.Context, dir string, out io.Writer, watch watchFunc) {
	encoder := json.NewEncoder(out)
	var stop func()
	defer func() {
		if stop != nil {
			stop()
		}
	}()
	var previous []Identity
	h.signal()
	for {
		select {
		case <-ctx.Done():
			return
		case <-h.changed:
			history, rows, needed := h.state()
			if h.waiting.Load() {
				if stop != nil {
					stop()
					stop = nil
				}
				if encoder.Encode(map[string]string{"type": "waiting"}) != nil {
					return
				}
				continue
			}
			if needed && stop == nil && watch != nil {
				stop = watch(func(kind, title, question string, options []string) {
					h.notify(kind, "Codex", title, question, options, true)
				})
			} else if !needed && stop != nil {
				stop()
				stop = nil
			}
			if !slices.Equal(previous, history) {
				save(dir, history)
				previous = history
			}
			state := struct {
				Type   string   `json:"type"`
				Phones []device `json:"phones"`
			}{"devices", rows}
			if encoder.Encode(state) != nil {
				return
			}
		}
	}
}
func run(watch watchFunc) {
	if len(os.Args) != 2 || os.Args[1] != "--stdio" {
		return
	}
	home, e := os.Getwd()
	if e != nil {
		return
	}
	ctx, stop := context.WithCancel(context.Background())
	defer stop()
	h := newHub(home)
	go h.input(os.Stdin, stop)
	h.waiting.Store(true)
	go h.network(ctx, home)
	h.pump(ctx, home, os.Stdout, watch)
}
