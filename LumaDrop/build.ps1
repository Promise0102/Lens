param([switch]$TestOnly)
$ErrorActionPreference='Stop'
$manifest=(Resolve-Path -LiteralPath "$PSScriptRoot\..\rust\Cargo.toml").Path
$target='x86_64-pc-windows-msvc'
$flags=$env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS
try {
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS='-C target-feature=+crt-static'
    $common=@('--manifest-path',$manifest,'--target',$target,'--offline','--locked','-p','lumadrop')
    & cargo test @common
    if ($LASTEXITCODE) {throw 'Isolated tests failed.'}
    if ($TestOnly) {return}
    & cargo build @common --release
    if ($LASTEXITCODE) {throw 'Build failed.'}
    $metadata=& cargo metadata --manifest-path $manifest --no-deps --format-version 1 --offline --locked
    if($LASTEXITCODE){throw 'Unable to locate the compiled Rust helper.'}
    $exe=Join-Path ($metadata | ConvertFrom-Json).target_directory "$target\release\lumadrop.exe"
    $out=Join-Path $PSScriptRoot 'dist'
    New-Item -ItemType Directory -Path $out -Force|Out-Null
    Copy-Item -LiteralPath $exe -Destination "$out\LumaDrop.exe" -Force
    $header=Join-Path $PSScriptRoot '..\Lumedesktop-1.1.7\native-rebuild\apps\shell\drop_hash.h'
    $hash=(Get-FileHash -LiteralPath "$out\LumaDrop.exe" -Algorithm SHA256).Hash.ToLowerInvariant()
    if($hash -notmatch '^[0-9a-f]{64}$'){throw 'Invalid executable hash.'}
    $body="#pragma once" + [char]10 + '#define LUMA_DROP_SHA256 "'+$hash+'"' + [char]10
    if([IO.File]::ReadAllText($header) -cne $body){[IO.File]::WriteAllText($header,$body,[Text.UTF8Encoding]::new($false))}
    Write-Output ("LumaDrop.exe "+$hash)
}finally{
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS=$flags
}
