# Isolated Win32 files only. No player, clipboard, real config or shell dialogs.
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
if(Test-Path -LiteralPath "$root\toolchain\env.ps1"){. "$root\toolchain\env.ps1"}
$rust=& "$PSScriptRoot\..\rust-model.ps1"
$native=(Resolve-Path -LiteralPath "$root\Lumedesktop-1.1.7\native-rebuild").Path
$tmp=Join-Path ([IO.Path]::GetTempPath()) ('Lens-Receive-'+[guid]::NewGuid().ToString('N'))
[void](New-Item -Path $tmp -ItemType Directory)
$flags=@('/nologo','/utf-8','/std:c++17','/MT','/W4','/WX','/EHsc','/DNOMINMAX','/DUNICODE','/D_UNICODE','/DWIN32_LEAN_AND_MEAN','/D_WIN32_WINNT=0x0A00','/DWINVER=0x0A00',"/I$native")
Push-Location -LiteralPath $tmp
try{
    [IO.File]::WriteAllText("$tmp\fixture.marker",'simulation')
    & cl.exe @flags "$PSScriptRoot\receive.cpp" /Fe:receive.exe @rust /link /SUBSYSTEM:CONSOLE
    if($LASTEXITCODE){throw 'Receive folder fixture compilation failed'}
    & .\receive.exe
    if($LASTEXITCODE){throw 'Receive folder fixture failed'}
}finally{
    Pop-Location
    foreach($name in 'fixture.marker','receive.obj','receive.exe'){
        $p=Join-Path $tmp $name
        if(Test-Path -LiteralPath $p -PathType Leaf){Remove-Item -LiteralPath $p}
    }
    if((Get-ChildItem -LiteralPath $tmp -Force | Measure-Object).Count -eq 0){[IO.Directory]::Delete($tmp,$false)}
}
