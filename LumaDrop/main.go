package main

import (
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
func (h *hub) network(ctx context.Context, conf *tls.Config, key [32]byte) {
	ls := map[netip.Addr]net.Listener{}
	defer func() {
		for _, l := range ls {
			l.Close()
		}
	}()
	t := time.NewTicker(20 * time.Second)
	defer t.Stop()
	for {
		if ctx.Err() != nil {
			return
		}
		found := privateAddresses()
		for ip, l := range ls {
			if !found[ip] {
				l.Close()
				delete(ls, ip)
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
			ls[ip] = l
			go h.listen(ctx, l, conf, key)
		}
		select {
		case <-ctx.Done():
			return
		case <-t.C:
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
	conf, key, ok := waitCredentials(ctx, home)
	if !ok || ctx.Err() != nil {
		return
	}
	go h.network(ctx, conf, key)
	h.pump(ctx, home, os.Stdout, watch)
}
