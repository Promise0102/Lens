$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
if(Test-Path -LiteralPath "$root\toolchain\env.ps1"){. "$root\toolchain\env.ps1"}
$native=(Resolve-Path -LiteralPath "$root\Lumedesktop-1.1.7\native-rebuild").Path
$rust=& "$PSScriptRoot\..\rust-model.ps1"
$test=Join-Path $PSScriptRoot ('readonly-'+[guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $test |Out-Null
Push-Location -LiteralPath $test
try{
    $src=[IO.File]::ReadAllText("$native\platform\windows\taskbar_middle_close.cpp")
    $cut=$src.IndexOf('bool Modified(){')
    if($cut -le 0){throw 'No extraction marker'}
    $section=$src.Substring(0,$cut)+"`n}}`n"
    if($section -match 'SetWindowsHookEx|PostMessageW|SendInput|SendMessageW|WM_CLOSE|GetWindowTextW'){throw 'Unexpected operation'}
    [IO.File]::WriteAllText("$test\read_only_resolution.h",$section,[Text.UTF8Encoding]::new($false))
    & cl.exe /nologo /W4 /WX /EHsc /utf-8 /std:c++17 /MT /O2 /DNOMINMAX /DUNICODE /D_UNICODE /DWIN32_LEAN_AND_MEAN /D_WIN32_WINNT=0x0A00 "/I$native" "/I$test" "$PSScriptRoot\inspect.cpp" /Fe:inspect.exe /link ole32.lib oleaut32.lib dwmapi.lib user32.lib shell32.lib uuid.lib @rust
    if($LASTEXITCODE){throw 'Read-only diagnosis failed to compile'}
    & .\inspect.exe
    if($LASTEXITCODE){throw "Read-only diagnosis failed ($LASTEXITCODE)"}
}finally{
    Pop-Location
    foreach($name in 'inspect.obj','inspect.exe','read_only_resolution.h'){
      $item=Join-Path $test $name
      if(Test-Path -LiteralPath $item){Remove-Item -LiteralPath $item}
    }
    [IO.Directory]::Delete($test,$false)
}
