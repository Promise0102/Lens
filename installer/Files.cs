using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Security.Cryptography;
using System.Text;

namespace LumaSetup
{
    internal static class Files
    {
        internal const string Product = "Lens", Executable = "Lens.exe", Icon = "Lens.ico", Version = "1.1.7.20";
        internal const string LegacyProduct = "棱光桌面", LegacyExecutable = "LumaDesk.exe";
        static readonly StringComparer CI = StringComparer.OrdinalIgnoreCase;
        static readonly string[] Reserved = {"Data","Wallpapers","Lyrics","安装备份"};
        static readonly string[] DeviceNames = {"CON","PRN","AUX","NUL","CONIN$","CONOUT$","COM1","COM2","COM3",
            "COM4","COM5","COM6","COM7","COM8","COM9","LPT1","LPT2","LPT3","LPT4","LPT5","LPT6","LPT7","LPT8","LPT9"};

        static bool SafeSegment(string name)
        {
            return name.Length>0 && name.Length<=255 && !name.Contains("\uFFFD") && !name.EndsWith(".") && !name.EndsWith(" ") &&
                name.IndexOfAny(Path.GetInvalidFileNameChars())<0 &&
                !DeviceNames.Contains(name.Split('.')[0].TrimEnd(),CI);
        }
        static void NoLink(string path)
        {
            try
            {
                if ((File.GetAttributes(path)&FileAttributes.ReparsePoint)!=0)
                    throw new IOException("安装路径中包含链接或重定向文件夹，请选择普通目录。");
            }
            catch (FileNotFoundException) { }
            catch (DirectoryNotFoundException) { }
        }
        internal static string Folder(string path)
        {
            path=(path??"").Trim().Replace('/','\\');
            if (path.Length<4 || !Char.IsLetter(path[0]) || path[1]!=':' || path[2]!='\\')
                throw new IOException("请选择本地磁盘上的完整文件夹路径。");
            path=path.TrimEnd('\\');
            if (path.Length<4 || !path.Substring(3).Split('\\').All(SafeSegment))
                throw new IOException("路径无效，请使用普通文件夹，不能选择磁盘根目录。");
            path=Path.GetFullPath(path);
            for (var dir=new DirectoryInfo(path);dir!=null;dir=dir.Parent) NoLink(dir.FullName);
            if (File.Exists(path)) throw new IOException("所选路径是文件，请重新选择文件夹。");
            return path;
        }
        static string Below(string root,string rel)
        {
            var path=Path.GetFullPath(Path.Combine(root,rel));
            if (path.Length>=259 || !path.StartsWith(root+"\\",StringComparison.OrdinalIgnoreCase))
                throw new IOException("文件路径过长或超出了安装目录，请选择更短的文件夹路径。");
            return path;
        }
        // A package cannot traverse a junction placed inside an existing installation.
        static void InspectPath(string root,string rel)
        {
            string current=root;
            foreach (var component in rel.Split('\\')) {
                current=Path.Combine(current,component);
                NoLink(current);
            }
        }
        internal static bool SameApp(string file)
        {
            if (!File.Exists(file)) return false;
            NoLink(file);
            var info=FileVersionInfo.GetVersionInfo(file);
            return CI.Equals(info.OriginalFilename,Executable) && info.CompanyName==Product &&
                info.ProductName==Product && info.FileDescription==Product &&
                info.FileMajorPart>=1 && info.FileMinorPart>=0;
        }
        internal static bool LegacyApp(string file)
        {
            if(!File.Exists(file))return false;
            NoLink(file);
            var info=FileVersionInfo.GetVersionInfo(file);
            return CI.Equals(info.OriginalFilename,LegacyExecutable) && info.CompanyName=="LumaDesk" &&
                info.ProductName==LegacyProduct && info.FileDescription==LegacyProduct &&
                info.FileVersion=="1.1.7.13" && MatchesRelease(file,RetiredFiles[LegacyExecutable]);
        }
        static Version ProductVersion(string file)
        {
            var info=FileVersionInfo.GetVersionInfo(file);
            return new Version(info.FileMajorPart,info.FileMinorPart,info.FileBuildPart,info.FilePrivatePart);
        }
        // The previous installation keeps its parent folder, even after the
        // launcher changes names. Never replace an unrelated Lens executable.
        static string CheckTarget(string root)
        {
            if (!Directory.Exists(root)||!Directory.EnumerateFileSystemEntries(root).Any())return null;
            string app=Path.Combine(root,Executable);
            NoLink(app);
            if (File.Exists(app)) {
                if (!SameApp(app))throw new IOException("该目录中已有其他 Lens.exe，已保留。请选择其他安装位置。");
                if (ProductVersion(app)>new Version(Version))throw new IOException("该目录已有更新版本，安装已停止。");
                return Executable;
            }
            if (!Directory.Exists(app) && LegacyApp(Path.Combine(root,LegacyExecutable)))return LegacyExecutable;
            throw new IOException("请选择空文件夹、Lens 安装目录或棱光桌面 1.1.7.13 的安装目录。");
        }
        internal static void EnsureClosed(string root)
        {
            foreach (string name in new[]{"Lens","LumaDesk","LensTaskbar","LumeTaskbarCore","WiFi","LumeIconHost","LumeMinimizeHost32","LumeMinimizeHost64","WindSend-S-Rust","LumaDrop","windhawk","windhawk-cli","windhawk-ui"})
            {
                foreach (var proc in Process.GetProcessesByName(name))
                using (proc)
                {
                    string image;
                    try { image=proc.MainModule.FileName; } catch { continue; }
                    if (!image.StartsWith(root+"\\",StringComparison.OrdinalIgnoreCase))continue;
                    if (name=="Lens"||name=="LumaDesk")
                        throw new IOException("应用正在运行。请右键点击系统托盘中的 Lens 或棱光桌面图标，选择“退出”后重试。");
                    throw new IOException("该目录中的 "+name+" 仍在运行。请通过托盘退出主程序和 WiFi 小窗后重试。");
                }
            }
        }
        static bool SameFile(string a,string b)
        {
            if (new FileInfo(a).Length!=new FileInfo(b).Length)return false;
            using (var hash=SHA256.Create())
            using (var first=File.OpenRead(a))
            using (var second=File.OpenRead(b))
                return hash.ComputeHash(first).SequenceEqual(hash.ComputeHash(second));
        }
        // Only known files from earlier releases are eligible for
        // retirement. Unrelated additions and edited copies remain in place.
        internal static readonly Dictionary<string,string> RetiredFiles=new Dictionary<string,string>(CI) {
            {@"Plugins\LumaDeskLyrics-1.0.0.plugin","D61384E642A3CAE5CF4E5D44670AEEDE23A59139F95565ED1D2765906E2CCBA4"},
            {@"Plugins\网易云滚动歌词说明.md","817DFFAA41D6D3F129C3D021566A046FDF8B40B6CD34521A360A180BA53E3B37"},
            {@"licenses\LICENSE-LyricsIslandBNCM.txt","20791070CF816A53B23A8A39961C7ABB0E1D1821545FBBE59820C2F776F8D6EB"},
            {@"Glass\windows-11-settings-styler-fork.wh.cpp","13C7751DCABBDE1CBB4623EF7A823B0933A8B6823021D33E4B1B542CE081C2AF"},
            {@"Glass\zen-explorer.wh.cpp","633677CD49EF4B0DBE869943BDB28C542DF004F74E1F731B7CADE2CEC243999D"},
            {@"Glass\zen-notificationcenter-acrylic.wh.cpp","1920540F15BDD076E42517805499BF134C54A88FC1109D4A0C40C8CADABCC79B"},
            {@"Glass\zen-startmenu-acrylic.wh.cpp","F8FD93344A4585A9A4FDC242BB86D0C0E3F4BDEEA65BAF2A298CAB5020818EA5"},
            {@"Glass\Windhawk\ModsRuntime\32\libc++.whl","A0F36FF21A32FA09DE8DE64D8021F444DE57E48F469FE8152CC41E3DC58A1D90"},
            {@"Glass\Windhawk\ModsRuntime\32\libunwind.whl","F48EAAE7C06622B81B55FFA09338AF4B7778121847F2F9BF1F0E6CEF32D8695E"},
            {@"Glass\Windhawk\ModsRuntime\32\windhawk-mod-shim.dll","1C0E8105BDFB3C6A7F3A2EBD2F25E38E7C23DD66619364A3FE620E6603A0BA2D"},
            {@"Glass\Windhawk\ModsRuntime\64\libc++.whl","74C541F76732D738642072E90F26343E44D66D97BB258DB76F2F3BEE7E30060C"},
            {@"Glass\Windhawk\ModsRuntime\64\libunwind.whl","6E6D1E74D17EE361B3F3661FAA3D07FA7597257DF1CD3DD360719222E54AA36C"},
            {@"Glass\Windhawk\ModsRuntime\64\windhawk-mod-shim.dll","CB4808EDE8E31ABB5142657187EBF51449331112C1679A3BCA6792D6D1FE09BF"},
            {@"Glass\Windhawk\AppData\Engine\Mods\32\libc++.whl","A0F36FF21A32FA09DE8DE64D8021F444DE57E48F469FE8152CC41E3DC58A1D90"},
            {@"Glass\Windhawk\AppData\Engine\Mods\32\libunwind.whl","F48EAAE7C06622B81B55FFA09338AF4B7778121847F2F9BF1F0E6CEF32D8695E"},
            {@"Glass\Windhawk\AppData\Engine\Mods\32\windhawk-mod-shim.dll","1C0E8105BDFB3C6A7F3A2EBD2F25E38E7C23DD66619364A3FE620E6603A0BA2D"},
            {@"Glass\Windhawk\windhawk-mod-elevated.exe","AEED80368F2C93A0AD7A6BE459DCE8C195288A0E1741D359035E8A9AFFAC7CFB"},
            {@"Glass\Windhawk\windhawk-mod-uiaccess.exe","AEED80368F2C93A0AD7A6BE459DCE8C195288A0E1741D359035E8A9AFFAC7CFB"},
            {@"Glass\Windhawk\windhawk-mod.exe","AEED80368F2C93A0AD7A6BE459DCE8C195288A0E1741D359035E8A9AFFAC7CFB"},
            {@"Glass\Windhawk\windhawk-ui.exe","0F01229192F4608FD7145E65CEB28451012CE267C5424F3C7E202BB55D8CB43B"},
            {LegacyExecutable,"C294AB6FA10A7475C7F336993E49D9B34019AC5BA567D46C19298FD54ACCB6AA"},
            {"LumaDesk.ico","00C5DE6245059ECC6EBA5F4FC8228F1DB9BE232B68277946B88BDC42B64886CA"},
            {@"taskbar-runtime\x64\LumeTaskbarCore.exe","31052166251094514661C6790F18E477ACE1AC995973999AAA8A4E60857C51D3"},
            {@"taskbar-runtime\arm64\LumeTaskbarCore.exe","4BBEECB10F9CCBB6D09994B3D882531C127D0A94A69974927ACF1BC725CBBBA1"},
            {@"Data\native-taskbar-runtime\2026.1\x64\LumeTaskbarCore.exe","31052166251094514661C6790F18E477ACE1AC995973999AAA8A4E60857C51D3"},
            {@"Data\native-taskbar-runtime\2026.1\arm64\LumeTaskbarCore.exe","4BBEECB10F9CCBB6D09994B3D882531C127D0A94A69974927ACF1BC725CBBBA1"}
        };
        static Files()
        {
            // Both UI trees shipped the same assets. Retire only exact previous copies.
            var retiredAssets = new Dictionary<string,string> {
                {@"assets\notifications\qq.png","C6F10317D639A544C798EB04FBFBB45C7127DCD95F9083BE480697329C8265E7"},
                {@"assets\notifications\wechat.png","604BD4215A07827D139901EC35D39DDCD216C21A5603642E03633C395F2CFE00"},
                {@"assets\fonts\Allura.otf","6010068F94A534FB57E95B7D8200E90694B8600BDFEAD400CB1E795C7DA680B7"},
                {@"assets\fonts\Anurati.otf","9B6C41CB089EA9F682F177D2A5DC21E1828C39E6F20B9A4C11D999DE912E00C3"},
                {@"assets\fonts\Futurist Fixed-width.ttf","FA56B33C155DA968B982129F945A985637BBDE3C6A132930D1F2CA21857F902A"},
                {@"assets\fonts\GeosansLight.ttf","EA0832B1A549C82AB2A0945FF456C41D134478A8337E1CF0201806BF84A96F40"},
                {@"assets\fonts\Quicksand.otf","2C81DD94EBAB720F768B88DE0E4EC953A5528685B64B1B9A0902835F39FACF83"},
                {@"assets\fonts\Ruthligos.ttf","3F080183223F55CC36EAEE935541EFA906386724F8DF69E1A2CEB3FC24F7AD99"},
                {@"assets\sources\Welfare.md","D0A748FB37ACC3FA64BC0F7B092FB83EC32B8741D1514FEE329C83F7B7969649"},
                {@"assets\sources\Mond.md","2A1AD9D28C78B97501F936A0FBA067BC7CB5A719332217564FB9A775C0CA8FBA"},
                {@"assets\sources\Inside Dream.md","9C28C959586EB30181FBACD27CE7F30153161E27B4E256AB84BFBDCED2F842CB"},
                {@"assets\notifications\off-work-squidward.png","17D67FA370C9D46EB83371B586FF97C33B6CC2111BC73AD5099859E0B6702A88"},
                {@"assets\notifications\off-work-squidward.wav","F388DE714B023581CE957B60AB5BF13E160E8F6DFBCDD834BA31230E4D884AB1"},
            };
            foreach (var asset in retiredAssets) {
                RetiredFiles.Add(@"ui\" + asset.Key, asset.Value);
                RetiredFiles.Add(@"ui-recovery\" + asset.Key, asset.Value);
            }
        }
        static bool MatchesRelease(string path,string digest)
        {
            using(var file=File.OpenRead(path))
            using(var sha=SHA256.Create())
                return CI.Equals(BitConverter.ToString(sha.ComputeHash(file)).Replace("-",""),digest);
        }
        internal static List<string> PendingRetirement(string root)
        {
            var result=new List<string>();
            foreach(var item in RetiredFiles) {
                InspectPath(root,item.Key);
                var path=Below(root,item.Key);
                if(File.Exists(path) && MatchesRelease(path,item.Value))result.Add(item.Key);
            }
            return result;
        }
        static string Relative(string entry)
        {
            var name=entry.Replace('/','\\');
            while(name.StartsWith(".\\",StringComparison.Ordinal))name=name.Substring(2);
            if (name=="" || name==Product+"\\")return null;
            if (!name.StartsWith(Product+"\\",StringComparison.Ordinal))
                throw new InvalidDataException("安装包只能包含一个 Lens 目录。");
            string rel=name.Substring(Product.Length+1).TrimEnd('\\');
            string[] parts=rel.Split('\\');
            if (!parts.All(SafeSegment))
                throw new InvalidDataException("安装包中有无效的路径。");
            if (name.EndsWith("\\") || Reserved.Contains(parts[0],CI))return null;
            return rel;
        }
        static ZipArchive OpenPackage(Stream package)
        {
            var zip=new ZipArchive(package,ZipArchiveMode.Read,true,Encoding.UTF8);
            var first=zip.Entries.FirstOrDefault(e=>e.FullName!="./" && e.FullName!=".\\");
            if(first!=null && !zip.Entries.Any(e=>e.FullName.Contains("\uFFFD")) && first.FullName.Replace('/','\\').TrimStart('.','\\')
                .StartsWith(Product+"\\",StringComparison.Ordinal))return zip;
            zip.Dispose();
            package.Position=0;
            // On a Chinese Windows host tar.exe may omit ZIP's UTF-8 flag and use GBK.
            return new ZipArchive(package,ZipArchiveMode.Read,true,Encoding.GetEncoding(936));
        }
        static void Extract(Stream package,string stage,List<string> paths,Action<int> progress)
        {
            using (var zip=OpenPackage(package))
            {
                var entries=new Dictionary<string,ZipArchiveEntry>(CI);
                long length=0;
                foreach(var entry in zip.Entries)
                {
                    string rel=Relative(entry.FullName);
                    if (rel==null)continue;
                    if (rel.StartsWith(@"Plugins\",StringComparison.OrdinalIgnoreCase) ||
                        rel.StartsWith(GlassRuntime+@"ModsRuntime\",StringComparison.OrdinalIgnoreCase) ||
                        rel.StartsWith(GlassEngine+@"Mods\32\",StringComparison.OrdinalIgnoreCase) ||
                        rel.EndsWith(".plugin",StringComparison.OrdinalIgnoreCase) || RetiredFiles.ContainsKey(rel))
                        throw new InvalidDataException("安装包包含已停用的组件。");
                    if (entries.ContainsKey(rel))throw new InvalidDataException("安装包中有重复的文件。");
                    if (entry.Length<0 || entry.Length>512L*1024*1024 || length+entry.Length>1024L*1024*1024 ||
                        entries.Count>=15000)throw new InvalidDataException("安装包大小或文件数量异常。");
                    length+=entry.Length;
                    entries.Add(rel,entry);
                }
                if (!entries.ContainsKey(Executable)||!entries.ContainsKey(Icon))
                    throw new InvalidDataException("安装包缺少主程序或图标。");
                long written=0;
                var buffer=new byte[81920];
                foreach (var row in entries)
                {
                    string output=Below(stage,row.Key);
                    Directory.CreateDirectory(Path.GetDirectoryName(output));
                    using (var source=row.Value.Open())
                    using (var file=new FileStream(output,FileMode.CreateNew,FileAccess.Write,FileShare.None))
                    {
                        int read;
                        while ((read=source.Read(buffer,0,buffer.Length))!=0)
                        {
                            if (file.Length+read>row.Value.Length)throw new InvalidDataException("安装包解压数据长度不符。");
                            file.Write(buffer,0,read);
                        }
                        if (file.Length!=row.Value.Length)throw new InvalidDataException("安装包不完整。");
                    }
                    paths.Add(row.Key);
                    written+=row.Value.Length;
                    progress((int)(written*62/Math.Max(1,length)));
                }
            }
            string app=Path.Combine(stage,Executable);
            if (!SameApp(app) || ProductVersion(app)!=new Version(Version))
                throw new InvalidDataException("安装包主程序的名称或版本不匹配。");
            // Make the application launchable only after all other files are committed.
            paths.RemoveAll(x=>CI.Equals(x,Executable));paths.Add(Executable);
        }
        static void RemoveEmpty(string path)
        {
            try { if(Directory.Exists(path))Directory.Delete(path,false); } catch { }
        }
        // Only remove files inside the private staging folder. Never recurse into links.
        static void RemoveStage(string path)
        {
            if (!Directory.Exists(path))return;
            NoLink(path);
            foreach(var item in Directory.EnumerateFileSystemEntries(path)) {
                NoLink(item);
                if (Directory.Exists(item)) RemoveStage(item); else File.Delete(item);
            }
            Directory.Delete(path,false);
        }

        const string GlassRuntime=@"Glass\Windhawk\";
        const string GlassEngine=GlassRuntime+@"AppData\Engine\";
        static bool IsGlass(string relative)
        {
            return relative.StartsWith(GlassRuntime,StringComparison.OrdinalIgnoreCase);
        }
        static bool RepairCandidate(string relative)
        {
            if(CI.Equals(relative,GlassEngine+"settings.ini"))return true;
            string folder=Path.GetDirectoryName(relative),name=Path.GetFileName(relative);
            if(!name.StartsWith("local@",StringComparison.OrdinalIgnoreCase))return false;
            if(CI.Equals(folder,GlassEngine+"Mods"))
                return name.EndsWith(".ini",StringComparison.OrdinalIgnoreCase) &&
                    !CI.Equals(name,"local@zen-explorer-styler.ini");
            return CI.Equals(folder,GlassEngine+@"Mods\64") && name.EndsWith(".dll",StringComparison.OrdinalIgnoreCase);
        }
        // Create within the final parent so it supplies the ordinary inherited
        // permissions. Publish by a same-directory, non-overwriting rename.
        // A collision never makes a pre-existing file eligible for cleanup.
        internal static void PublishGlass(Stream source,string destination,long expectedLength)
        {
            string part=Below(Path.GetDirectoryName(destination),".ld-"+Guid.NewGuid().ToString("N").Substring(0,12)+".tmp");
            bool owned=false;
            try {
                using(var output=new FileStream(part,FileMode.CreateNew,FileAccess.Write,FileShare.None)) {
                    owned=true;
                    source.CopyTo(output);
                    output.Flush(true);
                    if(output.Length!=expectedLength)throw new InvalidDataException("系统玻璃文件写入不完整。");
                }
                File.Move(part,destination);
                owned=false;
            }finally{
                if(owned)File.Delete(part);
            }
        }
        // Preserve all unknown files, including Data, in place. Move only colliding,
        // changed application files into an upgrade backup before replacing them.
        internal static string Install(Stream package,string chosen,Action<string> checkClosed,Action<int> notify,
                                       bool repairGlass=false)
        {
            string root=Folder(chosen);
            string launcher=CheckTarget(root);
            bool upgrading=launcher!=null;
            checkClosed(root);
            string nonce=Guid.NewGuid().ToString("N").Substring(0,12);
            string stage=Path.Combine(Path.GetDirectoryName(root),".Lens-"+nonce);
            string archive=Path.Combine(root,"安装备份",DateTime.Now.ToString("yyyyMMdd-HHmmss")+"-"+nonce);
            if (Directory.Exists(stage)||File.Exists(stage))throw new IOException("无法创建独立的安装临时目录。");
            Directory.CreateDirectory(stage);
            var paths=new List<string>();
            int last=-1;
            Action<int> progress=value=>{if(value!=last){last=value;notify(value);}};
            try
            {
                Extract(package,stage,paths,progress);
                if (Folder(root)!=root || CheckTarget(root)!=launcher)throw new IOException("安装目录已更改，请重试。");
                checkClosed(root);
                if (!Directory.Exists(root)) {
                    // A clean installation has no existing destination tree.
                    // Extract created each file under its final parent already.
                    Directory.Move(stage,root);
                    progress(97);
                    return "";
                }
                var changed=new List<string>();
                int index=0;
                foreach(string rel in paths)
                {
                    InspectPath(root,rel);
                    string dest=Below(root,rel);
                    if(Directory.Exists(dest))throw new IOException("目标文件和已有目录同名，安装已停止。\n"+rel);
                    if(!File.Exists(dest) || (repairGlass && RepairCandidate(rel)) || !SameFile(dest,Below(stage,rel))) {
                        if(File.Exists(dest))Below(archive,rel);
                        changed.Add(rel);
                    }
                    progress(62+(++index*17/paths.Count));
                }
                var retired=upgrading?PendingRetirement(root):new List<string>();
                if(changed.Count==0&&retired.Count==0)return "";
                foreach(var rel in retired)Below(archive,rel);
                InspectPath(root,archive.Substring(root.Length+1));
                if(Directory.Exists(archive))throw new IOException("备份目录已存在，请重试。");
                checkClosed(root);
                if (CheckTarget(root)!=launcher)throw new IOException("安装目标已更改。");
                var backups=new List<string>();
                var placed=new List<string>();
                try
                {
                    // Hold the old launcher out of the way, even on a same-version repair.
                    if (upgrading)
                    {
                        Directory.CreateDirectory(archive);
                        File.Move(Below(root,launcher),Below(archive,launcher));
                        backups.Add(launcher);
                        if (launcher==LegacyExecutable && !LegacyApp(Below(archive,launcher)))
                            throw new IOException("原主程序在升级期间发生变化，已停止升级。");
                        if(!changed.Contains(Executable,CI))changed.Add(Executable);
                    }
                    foreach(string rel in retired) {
                        if (CI.Equals(rel,launcher))continue;
                        InspectPath(root,rel);
                        string dest=Below(root,rel),previous=Below(archive,rel);
                        if (!File.Exists(dest) || !MatchesRelease(dest,RetiredFiles[rel]))continue;
                        Directory.CreateDirectory(Path.GetDirectoryName(previous));
                        File.Move(dest,previous);
                        backups.Add(rel);
                        if(!MatchesRelease(previous,RetiredFiles[rel]))
                            throw new IOException("旧版组件在安装时发生变化，已停止升级。");
                    }
                    for(int i=0;i<changed.Count;i++)
                    {
                        string rel=changed[i],dest=Below(root,rel);
                        InspectPath(root,rel);
                        Directory.CreateDirectory(Path.GetDirectoryName(dest));
                        if (File.Exists(dest)) {
                            if(CI.Equals(rel,Executable))throw new IOException("目标程序在安装过程中被其他程序写入，已停止升级。");
                            string previous=Below(archive,rel);
                            Directory.CreateDirectory(Path.GetDirectoryName(previous));
                            File.Move(dest,previous);
                            backups.Add(rel);
                        }
                        if(IsGlass(rel)){
                            using(var input=File.OpenRead(Below(stage,rel))) {
                                PublishGlass(input,dest,input.Length);
                            }
                        }else File.Move(Below(stage,rel),dest);
                        placed.Add(rel);
                        progress(79+(i+1)*18/changed.Count);
                    }
                    // Retire only the empty, known packaging directories whose
                    // contents were actually backed up by this transaction.
                    foreach(var folder in new[]{@"Plugins",GlassRuntime+@"ModsRuntime\32",
                            GlassRuntime+@"ModsRuntime\64",GlassRuntime+"ModsRuntime",GlassEngine+@"Mods\32"}) {
                        if(backups.Any(p=>p.StartsWith(folder+"\\",StringComparison.OrdinalIgnoreCase)))
                            RemoveEmpty(Below(root,folder));
                    }
                    return backups.Count==0?"":archive;
                }
                catch(Exception cause)
                {
                    bool ok=true;
                    for(int i=placed.Count-1;i>=0;--i)
                        try {
                            string rel=placed[i], dest=Below(root,rel), source=Below(stage,rel);
                            if(IsGlass(rel)){
                                // The original staged copy still exists. Only
                                // retire the file we successfully published.
                                InspectPath(root,rel);
                                if(!SameFile(dest,source)){ok=false;continue;}
                                source=Below(stage,".rollback-"+Guid.NewGuid().ToString("N"));
                            }
                            File.Move(dest,source);
                        } catch {ok=false;}
                    for(int i=backups.Count-1;i>=0;--i)
                        try {File.Move(Below(archive,backups[i]),Below(root,backups[i]));} catch {ok=false;}
                    if(!ok)throw new IOException("未能完全回退，请保留备份目录并检查被占用的文件。\n"+archive,cause);
                    if (backups.Count>0) {
                        try { RemoveStage(archive); } catch { }
                        RemoveEmpty(Path.GetDirectoryName(archive));
                    }
                    throw new IOException("文件写入失败，已回退所做的更改。请检查剩余空间或文件占用后重试。\n"+cause.Message,cause);
                }
            }
            finally { try{RemoveStage(stage);}catch{} }
        }

    }
}
