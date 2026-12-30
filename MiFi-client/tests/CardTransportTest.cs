// Standalone in-memory router fixture. This test runs the production transport,
// not the -Fixture branch, with only a loopback target and a dummy session.
using System;
using System.Collections.Generic;
using System.IO;
using System.Net;
using System.Net.Sockets;
using System.Text;
using System.Threading;
using System.Threading.Tasks;

namespace UdxDesktop
{
    internal static class Bootstrap { public static readonly string Home=Path.GetTempPath(); }
    internal sealed class Preview {
        internal bool Active {get{return false;}}
        internal const string Url="https://example.invalid/";
        internal string Data(string path) {throw new Exception("No WebView");}
    }
    internal static class TransportTest
    {
        static readonly TcpListener service=new TcpListener(IPAddress.Loopback,0);
        static string origin;
        static volatile int mode;
        static int unknown, calls;
        static void Check(bool ok,string why){if(!ok)throw new Exception(why);}
        static void Serve(){
            try {
                while(true) {
                    var peer=service.AcceptTcpClient();
                    Task.Run(()=>Answer(peer));
                }
            }catch(SocketException){ }
        }
        static void Answer(TcpClient peer){
            using(peer) try {
                peer.ReceiveTimeout=4000;
                using(var stream=peer.GetStream())
                using(var lines=new StreamReader(stream,Encoding.ASCII)) {
                    var line=lines.ReadLine();
                    if(line==null)return;
                    bool auth=false;
                    string field;
                    while(!String.IsNullOrEmpty(field=lines.ReadLine()))
                        if(field=="Authorization: Bearer sample-session")auth=true;
                    var path=line.Split(' ')[1];
                    string data;
                    switch(path) {
                        case "/api/info":data="{\"thermal_temp\":35.2}";break;
                        case "/api/current_band":data="{\"Code\":0,\"Data\":{\"network_type\":\"4G LTE\",\"band\":\"B3\"}}";break;
                        case "/api/sms":data="[{\"id\":1,\"sender\":\"tester\",\"timestamp\":1734242200,\"content\":\"sample\"}]";break;
                        default:Interlocked.Increment(ref unknown);data="null";break;
                    }
                    if(!auth)Interlocked.Increment(ref unknown);
                    Interlocked.Increment(ref calls);
                    string status="200 OK";
                    if(mode==1&&path=="/api/sms")status="302 Found\r\nLocation: "+origin+"unexpected";
                    if(mode==2&&path=="/api/info")status="401 Unauthorized";
                    if(mode==3)Thread.Sleep(2000);
                    byte[] msg=Encoding.ASCII.GetBytes("HTTP/1.1 "+status+"\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: "+data.Length+"\r\n\r\n"+data);
                    stream.Write(msg,0,msg.Length);
                }
            }catch(IOException){}catch(SocketException){}
        }
        static void Main(){
            service.Start();
            origin="http://127.0.0.1:"+((IPEndPoint)service.LocalEndpoint).Port+"/";
            var worker=new Thread(Serve){IsBackground=true};worker.Start();
            try {
                using(var reader=new CardTransport(origin,"sample-session",new Preview())){
                    Check(reader.Matches(origin,"sample-session",false),"origin");
                    Check(!reader.Matches("http://127.0.0.1/","sample-session",false),"origin pin");
                    var result=reader.ReadAsync().GetAwaiter().GetResult();
                    var view=new CardValues();
                    view.Update(result.Info,result.Band,result.Inbox);
                    string json=view.Packet(false);
                    Check(json.Contains("tester") && json.Contains("4G LTE") && json.Contains("B3") && json.Contains("35.2") && !json.Contains("sample-session"),"summary");
                    Check(unknown==0 && calls==3,"unexpected destination");
                    mode=1;
                    result=reader.ReadAsync().GetAwaiter().GetResult();
                    Check(result.Inbox==null && result.Info!=null && unknown==0 && calls==6,"redirect rejected");
                    mode=2;
                    result=reader.ReadAsync().GetAwaiter().GetResult();
                    Check(result.Unauthorized && result.Inbox==null,"unauthorized");
                }
                mode=3;
                var cancel=new CardTransport(origin,"sample-session",new Preview());
                var pending=cancel.ReadAsync();
                cancel.Dispose();
                Check(pending.Wait(3500)&&pending.Result.Inbox==null,"cancel");
                Console.WriteLine("PASS loopback API: origin, normal data, bounded packet, no redirects, expired session, cancelled request");
            } finally {service.Stop();}
        }
    }
}
