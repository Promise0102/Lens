$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
if(Test-Path -LiteralPath "$root\toolchain\env.ps1"){. "$root\toolchain\env.ps1"}
$native=(Resolve-Path -LiteralPath "$root\Lumedesktop-1.1.7\native-rebuild").Path
$tmp=Join-Path $PSScriptRoot ('receiver-'+[guid]::NewGuid().ToString('N'))
[void](New-Item -ItemType Directory -Path $tmp)
Push-Location -LiteralPath $tmp
try {
    & cl.exe /nologo /W4 /WX /EHsc /O2 /MT /utf-8 /std:c++17 /DUNICODE /D_UNICODE /DWIN32_LEAN_AND_MEAN /DNOMINMAX /D_WIN32_WINNT=0x0A00 /DWINVER=0x0A00 "/I$native" "$PSScriptRoot\receiver.cpp" /Fe:receiver.exe /link windowsapp.lib runtimeobject.lib ole32.lib oleaut32.lib shell32.lib user32.lib dwmapi.lib uuid.lib
    if($LASTEXITCODE){throw 'Receiver test compile failed'}
    & .\receiver.exe
    if($LASTEXITCODE){throw 'Receiver tests failed'}
    $brim=Join-Path $native '..\build-artifacts\native-rebuild\release\Brim'
    if(Test-Path -LiteralPath "$brim\Lens.Brim.dll"){
        [void](New-Item -Path "$tmp\Brim" -ItemType Directory)
        foreach($f in 'Lens.Brim.dll','Lens.Brim.runtimeconfig.json','Lens.Brim.deps.json'){
            Copy-Item -LiteralPath "$brim\$f" -Destination "$tmp\Brim"
        }
        & .\receiver.exe --brim
        if($LASTEXITCODE){throw 'BrimDeck integration tests failed'}
    }
}finally{
    Pop-Location
    foreach($name in 'receiver.exe','receiver.obj','Brim\Lens.Brim.dll','Brim\Lens.Brim.runtimeconfig.json','Brim\Lens.Brim.deps.json'){
        $path=Join-Path $tmp $name
        if(Test-Path -LiteralPath $path){Remove-Item -LiteralPath $path}
    }
    if(Test-Path -LiteralPath "$tmp\Brim"){[IO.Directory]::Delete("$tmp\Brim",$false)}
    [IO.Directory]::Delete($tmp,$false)
}
