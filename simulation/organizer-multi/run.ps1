$ErrorActionPreference='Stop'
$root=(Resolve-Path "$PSScriptRoot\..\..").Path
if(Test-Path "$root\toolchain\env.ps1"){. "$root\toolchain\env.ps1"}
$native="$root\Lumedesktop-1.1.7\native-rebuild"
$lib="$root\Lumedesktop-1.1.7\build-artifacts\native-rebuild\release"
$build=Join-Path $PSScriptRoot ("fixture-"+[guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $build|Out-Null
Push-Location $lib
try {
 $line=(Select-String -LiteralPath "$lib\build.ninja" -Pattern '^build (?:Lens|LumaDesk)\.exe:' -Context 0,3).Context.PostContext[2]
 $refs=($line -replace '^  LINK_LIBRARIES = ','').Trim() -split '\s+'
 $flags=@('/nologo','/W4','/WX','/DWIN32','/D_WINDOWS','/EHsc','/O1','/std:c++17','/MT','/MP4','/utf-8','/DNOMINMAX','/DUNICODE','/DWIN32_LEAN_AND_MEAN','/DWINVER=0x0A00','/D_CRT_SECURE_NO_WARNINGS','/D_UNICODE','/D_WIN32_WINNT=0x0A00',"/I$native")
 & cl.exe @flags "/Fo:$build\" "/Fe:$build\fixture.exe" "$PSScriptRoot\fixture.cpp" "$native\apps\shell\organizer_session.cpp" "$native\platform\windows\organizer\organizer_view.cpp" "$native\core\organizer\organizer_model.cpp" "$native\core\organizer\organizer_store.cpp" "$native\core\organizer\desktop_organization.cpp" /link /OPT:REF /SUBSYSTEM:CONSOLE @refs
 if($LASTEXITCODE){throw 'Build failed'}
 Push-Location $build
 try {& .\fixture.exe; if($LASTEXITCODE){throw 'Private desktop verification failed'}}finally{Pop-Location}
}finally{
 Pop-Location
 foreach($n in 'fixture.exe','fixture.obj','organizer_session.obj','organizer_view.obj','organizer_model.obj','organizer_store.obj','desktop_organization.obj'){
    $p=Join-Path $build $n
    if(Test-Path -LiteralPath $p -PathType Leaf){Remove-Item -LiteralPath $p}
 }
 [IO.Directory]::Delete($build,$false)
}
