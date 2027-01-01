package com.doraemon.windsend.sync;

import java.io.*;
import java.nio.ByteBuffer;
import java.util.Arrays;
import java.util.HexFormat;
import javax.crypto.Mac;
import javax.crypto.spec.SecretKeySpec;
import static java.nio.charset.StandardCharsets.UTF_8;

/** JVM-only JNI contract check with synthetic inputs, no network or Android runtime. */
final class DropProtocol {
    static { System.loadLibrary("lumalink_android"); }
    public static final DropProtocol INSTANCE = new DropProtocol();

    native byte[] pairedAddress(byte[] ip, boolean relay, boolean cert, byte[] key);
    native int target(boolean visible, boolean service, boolean paused, int count, boolean explicit, int index);
    native int serviceAction(boolean stop, boolean owner, boolean same, boolean visible, boolean notifications);
    native long recoveryMs(boolean running, boolean active, boolean closed, boolean recoverable, long previous);
    native boolean clipboardAccess(boolean sameVisit, boolean disposed, boolean paused, boolean visible,
                                   boolean focused, boolean background, boolean unlocked);
    native void receive(boolean filesOnly, byte[] key, byte[] install, byte[] model, DropIo io) throws IOException;
    native byte[] status(boolean clipboard, boolean island);
    native byte[] fileNotice(byte[] name);
    native long nextRetry(boolean filesOnly, long previous);

    public static void main(String[] args) throws Exception { StreamChecks.main(args); }
}

// Also runnable with the production Kotlin DropProtocol/DropIo first on the classpath.
final class StreamChecks {
    private static void require(boolean value) {
        if (!value) throw new AssertionError();
    }

