using System;
using System.Windows.Forms;
using System.Drawing;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;
class BenchForm : Form {
 [STAThread] static void Main(string[] a) {
  var form = new BenchForm { ClientSize = new Size(int.Parse(a[2]),int.Parse(a[3])), FormBorderStyle=FormBorderStyle.None, ShowInTaskbar=false, StartPosition=FormStartPosition.Manual, Location=new Point(-25000,-25000) };
  var view = new WebView2 {Dock=DockStyle.Fill};
  form.Controls.Add(view);
  Timer timer = new Timer { Interval=13500 };
  timer.Tick+=(s,e)=>{timer.Stop();form.Close();};
  form.Shown+=async(s,e)=>{
    try {
     var env=await CoreWebView2Environment.CreateAsync(null,a[1],new CoreWebView2EnvironmentOptions("--no-proxy-server --disable-background-networking --disable-component-update --disable-sync --force-device-scale-factor=1"));
     await view.EnsureCoreWebView2Async(env);
     System.IO.File.WriteAllText(a[1]+".version",env.BrowserVersionString);
     view.CoreWebView2.Navigate(a[0]);
     timer.Start();
    }catch(Exception ex){System.IO.File.WriteAllText(a[1]+".error",ex.ToString());form.Close();}
  };
  Application.Run(form);
 }
 protected override bool ShowWithoutActivation {get{return true;}}
}
