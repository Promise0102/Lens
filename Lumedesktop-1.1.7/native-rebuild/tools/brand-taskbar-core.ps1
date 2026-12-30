param(
    [Parameter(Mandatory = $true)][string]$Executable,
    [Parameter(Mandatory = $true)][string]$Icon
)
# For an unsigned project build only. Update icons and four version strings,
# keeping every localized copyright line, developer credit and fixed version.
$ErrorActionPreference = 'Stop'
$Executable = (Resolve-Path -LiteralPath $Executable).Path
$Icon = (Resolve-Path -LiteralPath $Icon).Path
if([IO.Path]::GetFileName($Executable) -ine 'LensTaskbar.exe'){throw 'Expected a LensTaskbar.exe staging copy'}
if((Get-Item -LiteralPath $Executable).Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'Refusing redirected output'}
if((Get-AuthenticodeSignature -LiteralPath $Executable).Status -ne 'NotSigned'){throw 'Only unsigned build outputs may be branded'}
if(-not ('LensTaskbarBrand' -as [type])){
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
public static class LensTaskbarBrand {
    const int RT_ICON = 3, RT_GROUP_ICON = 14, RT_VERSION = 16;
    [DllImport("kernel32", SetLastError = true, CharSet = CharSet.Unicode)] static extern IntPtr FindResourceEx(IntPtr m, IntPtr type, IntPtr name, ushort lang);
    [DllImport("kernel32", SetLastError = true)] static extern uint SizeofResource(IntPtr m, IntPtr res);
    [DllImport("kernel32", SetLastError = true)] static extern IntPtr LoadResource(IntPtr m, IntPtr res);
    [DllImport("kernel32", SetLastError = true)] static extern IntPtr LockResource(IntPtr m);
    // Preserve each string block's byte size and DWORD alignment. New labels
    // must fit in the old allocation, including the terminating UTF-16 NUL.
    static void Label(byte[] data,string key,string label) {
        byte[] name=Encoding.Unicode.GetBytes(key+"\0"), content=Encoding.Unicode.GetBytes(label+"\0");
        for(int k=6;k+name.Length<data.Length;k+=4) {
            int j=0;
            while(j<name.Length && data[k+j]==name[j])++j;
            if(j!=name.Length)continue;
            int start=k-6,end=start+BitConverter.ToUInt16(data,start);
            int offset=(k+name.Length+3)&~3;
            int capacity=2*BitConverter.ToUInt16(data,start+2);
            if(BitConverter.ToUInt16(data,start+4)!=1||offset+capacity>end||end>data.Length||capacity<content.Length)
                throw new InvalidDataException("Unexpected version record for "+key);
            Array.Clear(data,offset,capacity);
            Buffer.BlockCopy(content,0,data,offset,content.Length);
            Buffer.BlockCopy(BitConverter.GetBytes((ushort)(content.Length/2)),0,data,start+2,2);
            return;
        }
        throw new InvalidDataException("Missing version label "+key);
    }
    static byte[] Version(IntPtr m,int id,ushort lang) {
        var res=FindResourceEx(m,(IntPtr)RT_VERSION,(IntPtr)id,lang);
        if(res==IntPtr.Zero)throw new Win32Exception();
        uint size=SizeofResource(m,res);
        if(size<64||size>65536)throw new InvalidDataException("Unexpected version resource");
        var ptr=LockResource(LoadResource(m,res));
        if(ptr==IntPtr.Zero)throw new Win32Exception();
        var bytes=new byte[size];Marshal.Copy(ptr,bytes,0,(int)size);
        const string label="Lens \u00b7 \u4efb\u52a1\u680f";
        Label(bytes,"FileDescription",label);
        Label(bytes,"ProductName","Lens");
        Label(bytes,"OriginalFilename","LensTaskbar.exe");
        Label(bytes,"InternalName","LensTaskbar.exe");
        return bytes;
    }
    delegate bool NameProc(IntPtr module, IntPtr type, IntPtr name, IntPtr param);
    delegate bool LangProc(IntPtr module, IntPtr type, IntPtr name, ushort lang, IntPtr param);
    [DllImport("kernel32", SetLastError = true, CharSet = CharSet.Unicode)] static extern IntPtr LoadLibraryEx(string file, IntPtr h, uint flags);
    [DllImport("kernel32")] static extern bool FreeLibrary(IntPtr m);
    [DllImport("kernel32")] static extern bool EnumResourceNames(IntPtr m, IntPtr type, NameProc cb, IntPtr p);
    [DllImport("kernel32")] static extern bool EnumResourceLanguages(IntPtr m, IntPtr type, IntPtr name, LangProc cb, IntPtr p);
    [DllImport("kernel32", SetLastError = true)] static extern IntPtr BeginUpdateResource(string file, bool deleteExisting);
    [DllImport("kernel32", SetLastError = true)] static extern bool UpdateResource(IntPtr h, IntPtr type, IntPtr name, ushort lang, byte[] data, int size);
    [DllImport("kernel32", SetLastError = true)] static extern bool EndUpdateResource(IntPtr h, bool discard);
    static List<KeyValuePair<int, ushort>> Entries(IntPtr m, int type) {
        var result = new List<KeyValuePair<int, ushort>>();
        EnumResourceNames(m, (IntPtr)type, (a, t, name, p) => {
            if (((long)name >> 16) != 0) throw new InvalidDataException("Named icon resources are not expected");
            int id = (int)(long)name;
            EnumResourceLanguages(a, t, name, (b, u, v, lang, q) => { result.Add(new KeyValuePair<int, ushort>(id, lang)); return true; }, IntPtr.Zero);
            return true;
        }, IntPtr.Zero);
        return result;
    }
    public static string Apply(string exe, string ico) {
        byte[] file = File.ReadAllBytes(ico);
        if (file.Length < 6 || BitConverter.ToUInt16(file, 0) != 0 || BitConverter.ToUInt16(file, 2) != 1)
            throw new InvalidDataException("Not an .ico file");
        int count = BitConverter.ToUInt16(file, 4);
        if (count == 0 || 6 + count * 16 > file.Length) throw new InvalidDataException("Malformed .ico directory");
        IntPtr module = LoadLibraryEx(exe, IntPtr.Zero, 2);   // LOAD_LIBRARY_AS_DATAFILE
        if (module == IntPtr.Zero) throw new Win32Exception();
        List<KeyValuePair<int, ushort>> groups, icons;
        var versions = new Dictionary<KeyValuePair<int,ushort>,byte[]>();
        try {
            groups = Entries(module, RT_GROUP_ICON);
            icons = Entries(module, RT_ICON);
            foreach(var record in Entries(module,RT_VERSION))
                versions.Add(record,Version(module,record.Key,record.Value));
            if(versions.Count==0)throw new InvalidDataException("No version resources to brand");
        }
        finally { FreeLibrary(module); }
        if (groups.Count == 0) throw new InvalidDataException("No icon groups to replace");
        IntPtr update = BeginUpdateResource(exe, false);
        if (update == IntPtr.Zero) throw new Win32Exception();
        bool ok = false;
        try {
            foreach(var item in versions)
                Check(UpdateResource(update,(IntPtr)RT_VERSION,(IntPtr)item.Key.Key,item.Key.Value,item.Value,item.Value.Length));
            foreach (var icon in icons) Check(UpdateResource(update, (IntPtr)RT_ICON, (IntPtr)icon.Key, icon.Value, null, 0));
            foreach (var group in groups) Check(UpdateResource(update, (IntPtr)RT_GROUP_ICON, (IntPtr)group.Key, group.Value, null, 0));
            ushort lang = groups[0].Value;
            int nextId = 1;
            foreach (var group in groups) {
                var dir = new MemoryStream();
                var w = new BinaryWriter(dir);
                w.Write((ushort)0); w.Write((ushort)1); w.Write((ushort)count);
                for (int i = 0; i < count; i++) {
                    int e = 6 + i * 16;
                    int size = BitConverter.ToInt32(file, e + 8), offset = BitConverter.ToInt32(file, e + 12);
                    if (size <= 0 || offset < 0 || offset + size > file.Length) throw new InvalidDataException("Malformed .ico image");
                    byte[] image = new byte[size];
                    Buffer.BlockCopy(file, offset, image, 0, size);
                    int id = nextId++;
                    Check(UpdateResource(update, (IntPtr)RT_ICON, (IntPtr)id, lang, image, size));
                    w.Write(file, e, 12);          // width, height, colors, reserved, planes, bit count, bytes
                    w.Write((ushort)id);
                }
                byte[] data = dir.ToArray();
                Check(UpdateResource(update, (IntPtr)RT_GROUP_ICON, (IntPtr)group.Key, group.Value, data, data.Length));
            }
            ok = true;
        } finally { Check(EndUpdateResource(update, !ok)); }
        return string.Format("branded {0} language resources and {1} icon groups ({2} images each)",versions.Count,groups.Count,count);
    }
    static void Check(bool ok) { if (!ok) throw new Win32Exception(); }
}
'@
}
[LensTaskbarBrand]::Apply($Executable, $Icon)
