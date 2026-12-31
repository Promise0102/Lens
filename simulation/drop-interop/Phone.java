import java.io.*;
import java.net.*;
import javax.net.ssl.*;
import javax.crypto.*;
import javax.crypto.spec.SecretKeySpec;
import java.security.*;
import java.security.cert.*;
import java.nio.charset.StandardCharsets;
import java.util.*;

// DataInputStream follows LumaDropReceiver: unsigned shorts and longs are
// network order. Only a generated test CA and the dedicated loopback port.
final class Phone implements AutoCloseable {
  static SSLContext ssl;
  final SSLSocket socket;
  final DataInputStream in;
  final DataOutputStream out;
  static void require(boolean ok) throws IOException {if(!ok)throw new IOException("protocol mismatch");}
  static byte[] utf(String s){return s.getBytes(StandardCharsets.UTF_8);}
  static void init(byte[] root) throws Exception {
    X509Certificate ca=(X509Certificate)CertificateFactory.getInstance("X.509").generateCertificate(new ByteArrayInputStream(root));
    ca.checkValidity();require(ca.getBasicConstraints()>=0);
    KeyStore ks=KeyStore.getInstance(KeyStore.getDefaultType());ks.load(null,null);ks.setCertificateEntry("paired-computer",ca);
    TrustManagerFactory trust=TrustManagerFactory.getInstance(TrustManagerFactory.getDefaultAlgorithm());
    trust.init(ks);ssl=SSLContext.getInstance("TLS");ssl.init(null,trust.getTrustManagers(),null);
  }
  Phone(int port,byte[] key,int marker) throws Exception {
    Socket raw=new Socket(Proxy.NO_PROXY);
    raw.connect(new InetSocketAddress(InetAddress.getByAddress(new byte[]{127,0,0,1}),port),5000);
    socket=(SSLSocket)ssl.getSocketFactory().createSocket(raw,"localhost",port,true);
    socket.setSoTimeout(10000);socket.setEnabledProtocols(new String[]{"TLSv1.3","TLSv1.2"});
    SSLParameters p=socket.getSSLParameters();p.setEndpointIdentificationAlgorithm("HTTPS");socket.setSSLParameters(p);socket.startHandshake();
    X509Certificate leaf=(X509Certificate)socket.getSession().getPeerCertificates()[0];
    leaf.checkValidity();
    require(leaf.getSubjectAlternativeNames().stream().anyMatch(e->e.get(0).equals(2)&&"localhost".equalsIgnoreCase((String)e.get(1))));
    in=new DataInputStream(new BufferedInputStream(socket.getInputStream(),32768));
    out=new DataOutputStream(socket.getOutputStream());
    byte[] nonce=new byte[32],install=new byte[32],name=utf("模拟手机"+marker);
    in.readFully(nonce);Arrays.fill(install,(byte)marker);
    byte[] len={(byte)(name.length>>>8),(byte)name.length};
    Mac mac=Mac.getInstance("HmacSHA256");mac.init(new SecretKeySpec(key,"HmacSHA256"));
    mac.update(utf(marker==11 ? "LumaDrop/1-files" : "LumaDrop/1"));mac.update(nonce);mac.update(install);mac.update(len);mac.update(name);
    out.write(install);out.write(len);out.write(name);out.write(mac.doFinal());out.flush();
    require(in.readUnsignedByte()==1);
  }
  void ack(int type)throws IOException{out.writeByte(type);out.flush();}
  int frame()throws IOException{int type=in.readUnsignedByte();while(type==0){ack(0);type=in.readUnsignedByte();}return type;}
  String text(int max)throws IOException{int n=in.readUnsignedShort();require(n>0&&n<=max);byte[] b=new byte[n];in.readFully(b);return new String(b,StandardCharsets.UTF_8);}
  void file(String wanted,byte[] expected)throws Exception{
    require(frame()==1&&text(1024).equals(wanted));long size=in.readLong();
    require(size==expected.length);byte[] b=new byte[expected.length];in.readFully(b);require(Arrays.equals(b,expected));ack(1);
  }
  void note()throws IOException{
    require(frame()==2);String m=text(8192);
    for(String field:new String[]{"\"kind\":\"choice\"","\"app\":\"Codex\"","\"title\":\"测试任务\"","\"question\":\"请选择导出格式\"","\"options\":[\"表格\",\"图像\"]"})require(m.contains(field));ack(2);
  }
  public void close()throws IOException{socket.close();}
  public static void main(String[] args)throws Exception{
    DataInputStream reader=new DataInputStream(System.in);
    int port=reader.readInt(),len=reader.readInt();require(len>128 && len<16384);
    byte[] cert=new byte[len],key=new byte[32];reader.readFully(cert);reader.readFully(key);
    init(cert);
    try(Phone a=new Phone(port,key,11);Phone b=new Phone(port,key,22)){
      System.out.println("paired");
      byte[] bytes=new byte[180001];for(int i=0;i<bytes.length;i++)bytes[i]=(byte)(i%251);
      b.file("图像.bin",bytes);a.file("空文件.txt",new byte[0]);
      System.out.println("files");
      // A foreground phone receives the next file, never the preceding Codex message.
      b.note();a.file("仅文件.txt",bytes);
      int tick=a.in.readUnsignedByte();require(tick==0);a.ack(0);
      System.out.println("notified");
    }
  }
}
