param([switch]$Fixture,[switch]$TestOnly)
$ErrorActionPreference='Stop'
$manifest=(Resolve-Path -LiteralPath "$PSScriptRoot\..\rust\Cargo.toml").Path
$target='x86_64-pc-windows-msvc'
$flags=$env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS
try {
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS='-C target-feature=+crt-static'
    $common=@('--manifest-path',$manifest,'--target',$target,'--locked','--offline','-p','lens-mifi')
    & cargo test @common
    if($LASTEXITCODE){throw 'WiFi unit tests failed.'}
    if($Fixture){
        # Also exercise the production native navigation path with an isolated
        # simulated device, before starting the WebView compatibility fixture.
        & cargo test @common --features fixture
        if($LASTEXITCODE){throw 'Native WiFi fixture tests failed.'}
    }
    if($TestOnly){return}
    $mode=if($Fixture){'debug'}else{'release'}
    $extra=@('--release')
    if($Fixture){$extra=@('--features','fixture')}
    & cargo build @common @extra
    if($LASTEXITCODE){throw 'WiFi build failed.'}
    $metadata=& cargo metadata --manifest-path $manifest --no-deps --offline --locked --format-version 1
    if($LASTEXITCODE){throw 'Unable to locate the Rust output directory.'}
    $exe=Join-Path ($metadata|ConvertFrom-Json).target_directory "$target\$mode\lens-mifi.exe"
    $out=if($Fixture){"$PSScriptRoot\tests\bin"}else{"$PSScriptRoot\dist"}
    New-Item -ItemType Directory -Force -Path $out|Out-Null
    Copy-Item -LiteralPath $exe -Destination "$out\WiFi.exe" -Force
    foreach ($name in 'WebView2-LICENSE.txt','WebView2-NOTICE.txt'){
        Copy-Item -LiteralPath "$PSScriptRoot\vendor\$name" -Destination $out -Force
    }
    Copy-Item -LiteralPath "$PSScriptRoot\vendor\preview-notices.txt" -Destination "$out\OpenSource.txt" -Force
    Copy-Item -LiteralPath "$PSScriptRoot\upstream\LICENSE" -Destination "$out\LICENSE.txt" -Force
    Get-Item -LiteralPath "$out\WiFi.exe" | Select-Object FullName,Length,LastWriteTime
} finally {
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS=$flags
}