    public static void main(String[] args) throws Exception {
        DropProtocol protocol = DropProtocol.INSTANCE;
        byte[] pair = "ad".repeat(32).getBytes(UTF_8);
        require(Arrays.equals(protocol.pairedAddress("10.2.3.4".getBytes(UTF_8), false, true, pair), new byte[] {10,2,3,4}));
        require(protocol.pairedAddress("127.0.0.1".getBytes(UTF_8), false, true, pair) == null);
        require(protocol.pairedAddress("localhost".getBytes(UTF_8), false, true, pair) == null);
        require(protocol.pairedAddress("10.2.3.4".getBytes(UTF_8), true, true, pair) == null);
        require(protocol.pairedAddress("10.2.3.4".getBytes(UTF_8), false, false, pair) == null);
        require(protocol.pairedAddress("10.2.3.4".getBytes(UTF_8), false, true, new byte[64]) == null);
        require(protocol.target(true,false,false,1,false,-1) == 0);
        require(protocol.target(true,false,false,2,false,-1) == -1);
        require(protocol.target(true,false,false,2,true,1) == 1);
        require(protocol.target(true,true,false,2,true,1) == -1);
        require(protocol.target(true,false,false,2,true,-1) == -2);
        require(protocol.serviceAction(false,false,false,true,true) == 1);
        require(protocol.serviceAction(false,true,true,true,true) == 0);
        require(protocol.serviceAction(false,true,false,true,true) == -1);
        require(protocol.serviceAction(true,true,false,false,false) == 2);
        require(protocol.recoveryMs(true,false,true,true,0) == 3000);
        require(protocol.recoveryMs(true,false,true,true,48000) == 48000);
        require(protocol.recoveryMs(true,false,true,false,3000) == -1);
        require(protocol.recoveryMs(false,false,true,true,3000) == -2);
        require(protocol.recoveryMs(true,true,false,false,3000) == 0);
        require(!protocol.clipboardAccess(true,false,false,false,false,true,false));
        require(protocol.clipboardAccess(true,false,false,false,false,true,true));
        require(!protocol.clipboardAccess(true,true,false,true,true,true,true));
        require(new String(protocol.status(false,true),UTF_8).contains("正在等待剪贴板"));
        require(new String(protocol.fileNotice("文件\u200b  名".getBytes(UTF_8)),UTF_8).equals("文件 名"));
        byte[] key = new byte[32], challenge = new byte[32], install = new byte[32];
        for (int i = 0; i < 32; ++i) {
            key[i] = (byte) i;
            challenge[i] = (byte) (i * 3);
            install[i] = (byte) (255 - i);
        }
        byte[] model = "测试📱".getBytes(UTF_8);
        byte[] file = "图纸📐.pdf".getBytes(UTF_8);
        byte[] notice = "{\"kind\":\"done\",\"app\":\"test\"}".getBytes(UTF_8);
        for (boolean foreground : new boolean[]{false, true}) {
            // Same authenticated wire transcript as the original Kotlin receiver.
            Mac mac = Mac.getInstance("HmacSHA256");
            mac.init(new SecretKeySpec(key, "HmacSHA256"));
            mac.update((foreground ? "LumaDrop/1-files" : "LumaDrop/1").getBytes(UTF_8));
            mac.update(challenge);
            ByteBuffer wire = ByteBuffer.allocate(66 + model.length);
            wire.put(install).putShort((short) model.length).put(model);
            mac.update(wire.array(), 0, wire.position());
            wire.put(mac.doFinal());
            byte[] hex = HexFormat.of().formatHex(key).getBytes(UTF_8);
            byte[] data = new byte[131079];
            for (int i = 0; i < data.length; i++) data[i] = (byte)i;
            byte[] heartbeat = new byte[1200];
            byte[] goodFile = frame(1, file, data.length, data);
            byte[] zeroFile = frame(1, file, 0, new byte[0]);
            byte[] message = frame(2, notice, 0, new byte[0]);
            byte[] login = wire.array();
            for (String fail : new String[]{"", "begin", "write", "sync", "publish", "revoked", "ack"}) {
                MemoryIo io = new MemoryIo(join(challenge, new byte[]{1}, heartbeat, goodFile, new byte[]{127}));
                io.fail = fail;
                byte[] copy = hex.clone();
                try {
                    protocol.receive(foreground, copy, install, model, io);
                    require(fail.isEmpty());
                } catch (IOException e) {
                    require(!fail.isEmpty() && fail.equals(e.getMessage()));
                }
                require(Arrays.equals(copy, new byte[64]));
                require(io.closed && io.online && io.offline && io.began);
                boolean committed = fail.isEmpty() || fail.equals("ack");
                require(io.committed == committed && io.aborted != committed);
                require(io.notified == fail.isEmpty());
                require(Arrays.equals(io.output.toByteArray(), join(login, heartbeat,
                        fail.isEmpty() ? new byte[]{1} : new byte[0])));
                if (committed) {
                    require(io.name.equals("图纸📐 (1).pdf"));
                    require(io.chunks == 3 && Arrays.equals(io.payload.toByteArray(), data));
                }
            }
            for (byte[] invalid : new byte[][]{
                    frame(1, file, (1L << 32) + 1, new byte[0]), frame(1, file, -1, new byte[0]),
                    frame(1, "../x".getBytes(UTF_8), 0, new byte[0]),
                    new byte[]{1,0,0}, new byte[]{1,4,1}, new byte[]{2,32,1}}) {
                MemoryIo io = new MemoryIo(join(challenge, new byte[]{1}, invalid));
                protocol.receive(foreground, hex.clone(), install, model, io);
                require(io.closed && io.offline && !io.began && !io.aborted && !io.notice);
                require(Arrays.equals(io.output.toByteArray(), login));
            }
            MemoryIo notices = new MemoryIo(join(challenge, new byte[]{1}, message, new byte[]{127}));
            protocol.receive(foreground, hex.clone(), install, model, notices);
            require(notices.closed && notices.notice != foreground);
            require(Arrays.equals(notices.output.toByteArray(), foreground ? login : join(login, new byte[]{2})));

            MemoryIo empty = new MemoryIo(join(challenge, new byte[]{1}, zeroFile, new byte[]{127}));
            protocol.receive(foreground, hex.clone(), install, model, empty);
            require(empty.committed && empty.notified && empty.chunks == 0);
            require(Arrays.equals(empty.output.toByteArray(), join(login, new byte[]{1})));

            MemoryIo two = new MemoryIo(join(challenge, new byte[]{1}, zeroFile, new byte[]{0}, goodFile, new byte[]{127}));
            protocol.receive(foreground, hex.clone(), install, model, two);
            require(two.notifications == 2 && two.closed && !two.aborted);
            require(Arrays.equals(two.payload.toByteArray(), data));
            require(Arrays.equals(two.output.toByteArray(), join(login, new byte[]{1,0,1})));

            MemoryIo cancel = new MemoryIo(join(challenge, new byte[]{1}, goodFile));
            cancel.fail = "cancel";
            try {
                protocol.receive(foreground, hex.clone(), install, model, cancel);
                throw new AssertionError();
            } catch (java.util.concurrent.CancellationException expected) {
                require(cancel.closed && cancel.aborted && cancel.chunks == 1 && cancel.offline);
                require(Arrays.equals(cancel.output.toByteArray(), login));
            }

            MemoryIo cut = new MemoryIo(join(challenge, new byte[]{1}, Arrays.copyOf(goodFile, goodFile.length-1)));
            try {
                protocol.receive(foreground, hex.clone(), install, model, cut);
                throw new AssertionError();
            } catch (EOFException expected) {
                require(cut.aborted && cut.offline && !cut.committed && !cut.notified);
                require(Arrays.equals(cut.output.toByteArray(), login));
            }
            MemoryIo denied = new MemoryIo(join(challenge, new byte[]{0}, goodFile));
            protocol.receive(foreground, hex.clone(), install, model, denied);
            require(denied.closed && !denied.online && !denied.offline && !denied.began);
            require(Arrays.equals(denied.output.toByteArray(), login));
            MemoryIo invalidKey = new MemoryIo(challenge);
            protocol.receive(foreground, new byte[64], install, model, invalidKey);
            require(invalidKey.closed && !invalidKey.online && invalidKey.output.size() == 0);

            // Re-authenticate after a rejected connection and a failed write.
            // Exercise far more JNI local references than an Android local frame.
            byte[] keepalive = new byte[65_536];
            MemoryIo next = new MemoryIo(join(challenge, new byte[]{1}, keepalive, zeroFile, new byte[]{127}));
            protocol.receive(foreground, hex.clone(), install, model, next);
            require(next.closed && next.offline && !next.notice && next.notifications == 1);
            require(Arrays.equals(next.output.toByteArray(), join(login, keepalive, new byte[]{1})));
            MemoryIo restart = new MemoryIo(join(challenge, new byte[]{1,0,127}));
            protocol.receive(foreground, hex.clone(), install, model, restart);
            require(!restart.notice && restart.notifications == 0 && restart.offline);
            require(Arrays.equals(restart.output.toByteArray(), join(login, new byte[]{0})));
            require(protocol.nextRetry(foreground, 16000L) == (foreground ? 8000L : 20000L));
        }
        System.out.println("PASS: JNI, pairing, lifecycle, clipboard authorization, HMAC, framing, 65536 heartbeats per mode, rollback, file limits and reconnects");
    }

