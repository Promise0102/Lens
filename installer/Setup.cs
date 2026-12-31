using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;

[assembly: AssemblyTitle("Lens 安装程序")]
[assembly: AssemblyProduct("Lens 安装程序")]
[assembly: AssemblyCompany("Lens")]
[assembly: AssemblyDescription("Lens · Windows x64 离线安装程序")]
[assembly: AssemblyFileVersion("1.1.7.24")]
[assembly: AssemblyVersion("1.1.7.24")]
[assembly: System.Runtime.Versioning.TargetFramework(".NETFramework,Version=v4.8")]

namespace LumaSetup
{
    internal static class Program
    {
        [STAThread] static void Main()
        {
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            bool first;
            using(var mutex=new Mutex(true,@"Local\Lens.OfflineSetup.11717",out first)) {
                if (!first) { MessageBox.Show("安装程序已打开。",Files.Product);return; }
                try { Application.Run(new SetupWindow()); }
                catch(Exception ex) { MessageBox.Show(ex.GetBaseException().Message,Files.Product,MessageBoxButtons.OK,MessageBoxIcon.Error); }
            }
        }
    }

    internal static class DesktopLink
    {
        static string DesktopPath
        {
            get { return Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory); }
        }
        static readonly StringComparer CI=StringComparer.OrdinalIgnoreCase;
        static string Shortcut(string link,string newTarget)
        {
            var t=Type.GetTypeFromProgID("WScript.Shell",true);
            dynamic automation=Activator.CreateInstance(t), item=null;
            try {
                item=automation.CreateShortcut(link);
                if(newTarget==null)return String.IsNullOrWhiteSpace((string)item.Arguments)?(string)item.TargetPath:null;
                var folder=Path.GetDirectoryName(newTarget);
                item.TargetPath=newTarget;
                item.WorkingDirectory=folder;
                item.IconLocation=Path.Combine(folder,Files.Icon)+",0";
                item.Description=Files.Product;
                item.Save();
                return newTarget;
            } finally {
                if((object)item!=null)Marshal.FinalReleaseComObject((object)item);
                Marshal.FinalReleaseComObject((object)automation);
            }
        }
        static string PlainTarget(string file)
        {
            try {
                if(!Path.IsPathRooted(file)||!File.Exists(file)||(File.GetAttributes(file)&FileAttributes.ReparsePoint)!=0)return null;
                var target=Shortcut(file,null);
                if(String.IsNullOrWhiteSpace(target)||!Path.IsPathRooted(target)||target.StartsWith(@"\\")||
                    !CI.Equals(Path.GetFullPath(target),target))return null;
                return target;
            }catch{return null;}
        }
        internal static string FindAt(string desktop)
        {
            foreach(var title in new[]{Files.Product,Files.LegacyProduct}){
                try{
                    var target=PlainTarget(Path.Combine(desktop,title+".lnk"));
                    if(target==null)continue;
                    string folder=Files.Folder(Path.GetDirectoryName(target));
                    if(title==Files.Product){
                        if(CI.Equals(Path.GetFileName(target),Files.Executable)&&Files.SameApp(target))return folder;
                    }else if(CI.Equals(Path.GetFileName(target),Files.LegacyExecutable)&&Files.LegacyApp(target))return folder;
                }catch{}
            }
            return null;
        }
        internal static string Existing(){return FindAt(DesktopPath);}
        internal static void WriteAt(string desktop,string root,string backup)
        {
            if(String.IsNullOrWhiteSpace(desktop)||!Path.IsPathRooted(desktop)||!Directory.Exists(desktop))
                throw new IOException("无法访问当前用户的桌面。");
            root=Files.Folder(root);
            string target=Path.Combine(root,Files.Executable),icon=Path.Combine(root,Files.Icon);
            if(!Files.SameApp(target)||!File.Exists(icon)||(File.GetAttributes(icon)&FileAttributes.ReparsePoint)!=0)
                throw new IOException("Lens 主程序或图标尚未就绪。");
            var file=Path.Combine(desktop,Files.Product+".lnk");
            bool exists=File.Exists(file);
            if(exists&&!CI.Equals(PlainTarget(file),target))
                throw new IOException("已有同名的其他快捷方式，已保留。");
            var tmp=Path.Combine(desktop,".Lens-"+Guid.NewGuid().ToString("N")+".lnk");
            try {
                Shortcut(tmp,target);
                if(!CI.Equals(PlainTarget(tmp),target))throw new IOException("未能验证新快捷方式。");
                if(exists){
                    if(!CI.Equals(PlainTarget(file),target))throw new IOException("桌面快捷方式已改变，已保留。");
                    File.Replace(tmp,file,null);
                }else File.Move(tmp,file);
            } finally {if(File.Exists(tmp))File.Delete(tmp);}
            // Only a completed migration, with the verified original executable
            // kept in this installation's backup, qualifies for link retirement.
            if(String.IsNullOrEmpty(backup))return;
            var old=Path.Combine(desktop,Files.LegacyProduct+".lnk");
            if(!CI.Equals(PlainTarget(old),Path.Combine(root,Files.LegacyExecutable)))return;
            var saved=Files.Folder(backup);
            if(!CI.Equals(Path.GetDirectoryName(saved),Path.Combine(root,"安装备份"))||
               !Files.LegacyApp(Path.Combine(saved,Files.LegacyExecutable))||
               File.Exists(Path.Combine(root,Files.LegacyExecutable))||!CI.Equals(PlainTarget(file),target))return;
            File.Move(old,Path.Combine(saved,Files.LegacyProduct+".lnk"));
        }
        internal static void Write(string root,string backup){WriteAt(DesktopPath,root,backup);}
    }

    internal sealed class SetupWindow : Form
    {
        static readonly Color Background=Color.FromArgb(18,20,27);
        static readonly Color PanelColor=Color.FromArgb(31,35,46);
        static readonly Color Light=Color.FromArgb(244,246,253);
        static readonly Color Muted=Color.FromArgb(172,183,206);
        static readonly Color Accent=Color.FromArgb(80,106,220);
        readonly TextBox target;
        readonly CheckBox shortcut;
        readonly Label progressText;
        readonly ProgressBar meter;
        readonly Button install,cancel,browse;
        readonly Label notes;
        readonly string existing;
        bool busy,done;

        public SetupWindow()
        {
            SuspendLayout();
            AutoScaleDimensions=new SizeF(96f,96f);AutoScaleMode=AutoScaleMode.Dpi;
            Font=new Font("Microsoft YaHei UI",10f);
            Text="安装 Lens"; ForeColor=Light;BackColor=Background;
            MinimumSize=new Size(550,401); ClientSize=new Size(582,390);
            MaximizeBox=false;FormBorderStyle=FormBorderStyle.FixedSingle;
            AutoScroll=true; StartPosition=FormStartPosition.CenterScreen;
            Icon=Icon.ExtractAssociatedIcon(Assembly.GetExecutingAssembly().Location);
            if(Icon!=null) {
                var icon=new PictureBox{Image=new Icon(Icon,48,48).ToBitmap(),SizeMode=PictureBoxSizeMode.Zoom};
                Add(icon,27,26,51,51);
            }
            Line("安装 Lens",95,16,430,39,18,Light,true);
            Line("版本 "+Files.Version+"     ·     Windows x64     ·     离线安装",96,53,431,26,9.5f,Muted,false);
            Divider(96);
            existing=DesktopLink.Existing();
            Line("安装位置",28,108,514,27,10.5f,Light,true);
            target=Box(142,existing??Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"Programs",Files.Product));
            browse=ButtonAt("浏览…",462,138,92,36,false);
            browse.Click+=delegate {Choose(target);};
            Line("保留原有数据和个人文件。升级时会备份被替换的程序文件。",28,180,528,27,9.25f,Muted,false);
            shortcut=Check("创建桌面快捷方式",218,true);
            Divider(264);
            meter=new ProgressBar{Minimum=0,Maximum=100,Style=ProgressBarStyle.Continuous,Visible=false};
            Add(meter,28,282,526,6);
            progressText=Line(existing==null?"就绪":"已找到原安装目录，请先从托盘退出旧版。",28,306,309,59,9.5f,Muted,false);
            install=ButtonAt(existing==null?"开始安装":"安装新版",428,315,126,42,true);
            cancel=ButtonAt("取消",343,315,76,42,false);
            cancel.DialogResult=DialogResult.Cancel;
            cancel.Click+=delegate{if(!busy)Close();};
            AcceptButton=install;CancelButton=cancel;
            install.Click+=delegate {if(done)Close();else DoInstall();};
            FormClosing+=delegate(object o,FormClosingEventArgs e){ if(busy && e.CloseReason==CloseReason.UserClosing)e.Cancel=true; };
            notes=Line("",28,106,526,151,9.5f,Light,false);
            notes.Visible=false;notes.TextAlign=ContentAlignment.TopLeft;
            RefreshControls();
            ResumeLayout(false);
            PerformLayout();
        }

        void Add(Control control,int x,int y,int width,int height)
        {
            control.SetBounds(x,y,width,height);Controls.Add(control);
        }
        Label Line(string value,int x,int y,int width,int height,float size,Color color,bool bold)
        {
            var label=new Label {Text=value,UseMnemonic=false,AutoSize=false,ForeColor=color,TextAlign=ContentAlignment.MiddleLeft,
                Font=new Font(Font.FontFamily,size,bold?FontStyle.Bold:FontStyle.Regular)};
            Add(label,x,y,width,height);return label;
        }
        void Divider(int y) {Add(new Panel {BackColor=Color.FromArgb(46,52,67)},28,y,526,1);}
        TextBox Box(int y,string value)
        {
            var box=new TextBox{Text=value,MaxLength=230,BackColor=PanelColor,ForeColor=Light,BorderStyle=BorderStyle.FixedSingle,
                Font=new Font(Font.FontFamily,10.75f),AutoSize=false};
            Add(box,28,y,423,29);return box;
        }
        Button ButtonAt(string value,int x,int y,int width,int height,bool primary)
        {
            var button=new Button{Text=value,BackColor=primary?Accent:PanelColor,ForeColor=Light,FlatStyle=FlatStyle.Flat,
                Cursor=Cursors.Hand,UseVisualStyleBackColor=false};
            button.FlatAppearance.BorderSize=0;
            button.FlatAppearance.MouseOverBackColor=primary?Color.FromArgb(94,121,234):Color.FromArgb(45,51,67);
            Add(button,x,y,width,height);return button;
        }
        CheckBox Check(string value,int y,bool selected)
        {
            var field=new CheckBox{Text=value,Checked=selected,AutoSize=false,ForeColor=Light,BackColor=Background,Cursor=Cursors.Hand};
            Add(field,30,y,508,28);return field;
        }
        void Choose(TextBox box)
        {
            using(var picker=new FolderBrowserDialog()) {
                picker.Description="选择安装位置，程序会自动添加“Lens”子目录。";
                picker.ShowNewFolderButton=true;
                if(Directory.Exists(box.Text))picker.SelectedPath=box.Text;
                if(picker.ShowDialog(this)!=DialogResult.OK)return;
                var selection=picker.SelectedPath;
                if(!string.Equals(Path.GetFileName(selection),Files.Product,StringComparison.OrdinalIgnoreCase)&&
                    !File.Exists(Path.Combine(selection,Files.Executable))&&
                    !File.Exists(Path.Combine(selection,Files.LegacyExecutable)))
                    selection=Path.Combine(selection,Files.Product);
                box.Text=selection;
            }
        }
        void RefreshControls()
        {
            target.Enabled=browse.Enabled=shortcut.Enabled=!busy;
            cancel.Enabled=install.Enabled=!busy;
        }
        async void DoInstall()
        {
            if(busy||done)return;
            string root;
            try {
                root=Files.Folder(target.Text);
                Files.EnsureClosed(root);
            } catch(Exception e) {Alert(e.Message);return;}
            busy=true;RefreshControls();UseWaitCursor=true;meter.Visible=true;
            var result=new List<string>();var warnings=new List<string>();
            var progress=new Progress<int>(p=>{
                if(!busy || IsDisposed)return;
                meter.Value=p;progressText.Text=p<62?"正在解压文件…":p<79?"正在核对已安装文件…":"正在安装…";
            });
            try {
                var backup=await Task.Run(delegate{
                    using(var archive=Assembly.GetExecutingAssembly().GetManifestResourceStream("Desktop.zip")) {
                        if(archive==null)throw new InvalidDataException("安装资源缺失。");
                        return Files.Install(archive,root,Files.EnsureClosed,((IProgress<int>)progress).Report);
                    }
                });
                result.Add("安装完成\n"+root);
                if(!string.IsNullOrEmpty(backup))result.Add("旧文件已备份至\n"+backup);
                if(shortcut.Checked) {
                    try {DesktopLink.Write(root,backup);result.Add("已创建桌面快捷方式。");}
                    catch(Exception e){warnings.Add("快捷方式未创建。\n"+e.Message);}
                }
                if(warnings.Count>0)MessageBox.Show(this,string.Join("\n\n",warnings),Text,MessageBoxButtons.OK,MessageBoxIcon.Warning);
                done=true;meter.Value=100;
                foreach(Control c in Controls)
                    if(c.Top>target.Top/2 && c.Bottom<meter.Top)c.Visible=false;
                notes.Text=string.Join("\n",result);notes.Visible=true;notes.BringToFront();
                progressText.Text=warnings.Count==0?"安装成功，可以打开 Lens。":"已完成安装，未创建桌面快捷方式。";
                install.Text="完成";cancel.Visible=false;
            } catch(Exception e) {
                progressText.Text="安装未完成。";meter.Visible=false;Alert(e.Message);
            } finally {busy=false;UseWaitCursor=false;RefreshControls();}
        }
        void Alert(string message) { MessageBox.Show(this,message,Text,MessageBoxButtons.OK,MessageBoxIcon.Warning); }
    }
}
