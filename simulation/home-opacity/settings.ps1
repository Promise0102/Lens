param([string]$BuildDir='')
$ErrorActionPreference='Stop'
$root=(Resolve-Path "$PSScriptRoot\..\..").Path
if(Test-Path "$root\toolchain\env.ps1"){. "$root\toolchain\env.ps1"}
$native="$root\Lumedesktop-1.1.7\native-rebuild"
$lib="$root\Lumedesktop-1.1.7\build-artifacts\native-rebuild\release"
if($BuildDir){$lib=(Resolve-Path -LiteralPath $BuildDir).Path}
$folder=Join-Path $PSScriptRoot ("prefs-"+[guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $folder | Out-Null
Push-Location $folder
try {
 $refs=@("$lib\cargo\x86_64-pc-windows-msvc\release\lens_shell.lib",
     'kernel32.lib','ntdll.lib','userenv.lib','ws2_32.lib','dbghelp.lib','user32.lib')
 & cl.exe /nologo /DWIN32 /D_WINDOWS /EHsc /O2 /W4 /WX /std:c++17 /MT /utf-8 /DNOMINMAX /DUNICODE /DWIN32_LEAN_AND_MEAN /DWINVER=0x0A00 /D_CRT_SECURE_NO_WARNINGS /D_UNICODE /D_WIN32_WINNT=0x0A00 "/I$native" /c "$PSScriptRoot\settings.cpp" "$native\apps\shell\home_backdrop_session.cpp"
 if($LASTEXITCODE){throw 'home backdrop source compilation failed'}
 Push-Location $lib
 try {
   & link.exe /nologo /OPT:REF /SUBSYSTEM:CONSOLE "/OUT:$folder\settings.exe" "$folder\settings.obj" "$folder\home_backdrop_session.obj" @refs
   if($LASTEXITCODE){throw 'test link failed'}
 } finally {Pop-Location}
 & .\settings.exe
 if($LASTEXITCODE){throw 'state check failed'}
} finally {
 Pop-Location
 foreach ($leaf in 'settings.exe','settings.obj','home_backdrop_session.obj') {
    $path=Join-Path $folder $leaf
    if(Test-Path -LiteralPath $path){Remove-Item -LiteralPath $path}
 }
 if(!(Get-ChildItem -LiteralPath $folder -Force)){[IO.Directory]::Delete($folder,$false)}
}
