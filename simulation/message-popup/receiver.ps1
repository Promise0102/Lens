$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
if(Test-Path -LiteralPath "$root\toolchain\env.ps1"){. "$root\toolchain\env.ps1"}
$native=(Resolve-Path -LiteralPath "$root\Lumedesktop-1.1.7\native-rebuild").Path
$manifest=(Resolve-Path -LiteralPath "$root\rust\Cargo.toml").Path
$target='x86_64-pc-windows-msvc'
$flags=$env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS
try {
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS='-C target-feature=+crt-static'
    $rust=@('--manifest-path',$manifest,'--release','--target',$target,'--locked','--offline')
    & cargo test @rust -p lens-widget-ui --lib winrt::notifications::
    if($LASTEXITCODE){throw 'Listener tests failed'}
    & cargo test @rust -p lens-core --lib island::notifications::
    if($LASTEXITCODE){throw 'Notification policy tests failed'}
    & cargo build @rust -p lens-shell -p lens-brim
    if($LASTEXITCODE){throw 'Notification libraries failed'}
    $info=& cargo metadata --manifest-path $manifest --locked --offline --no-deps --format-version 1
    if($LASTEXITCODE){throw 'Rust workspace metadata failed'}
    $release=Join-Path ($info|ConvertFrom-Json).target_directory "$target\release"
} finally {
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS=$flags
}
$tmp=Join-Path ([IO.Path]::GetTempPath()) ('receiver-'+[guid]::NewGuid().ToString('N'))
[void](New-Item -ItemType Directory -Path $tmp)
Push-Location -LiteralPath $tmp
try {
    & cl.exe /nologo /W4 /WX /EHsc /O2 /MT /utf-8 /std:c++17 /DUNICODE /D_UNICODE /DWIN32_LEAN_AND_MEAN /DNOMINMAX /D_WIN32_WINNT=0x0A00 /DWINVER=0x0A00 "/I$native" "$PSScriptRoot\receiver.cpp" /Fe:receiver.exe /link /OPT:REF "$release\lens_shell.lib" ntdll.lib userenv.lib ws2_32.lib dbghelp.lib advapi32.lib shlwapi.lib bcrypt.lib windowsapp.lib runtimeobject.lib ole32.lib oleaut32.lib shell32.lib user32.lib dwmapi.lib uuid.lib
    if($LASTEXITCODE){throw 'Receiver test compile failed'}
    & .\receiver.exe
    if($LASTEXITCODE){throw 'Receiver tests failed'}
    [void](New-Item -Path "$tmp\Brim" -ItemType Directory)
    Copy-Item -LiteralPath "$release\lens_brim.dll" -Destination "$tmp\Brim"
    & .\receiver.exe --brim-native
    if($LASTEXITCODE){throw 'BrimDeck integration tests failed'}
}finally{
    Pop-Location
    foreach($name in 'receiver.exe','receiver.obj','Brim\lens_brim.dll'){
        $path=Join-Path $tmp $name
        if(Test-Path -LiteralPath $path){Remove-Item -LiteralPath $path}
    }
    if(Test-Path -LiteralPath "$tmp\Brim"){[IO.Directory]::Delete("$tmp\Brim",$false)}
    [IO.Directory]::Delete($tmp,$false)
}
