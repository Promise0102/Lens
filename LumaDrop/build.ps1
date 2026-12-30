param([string]$GoRoot = '', [switch]$TestOnly)
$ErrorActionPreference='Stop'
if(!$GoRoot){
    $bundled=Join-Path $PSScriptRoot '..\toolchain\go-sdk\go'
    if(Test-Path -LiteralPath "$bundled\bin\go.exe"){$GoRoot=(Resolve-Path $bundled).Path}
    else{$GoRoot=(& go env GOROOT)}
}
$go=Join-Path $GoRoot 'bin\go.exe'
if(!(Test-Path -LiteralPath $go -PathType Leaf)){throw 'Go 1.25+ required.'}
$env:GOROOT=$GoRoot
$env:GOTOOLCHAIN='local'
$env:GOPROXY='off'
$env:CGO_ENABLED='0'
$env:GOOS='windows'
$env:GOARCH='amd64'
$env:GOFLAGS=''
$env:GOWORK='off'
Push-Location $PSScriptRoot
try {
    & $go test -count=1 -timeout=40s .
    if ($LASTEXITCODE) {throw 'Isolated tests failed.'}
    if ($TestOnly) {return}
    $out=Join-Path $PSScriptRoot 'dist'
    New-Item -Type Directory -Path $out -Force|Out-Null
    & $go build -buildvcs=false -trimpath -ldflags '-s -w -buildid=' -o "$out\LumaDrop.exe" .
    if ($LASTEXITCODE) {throw 'Build failed.'}
    $header=Join-Path $PSScriptRoot '..\Lumedesktop-1.1.7\native-rebuild\apps\shell\drop_hash.h'
    $hash=(Get-FileHash -LiteralPath "$out\LumaDrop.exe" -Algorithm SHA256).Hash.ToLowerInvariant()
    if($hash -notmatch '^[0-9a-f]{64}$'){throw 'Invalid executable hash.'}
    $body="#pragma once" + [Environment]::NewLine + '#define LUMA_DROP_SHA256 "'+$hash+'"' + [Environment]::NewLine
    if([IO.File]::ReadAllText($header) -cne $body){[IO.File]::WriteAllText($header,$body,[Text.UTF8Encoding]::new($false))}
    Write-Output ("LumaDrop.exe "+$hash)
}finally{Pop-Location}
