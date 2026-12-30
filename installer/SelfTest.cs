// Console-only regression harness. The setup form is never launched. Only temporary shortcuts are used.
using System;
using System.IO;
using System.IO.Compression;
using System.Reflection;
using System.Text;
using System.Linq;

namespace LumaSetup
{
    static class SelfTest
    {
        static int count;
        const string Glass=@"Glass\Windhawk\AppData\";
        const string Engine=Glass+@"Engine\";
        static readonly string[] RepairFiles={
            Engine+"settings.ini", Engine+@"Mods\local@zen-startmenu-acrylic.ini",
            Engine+@"Mods\local@zen-notificationcenter-acrylic.ini",
            Engine+@"Mods\local@windows-11-settings-styler-fork.ini",
            Engine+@"Mods\64\local@zen-explorer-styler_1.dll",
            Engine+@"Mods\64\local@zen-startmenu-acrylic_2.dll",
            Engine+@"Mods\64\local@zen-notificationcenter-acrylic_3.dll",
            Engine+@"Mods\64\local@windows-11-settings-styler-fork_4.dll"
        };
        static readonly string[] Unforced={
            Glass+"settings.ini",Engine+@"Mods\local@zen-explorer-styler.ini",
            Engine+@"Mods\64\other-runtime.dll",@"Glass\Windhawk\windhawk.ini"
        };
        static void Check(bool condition,string message) {
            if (!condition)throw new Exception(message);
            count++;
        }
        static void Reject(Action action,string name) {
            try {action();} catch (IOException) {count++;return;} catch (InvalidDataException) {count++;return;}
            throw new Exception("Not rejected: "+name);
        }
        static string HashOf(string file)
        {
            using(var input=File.OpenRead(file))
            using(var hash=System.Security.Cryptography.SHA256.Create())
                return BitConverter.ToString(hash.ComputeHash(input)).Replace("-","");
        }
        static void Shortcut(string path,string target,string expectedIcon=null)
        {
            dynamic shell=Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell",true)),item=null;
            try{
                item=shell.CreateShortcut(path);
                if(expectedIcon==null){item.TargetPath=target;item.Save();}
                else{
                    Check(String.Equals((string)item.TargetPath,target,StringComparison.OrdinalIgnoreCase),"Shortcut target");
                    Check(((string)item.IconLocation).Replace(", ",",").Trim('"').Equals(expectedIcon+",0",StringComparison.OrdinalIgnoreCase),"Shortcut icon");
                }
            }finally{
                if((object)item!=null)System.Runtime.InteropServices.Marshal.FinalReleaseComObject((object)item);
                System.Runtime.InteropServices.Marshal.FinalReleaseComObject((object)shell);
            }
        }
        static void TestRename(string root)
        {
            var dest=Path.Combine(root,Files.LegacyProduct);
            var desk=Directory.CreateDirectory(Path.Combine(root,"temporary-desktop")).FullName;
            var oldLink=Path.Combine(desk,Files.LegacyProduct+".lnk");
            var link=Path.Combine(desk,Files.Product+".lnk");
            Directory.CreateDirectory(dest);
            var old=Path.Combine(dest,Files.LegacyExecutable);
            var bin=Path.Combine(dest,Files.Executable);
            var oldIcon=Path.Combine(dest,"LumaDesk.ico");
            var icon=Path.Combine(dest,Files.Icon);
            File.Copy(Path.Combine(root,Files.LegacyExecutable),old);
            File.WriteAllText(oldIcon,"old icon");
            var oldBinHash=Files.RetiredFiles[Files.LegacyExecutable];
            var oldIconHash=Files.RetiredFiles["LumaDesk.ico"];
            Check(!Files.LegacyApp(old),"Unknown previous build must not be treated as official");
            Files.RetiredFiles[Files.LegacyExecutable]=HashOf(old);
            Files.RetiredFiles["LumaDesk.ico"]=HashOf(oldIcon);
            Check(Files.LegacyApp(old),"Recognized previous installation");
            var userData=Directory.CreateDirectory(Path.Combine(dest,"Data")).FullName;
            var state=Path.Combine(userData,"preferences.json");
            File.WriteAllText(state,"untouched");
            Shortcut(oldLink,old);
            Check(DesktopLink.FindAt(desk)==dest,"Discover verified previous shortcut");
            Func<Action<int>,string> upgrade=callback=>{
                using(var payload=Assembly.GetExecutingAssembly().GetManifestResourceStream("Desktop.zip"))
                    return Files.Install(payload,dest,p=>Check(p==dest,"Wrong migration root"),callback);
            };
            File.WriteAllText(bin,"unrelated");
            Reject(()=>upgrade(delegate{}),"Other Lens application");
            Check(File.ReadAllText(bin)=="unrelated"&&Files.LegacyApp(old),"Unrelated Lens application preserved");
            File.Delete(bin);
            Reject(()=>upgrade(percent=>{if(percent>79)throw new IOException("Interrupt renamed upgrade");}),"Renamed migration rollback");
            Check(Files.LegacyApp(old)&&!File.Exists(bin)&&File.ReadAllText(oldIcon)=="old icon"&&
                  File.ReadAllText(state)=="untouched","Old launcher, data and icon restored");
            var backup=upgrade(delegate{});
            Check(!File.Exists(old)&&!File.Exists(oldIcon)&&Files.SameApp(bin)&&File.Exists(icon)&&
                  Files.LegacyApp(Path.Combine(backup,Files.LegacyExecutable))&&
                  File.ReadAllText(Path.Combine(backup,"LumaDesk.ico"))=="old icon","Rename and archive");
            Check(File.ReadAllText(state)=="untouched","Data unchanged after renamed migration");
            Shortcut(link,Path.Combine(root,Files.LegacyExecutable));
            var userHash=HashOf(link);
            Reject(()=>DesktopLink.WriteAt(desk,dest,backup),"Shortcut from another product");
            Check(userHash==HashOf(link)&&File.Exists(oldLink),"Unrelated shortcut and legacy shortcut preserved");
            File.Delete(link);
            DesktopLink.WriteAt(desk,dest,backup);
            Check(DesktopLink.FindAt(desk)==dest&&!File.Exists(oldLink)&&
                  File.Exists(Path.Combine(backup,Files.LegacyProduct+".lnk")),"Old shortcut safely backed up");
            Shortcut(link,bin,icon);
            Shortcut(oldLink,Path.Combine(root,Files.LegacyExecutable));
            userHash=HashOf(oldLink);
            DesktopLink.WriteAt(desk,dest,backup);
            Check(userHash==HashOf(oldLink),"Same-name legacy shortcut to unrelated root preserved");
            Files.RetiredFiles[Files.LegacyExecutable]=oldBinHash;
            Files.RetiredFiles["LumaDesk.ico"]=oldIconHash;
        }
        static void Execute(string root)
        {
            TestRename(root);
            var dest=Path.Combine(root,Files.Product);
            string bin=Path.Combine(dest,Files.Executable), fake=Path.Combine(dest,"ui","图标.txt");
            Action<string> isolated=p=>Check(p==dest,"Test must only target its own folder");
            Func<Action<int>,string> run=callback=>{
                using(var packed=Assembly.GetExecutingAssembly().GetManifestResourceStream("Desktop.zip"))
                    return Files.Install(packed,dest,isolated,callback);
            };
            Check(run(delegate{})=="","Fresh install");
            Check(File.Exists(fake) && File.ReadAllText(fake)=="package","Unicode root and filename");
            Check(!Directory.Exists(Path.Combine(dest,"Data")),"Data not extracted");
            Check(Files.SameApp(bin),"Version marker");
            Check(!Directory.Exists(Path.Combine(dest,"Plugins")),"Fresh install has no external plugins");
            var data=Path.Combine(dest,"Data");
            Directory.CreateDirectory(data);
            File.WriteAllText(Path.Combine(data,"mine.txt"),"mine");
            File.WriteAllText(Path.Combine(dest,"private.txt"),"alpha");
            File.WriteAllText(fake,"custom");
            var backup=run(delegate{});
            Check(File.ReadAllText(fake)=="package"&&File.ReadAllText(Path.Combine(backup,"ui","图标.txt"))=="custom","Upgrade backup");
            Check(File.ReadAllText(Path.Combine(data,"mine.txt"))=="mine" &&
                File.ReadAllText(Path.Combine(dest,"private.txt"))=="alpha","User files untouched");
            Check(run(delegate{})=="","No changes in repair");
            string sample=Path.Combine(dest,RepairFiles[0]),sampleDir=Path.GetDirectoryName(sample);
            File.WriteAllText(sample,"previous");
            Reject(()=>run(p=>{if(p>79)throw new IOException("Simulated failure after Glass commit");}),"Glass rollback");
            Check(File.ReadAllText(sample)=="previous"&&Files.SameApp(bin),"Glass rollback retained previous contents");
            string replaced=run(delegate{});
            Check(File.ReadAllText(sample)=="fixture" && File.ReadAllText(Path.Combine(replaced,RepairFiles[0]))=="previous",
                "Changed Glass payload and original backup");
            string collision=Path.Combine(sampleDir,"user.txt");
            File.WriteAllText(collision,"untouched");
            Reject(()=>Files.PublishGlass(new MemoryStream(new byte[]{1}),collision,1),"Glass destination collision");
            Check(File.ReadAllText(collision)=="untouched","Collision did not delete or overwrite the original");
            string truncated=Path.Combine(sampleDir,"incomplete.tmp");
            Reject(()=>Files.PublishGlass(new MemoryStream(new byte[]{1}),truncated,2),"Truncated Glass file");
            Check(!File.Exists(truncated) && !Directory.EnumerateFiles(sampleDir,".ld-*.tmp").Any(),"Temporary files cleaned up");
            using(var packed=Assembly.GetExecutingAssembly().GetManifestResourceStream("Desktop.zip")){
                var repair=Files.Install(packed,dest,isolated,delegate{},true);
                foreach(var path in RepairFiles)
                    Check(File.ReadAllText(Path.Combine(dest,path))=="fixture" &&
                        File.ReadAllText(Path.Combine(repair,path))=="fixture","Expected full Glass repair and backup");
                foreach(var path in Unforced)
                    Check(!File.Exists(Path.Combine(repair,path)) && File.ReadAllText(Path.Combine(dest,path))=="fixture",
                        "Files outside the repair scope must not be rewritten");
                Check(File.ReadAllText(collision)=="untouched" && File.ReadAllText(Path.Combine(data,"mine.txt"))=="mine",
                    "Glass repair leaves unrelated data intact");
            }
            Check(run(delegate{})=="","Standard reinstall is still a no-op");
            using (var zip=Assembly.GetExecutingAssembly().GetManifestResourceStream("Desktop.zip"))
                Reject(()=>Files.Install(zip,dest,p=>{throw new IOException("Mock running process");},delegate{}),"Running application");
            File.WriteAllText(fake,"prior");
            Reject(()=>run(percent=>{if(percent>79)throw new IOException("Simulate an interrupted commit");}),"Interrupted update");
            Check(File.ReadAllText(fake)=="prior" && Files.SameApp(bin),"Restored application after interruption");
            // Use inert bytes instead of distributing any retired component.
            var legacy=Files.RetiredFiles.Keys.ToList();
            var fixture=Encoding.UTF8.GetBytes("old release fixture");
            string digest;
            using(var hash=System.Security.Cryptography.SHA256.Create())
                digest=BitConverter.ToString(hash.ComputeHash(fixture)).Replace("-","");
            foreach(string path in legacy){
                var full=Path.Combine(dest,path);
                Directory.CreateDirectory(Path.GetDirectoryName(full));
                File.WriteAllBytes(full,fixture);
                Files.RetiredFiles[path]=digest;
            }
            var extra=Path.Combine(dest,"Plugins","user.plugin");
            File.WriteAllText(extra,"mine");
            string edited=Path.Combine(dest,legacy[0]);
            File.WriteAllText(edited,"custom");
            Check(Files.PendingRetirement(dest).Count==legacy.Count-1,"Unrecognized version not retired");
            Reject(()=>run(percent=>{if(percent>79)throw new IOException("Simulate rollback after retirement");}),
                "Interrupted component retirement");
            foreach(string path in legacy.Skip(1))
                Check(File.ReadAllBytes(Path.Combine(dest,path)).SequenceEqual(fixture),"Retirement rolled back");
            Check(File.ReadAllText(extra)=="mine"&&File.ReadAllText(edited)=="custom"&&Files.SameApp(bin),
                  "User additions and changed files retained on rollback");
            string oldBackup=run(delegate{});
            foreach(string path in legacy.Skip(1)){
                Check(!File.Exists(Path.Combine(dest,path)),"Only shipped files retired");
                Check(File.ReadAllBytes(Path.Combine(oldBackup,path)).SequenceEqual(fixture),"Old bytes archived");
            }
            Check(File.ReadAllText(edited)=="custom"&&File.ReadAllText(extra)=="mine","Unrecognized files stay put");
            Check(run(delegate{})=="","Unrecognized files do not trigger another backup");
            File.WriteAllBytes(edited,fixture);
            string standalone=run(delegate{});
            Check(!File.Exists(edited)&&File.ReadAllBytes(Path.Combine(standalone,legacy[0])).SequenceEqual(fixture),
                "A retirement-only update backs up before replacing the launcher");
            Check(File.ReadAllText(extra)=="mine"&&Files.SameApp(bin),"Other files remain after retirement-only update");
            Check(run(delegate{})=="","Second install has no changes after retirement");
            File.WriteAllText(bin,"Unrelated executable");
            Reject(()=>run(delegate{}),"Do not overwrite unrelated application");
            Check(File.ReadAllText(bin)=="Unrelated executable","Unrelated file preserved");
            using (var bytesZip=new MemoryStream()) {
                using(var zip=new ZipArchive(bytesZip,ZipArchiveMode.Create,true,Encoding.UTF8))
                    zip.CreateEntry(Files.Product+"/../unsafe.txt");
                bytesZip.Position=0;
                Reject(()=>Files.Install(bytesZip,Path.Combine(root,"rejected"),delegate{},delegate{}),"Unsafe archive path");
                Check(!File.Exists(Path.Combine(root,"unsafe.txt")),"No escaped files");
            }
            Console.WriteLine("Setup file operations passed ("+count+" checks). Only isolated fixtures and temporary shortcuts were used.");
        }
        public static int Main(string[] args)
        {
            try {
                string temp=Path.GetFullPath(Path.GetTempPath());
                string sandbox=Path.GetFullPath(args[0]);
                if(!sandbox.StartsWith(temp,StringComparison.OrdinalIgnoreCase) ||
                    !Path.GetFileName(sandbox).StartsWith("LumaDesk-SelfTest-",StringComparison.Ordinal) ||
                    !File.Exists(Path.Combine(sandbox,"test-run.marker")))throw new Exception("Invalid test root");
                if(args.Length==2 && args[1]=="prepare") {
                    foreach (var relative in RepairFiles.Concat(Unforced)) {
                        string file=Path.Combine(sandbox,"payload",Files.Product,relative);
                        Directory.CreateDirectory(Path.GetDirectoryName(file));
                        File.WriteAllText(file,"fixture");
                    }
                    return 0;
                }
                Execute(sandbox);return 0;
            }catch(Exception ex){Console.Error.WriteLine(ex);return 1;}
        }
    }
}
