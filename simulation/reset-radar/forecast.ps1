param([string]$PublicData,[string]$OutputDirectory=$PSScriptRoot)
# Strictly memory-only fixture. Optionally read the two supplied public samples.
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
if(Test-Path -LiteralPath "$root\toolchain\env.ps1"){. "$root\toolchain\env.ps1"}
$native=(Resolve-Path -LiteralPath "$root\Lumedesktop-1.1.7\native-rebuild").Path
$manifest=(Resolve-Path -LiteralPath "$root\rust\Cargo.toml").Path
$target='x86_64-pc-windows-msvc'
$flags=$env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS
$samples=$env:LENS_RADAR_PUBLIC_FIXTURE
if($PublicData){$PublicData=(Resolve-Path -LiteralPath $PublicData).Path}
$OutputDirectory=(Resolve-Path -LiteralPath $OutputDirectory).Path
try {
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS='-C target-feature=+crt-static'
    $env:LENS_RADAR_PUBLIC_FIXTURE=if($PublicData){$PublicData}else{$null}
    $rust=@('--release','--target',$target,'--locked','--offline','--manifest-path',$manifest)
    & cargo test @rust -p lens-core --lib island::forecast::
    if($LASTEXITCODE){throw 'Forecast model tests failed'}
    & cargo build @rust -p lens-shell
    if($LASTEXITCODE){throw 'Rust canvas build failed'}
    $info=& cargo metadata --manifest-path $manifest --locked --offline --no-deps --format-version 1
    if($LASTEXITCODE){throw 'Rust workspace metadata failed'}
    $archive=Join-Path ($info|ConvertFrom-Json).target_directory "$target\release\lens_shell.lib"
} finally {
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS=$flags
    $env:LENS_RADAR_PUBLIC_FIXTURE=$samples
}
$tmp=Join-Path ([IO.Path]::GetTempPath()) ('LensForecast-'+[guid]::NewGuid().ToString('N'))
[void](New-Item -Path $tmp -ItemType Directory)
Push-Location -LiteralPath $tmp
try{
    & cl.exe /nologo /W4 /WX /EHsc /O1 /MP2 /utf-8 /std:c++17 /MT /DWIN32 /D_WINDOWS /DUNICODE /D_UNICODE /DWIN32_LEAN_AND_MEAN /DNOMINMAX /DWINVER=0x0A00 /D_WIN32_WINNT=0x0A00 "/I$native" "$PSScriptRoot\forecast.cpp" "$native\platform\windows\dynamic_island\reset_radar_parse.cpp" "$native\platform\windows\widget_ui\widget_canvas.cpp" /Gy /Fe:forecast.exe /link /OPT:REF "$archive" ntdll.lib userenv.lib ws2_32.lib dbghelp.lib dwmapi.lib advapi32.lib oleaut32.lib shell32.lib shlwapi.lib bcrypt.lib ole32.lib windowscodecs.lib gdiplus.lib d2d1.lib dwrite.lib user32.lib gdi32.lib
    if($LASTEXITCODE){throw 'Forecast test compilation failed'}
    if($PublicData){& .\forecast.exe $OutputDirectory $PublicData}else{& .\forecast.exe $OutputDirectory}
    if($LASTEXITCODE){throw 'Forecast frame tests failed'}
}finally{
    Pop-Location
    if((Resolve-Path -LiteralPath $tmp).Path -ceq $tmp -and [IO.Path]::GetFileName($tmp) -match '^LensForecast-[0-9a-f]{32}$' -and
       !((Get-Item -LiteralPath $tmp).Attributes -band [IO.FileAttributes]::ReparsePoint)){
        foreach($leaf in 'forecast.exe','forecast.obj','reset_radar_parse.obj','widget_canvas.obj'){
            $file=Join-Path $tmp $leaf
            if(Test-Path -LiteralPath $file -PathType Leaf){Remove-Item -LiteralPath $file}
        }
        [IO.Directory]::Delete($tmp,$false)
    }
}