    private static byte[] frame(int type, byte[] header, long length, byte[] data) throws IOException {
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        DataOutputStream out = new DataOutputStream(bytes);
        out.writeByte(type);
        out.writeShort(header.length);
        out.write(header);
        if (type == 1) out.writeLong(length);
        out.write(data);
        return bytes.toByteArray();
    }

    private static byte[] join(byte[]... parts) throws IOException {
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        for (byte[] part : parts) bytes.write(part);
        return bytes.toByteArray();
    }

    static final class MemoryIo implements DropIo {
        final DataInputStream input;
        final ByteArrayOutputStream output = new ByteArrayOutputStream(), payload = new ByteArrayOutputStream();
        String fail = "", name;
        boolean online, offline, closed, began, synced, committed, notified, aborted, notice;
        int attempts, chunks, notifications;

        MemoryIo(byte[] incoming) { input = new DataInputStream(new ByteArrayInputStream(incoming)); }
        void fault(String stage) throws IOException { if (stage.equals(fail)) throw new IOException(stage); }
        public void active() throws IOException {
            if (chunks == 1 && fail.equals("cancel")) throw new java.util.concurrent.CancellationException();
            if (synced && !committed) fault("revoked");
        }
        public int read(byte[] buffer, int offset, int count) throws IOException {
            int n = input.read(buffer, offset, Math.min(count, 8191));
            if (n <= 0) throw new EOFException();
            return n;
        }
        public void send(byte[] bytes) throws IOException {
            if (bytes.length == 1 && bytes[0] == 1) { require(committed); fault("ack"); }
            output.write(bytes);
        }
        public void connected() { require(!online); online = true; }
        public void notice(byte[] bytes) {
            String text = new String(bytes, UTF_8);
            require(online && text.contains("已完成 · Codex 任务") && text.contains("Codex 已完成本轮工作"));
            notice = true;
        }
        public void begin(byte[] bytes) throws IOException {
            String destination = new String(bytes, UTF_8);
            require(online && (!began || notified) && destination.contains("\"name\":\"图纸📐.pdf\""));
            require(destination.contains("\"folder\":\"棱光互联\"") && destination.contains("\"extension\":\"pdf\""));
            began = true;
            committed = synced = notified = false;
            attempts = chunks = 0;
            payload.reset();
            fault("begin");
        }
        public void write(byte[] buffer, int count) throws IOException {
            require(began && count > 0 && count <= 65536 && !synced);
            fault("write");
            chunks++;
            payload.write(buffer, 0, count);
        }
        public void sync() throws IOException { require(began); fault("sync"); synced = true; }
        public boolean publish(byte[] candidate) throws IOException {
            require(synced && !committed);
            fault("publish");
            name = new String(candidate, UTF_8);
            if (++attempts == 1) { require(name.equals("图纸📐.pdf")); return false; }
            return committed = true;
        }
        public void received() { require(committed); notified = true; notifications++; }
        public void finish(boolean abort, boolean disconnect) {
            require(!closed && disconnect == online && abort == (began && !committed));
            aborted = abort;
            offline = disconnect;
            closed = true;
        }
    }
}

// Matches the callback contract of the platform adapter without loading Android.
interface DropIo {
    void active() throws IOException;
    int read(byte[] buffer, int offset, int count) throws IOException;
    void send(byte[] packet) throws IOException;
    void connected();
    void notice(byte[] payload);
    void begin(byte[] metadata) throws IOException;
    void write(byte[] buffer, int count) throws IOException;
    void sync() throws IOException;
    boolean publish(byte[] candidate) throws IOException;
    void received();
    void finish(boolean abort, boolean disconnect);
}
