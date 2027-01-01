# Host fixtures link the exact native + Rust library list from the release build.
param([Parameter(Mandatory)][string]$BuildDir)
$ErrorActionPreference='Stop'
$entry=Select-String -LiteralPath "$BuildDir\build.ninja" -Pattern '^build (?:Lens|LumaDesk)\.exe:' -Context 0,10
$line=$entry.Context.PostContext|Where-Object {$_ -match '^  LINK_LIBRARIES = '}|Select-Object -First 1
if(!$line){throw 'The project release library list is missing.'}
foreach($token in [regex]::Matches(($line -replace '^  LINK_LIBRARIES = ',''),'"[^"]+"|\S+')){
    $token.Value.Trim('"')
}
