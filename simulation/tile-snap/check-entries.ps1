$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
if(Test-Path -LiteralPath "$root\toolchain\env.ps1"){. "$root\toolchain\env.ps1"}
$native="$root\Lumedesktop-1.1.7\native-rebuild"
$lib="$root\Lumedesktop-1.1.7\build-artifacts\native-rebuild\release"
$build=Join-Path $PSScriptRoot ("entries-"+[guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $build|Out-Null
Push-Location -LiteralPath $lib
try {
 $line=(Select-String -LiteralPath "$lib\build.ninja" -Pattern '^build (?:Lens|LumaDesk)\.exe:' -Context 0,3).Context.PostContext[2]
 $refs=($line -replace '^  LINK_LIBRARIES = ','').Trim() -split '\s+'
 $inc="$native\..\build-artifacts\dependencies\webview2-1.0.2903.40\package\build\native\include"
 $flags=@('/nologo','/W4','/WX','/DWIN32','/D_WINDOWS','/EHsc','/O1','/std:c++17','/MT','/MP3','/utf-8','/DNOMINMAX','/DUNICODE','/DWIN32_LEAN_AND_MEAN','/DWINVER=0x0A00','/D_CRT_SECURE_NO_WARNINGS','/D_UNICODE','/D_WIN32_WINNT=0x0A00',"/I$native","/external:I$inc",'/external:W0')
 & cl.exe @flags "/Fo:$build\" "/Fe:$build\entries.exe" "$PSScriptRoot\entries.cpp" "$native\platform\windows\clock\native_clock_window.cpp" "$native\platform\windows\calendar\native_calendar_window.cpp" "$native\platform\windows\calendar\native_calendar_todos.cpp" /link /OPT:REF /SUBSYSTEM:CONSOLE @refs
 if($LASTEXITCODE){throw 'Entry build failed'}
 Push-Location -LiteralPath $native
 try {& "$build\entries.exe"; if($LASTEXITCODE){throw "Private desktop verification failed $LASTEXITCODE"}}finally{Pop-Location}
}finally{
 Pop-Location
 foreach($n in 'entries.exe','entries.obj','native_clock_window.obj','native_calendar_window.obj','native_calendar_todos.obj'){
    $p=Join-Path $build $n
    if(Test-Path -LiteralPath $p -PathType Leaf){Remove-Item -LiteralPath $p}
 }
 [IO.Directory]::Delete($build,$false)
}
